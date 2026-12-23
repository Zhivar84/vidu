//! Vidu's native Rust playback engine (FFmpeg 8.1 LGPL + WASAPI + D3D11 + Rust subtitles).
//!
//! No `libmpv`, no `mpv.exe`, and no `ffmpeg.exe` subprocesses are loaded or executed.
//! Control, lifecycle, generation IDs, byte-bounded packet queues, master clock,
//! frame scheduling, A/V sync, seeking, subtitles, and output decisions all live in Rust.

pub mod audio_dsp;
pub mod clock;
pub mod ffmpeg;
pub mod subtitle;
pub mod video_out;
pub mod wasapi;

use crate::backend::PlaybackBackend;
use crate::controls::{
    AspectRatio, AudioChannels, AudioEqPreset, ChapterInfo, HwdecMode, ScreenshotMode,
    SubtitleStyle, ToneMapping, VideoColor,
};
use crate::error::{Result, ViduError};
use crate::media::{classify_source, display_title, TrackInfo, TrackKind};
use crate::native::audio_dsp::AudioDsp;
use crate::native::clock::{schedule_frame, FrameDecision, MasterClock};
use crate::native::ffmpeg::{
    transfer_hw_frame, AvCodecCtx, AvFormatCtx, AvFrame, AvPacket, FfmpegLibs, HwDeviceCtx,
    SwrCtx, SwsCtx, AVERROR_EAGAIN, AVERROR_EOF, AVMEDIA_TYPE_AUDIO, AVMEDIA_TYPE_SUBTITLE,
    AVMEDIA_TYPE_VIDEO, AV_NOPTS_VALUE, SWS_BICUBIC, SWS_BILINEAR,
};
use crate::native::subtitle::{SubtitleCue, SubtitleTrack};
use crate::native::video_out::{apply_bgra_adjustments, fit_viewport, rotate_bgra, write_bgra_png};
use crate::profile::MemoryProfile;
use crate::state::{EventBus, PlaybackStatus, PlayerEvent};
use crossbeam_channel::{unbounded, Receiver, Sender};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

enum WorkerCmd {
    Load { source: String, generation: u64 },
    Pause(bool),
    Stop { generation: u64 },
    Seek { target_secs: f64, exact: bool, generation: u64 },
    SetVolume(f64),
    SetMuted(bool),
    SetSpeed(f64),
    SetProfile { profile: MemoryProfile, audio_only: bool },
    SetWindow(usize),
    ResizeViewport(u32, u32),
    SetAspect(AspectRatio),
    SetHwdec(HwdecMode),
    SetAudioEq(AudioEqPreset),
    SetAudioChannels(AudioChannels),
    SetAudioDelay(f64),
    SetPitchCorrection(bool),
    SetVideoColor(VideoColor),
    SetVideoZoom(f64),
    SetVideoRotate(i32),
    SetVideoFlip { hflip: bool, vflip: bool },
    SetSubStyle(SubtitleStyle),
    AddSubtitle(String),
    SelectAudioTrack(Option<i64>),
    SelectSubtitleTrack(Option<i64>),
    FrameStep { forward: bool },
    Screenshot { path: String, _mode: ScreenshotMode },
    Shutdown,
}

#[derive(Default)]
struct SharedState {
    last_bgra: Vec<u8>,
    last_w: u32,
    last_h: u32,
}

struct QueuedPacket {
    pkt: AvPacket,
    bytes: usize,
}

struct PacketQueue {
    items: VecDeque<QueuedPacket>,
    bytes: usize,
    max_bytes: usize,
}

impl PacketQueue {
    fn new(max_bytes: usize) -> Self {
        Self {
            items: VecDeque::new(),
            bytes: 0,
            max_bytes: max_bytes.max(64 * 1024),
        }
    }

    fn push(&mut self, pkt: AvPacket) {
        let sz = pkt.size().max(64);
        self.bytes += sz;
        self.items.push_back(QueuedPacket { pkt, bytes: sz });
    }

    fn pop(&mut self) -> Option<AvPacket> {
        let q = self.items.pop_front()?;
        self.bytes = self.bytes.saturating_sub(q.bytes);
        Some(q.pkt)
    }

    fn clear(&mut self, pool: &mut Vec<AvPacket>) {
        while let Some(mut q) = self.items.pop_front() {
            q.pkt.unref();
            if pool.len() < 128 {
                pool.push(q.pkt);
            }
        }
        self.bytes = 0;
    }

    fn is_full(&self) -> bool {
        self.bytes >= self.max_bytes
    }
}

pub struct NativeBackend {
    libs: Arc<FfmpegLibs>,
    tx: Sender<WorkerCmd>,
    cancel_active: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    generation: Arc<AtomicU64>,
    worker: Option<JoinHandle<()>>,
    shared: Arc<Mutex<SharedState>>,
}

impl NativeBackend {
    pub fn try_new(
        bus: EventBus,
        profile: MemoryProfile,
        audio_only: bool,
        custom_ffmpeg_dir: Option<&Path>,
        initial_wid: Option<usize>,
    ) -> Result<Self> {
        let libs = FfmpegLibs::load(custom_ffmpeg_dir)?;
        let (tx, rx) = unbounded();
        let cancel_active = Arc::new(Mutex::new(None));
        let generation = Arc::new(AtomicU64::new(0));
        let shared = Arc::new(Mutex::new(SharedState::default()));

        let w_libs = Arc::clone(&libs);
        let w_cancel = Arc::clone(&cancel_active);
        let w_gen = Arc::clone(&generation);
        let w_shared = Arc::clone(&shared);

        let worker = thread::Builder::new()
            .name("vidu-native-core".into())
            .spawn(move || {
                run_worker(
                    w_libs,
                    rx,
                    bus,
                    w_cancel,
                    w_gen,
                    w_shared,
                    profile,
                    audio_only,
                    initial_wid,
                );
            })
            .map_err(ViduError::Io)?;

        Ok(Self {
            libs,
            tx,
            cancel_active,
            generation,
            worker: Some(worker),
            shared,
        })
    }

    pub fn loaded_dir(&self) -> &Path {
        &self.libs.loaded_dir
    }

    fn bump_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn next_generation(&self) -> u64 {
        let g = self.bump_generation();
        if let Some(flag) = self.cancel_active.lock().as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
        g
    }

    fn send(&self, cmd: WorkerCmd) -> Result<()> {
        self.tx.send(cmd).map_err(|_| ViduError::EngineUnavailable {
            engine: "native",
            reason: "native playback worker thread exited".into(),
        })
    }
}

impl PlaybackBackend for NativeBackend {
    fn name(&self) -> &'static str {
        "native-rust"
    }

    fn is_real_engine(&self) -> bool {
        true
    }

    fn load(&mut self, source: &str) -> Result<()> {
        let generation = self.next_generation();
        self.send(WorkerCmd::Load {
            source: source.to_string(),
            generation,
        })
    }

    fn set_paused(&mut self, paused: bool) -> Result<()> {
        self.send(WorkerCmd::Pause(paused))
    }

    fn stop(&mut self) -> Result<()> {
        let generation = self.next_generation();
        self.send(WorkerCmd::Stop { generation })
    }

    fn seek_absolute(&mut self, seconds: f64) -> Result<()> {
        let generation = self.bump_generation();
        self.send(WorkerCmd::Seek {
            target_secs: seconds.max(0.0),
            exact: true,
            generation,
        })
    }

    fn seek_relative(&mut self, delta_seconds: f64) -> Result<()> {
        let generation = self.bump_generation();
        // Negative/relative handled cleanly inside worker using current clock if needed;
        // `ViduPlayer` tracks snapshot position and calls `seek_absolute` on relative seeks when desired.
        self.send(WorkerCmd::Seek {
            target_secs: delta_seconds,
            exact: false,
            generation,
        })
    }

    fn seek_exact(&mut self, seconds: f64) -> Result<()> {
        self.seek_absolute(seconds)
    }

    fn set_volume(&mut self, volume: f64) -> Result<()> {
        self.send(WorkerCmd::SetVolume(volume.clamp(0.0, 150.0)))
    }

    fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.send(WorkerCmd::SetMuted(muted))
    }

    fn set_speed(&mut self, speed: f64) -> Result<()> {
        self.send(WorkerCmd::SetSpeed(speed.clamp(0.25, 4.0)))
    }

    fn select_audio_track(&mut self, id: Option<i64>) -> Result<()> {
        self.send(WorkerCmd::SelectAudioTrack(id))
    }

    fn select_subtitle_track(&mut self, id: Option<i64>) -> Result<()> {
        self.send(WorkerCmd::SelectSubtitleTrack(id))
    }

    fn add_subtitle_file(&mut self, path: &str) -> Result<()> {
        self.send(WorkerCmd::AddSubtitle(path.to_string()))
    }

    fn apply_profile(&mut self, profile: MemoryProfile, audio_only: bool) -> Result<()> {
        self.send(WorkerCmd::SetProfile { profile, audio_only })
    }

    fn set_video_window(&mut self, handle: usize) -> Result<()> {
        self.send(WorkerCmd::SetWindow(handle))
    }

    fn resize_video_viewport(&mut self, width: u32, height: u32) {
        let _ = self.tx.send(WorkerCmd::ResizeViewport(width, height));
    }

    fn set_aspect_ratio(&mut self, ratio: AspectRatio) -> Result<()> {
        self.send(WorkerCmd::SetAspect(ratio))
    }

    fn set_hwdec_mode(&mut self, mode: HwdecMode) -> Result<()> {
        self.send(WorkerCmd::SetHwdec(mode))
    }

    fn set_video_color(&mut self, color: VideoColor) -> Result<()> {
        self.send(WorkerCmd::SetVideoColor(color))
    }

    fn set_video_zoom(&mut self, zoom: f64) -> Result<()> {
        self.send(WorkerCmd::SetVideoZoom(zoom))
    }

    fn set_video_flip(&mut self, hflip: bool, vflip: bool) -> Result<()> {
        self.send(WorkerCmd::SetVideoFlip { hflip, vflip })
    }

    fn set_subtitle_style(&mut self, style: &SubtitleStyle) -> Result<()> {
        self.send(WorkerCmd::SetSubStyle(style.clone()))
    }

    fn frame_step(&mut self, forward: bool) -> Result<()> {
        self.send(WorkerCmd::FrameStep { forward })
    }

    fn screenshot(&mut self, path: &str, mode: ScreenshotMode) -> Result<()> {
        let st = self.shared.lock();
        if !st.last_bgra.is_empty() && st.last_w > 0 && st.last_h > 0 {
            write_bgra_png(Path::new(path), &st.last_bgra, st.last_w, st.last_h)?;
            return Ok(());
        }
        drop(st);
        self.send(WorkerCmd::Screenshot {
            path: path.to_string(),
            _mode: mode,
        })
    }

    fn set_audio_eq(&mut self, preset: &AudioEqPreset) -> Result<()> {
        self.send(WorkerCmd::SetAudioEq(preset.clone()))
    }

    fn set_audio_delay(&mut self, secs: f64) -> Result<()> {
        self.send(WorkerCmd::SetAudioDelay(secs.clamp(-30.0, 30.0)))
    }

    fn set_video_rotate(&mut self, degrees: i32) -> Result<()> {
        self.send(WorkerCmd::SetVideoRotate(degrees.rem_euclid(360)))
    }

    fn set_deinterlace(&mut self, enabled: bool) -> Result<()> {
        if !enabled {
            Ok(())
        } else {
            Err(ViduError::Unsupported {
                engine: "native-rust",
                feature: "deinterlace",
            })
        }
    }

    fn set_deband(&mut self, enabled: bool) -> Result<()> {
        if !enabled {
            Ok(())
        } else {
            Err(ViduError::Unsupported {
                engine: "native-rust",
                feature: "deband",
            })
        }
    }

    fn set_tone_mapping(&mut self, tm: ToneMapping) -> Result<()> {
        if tm == ToneMapping::Auto {
            Ok(())
        } else {
            Err(ViduError::Unsupported {
                engine: "native-rust",
                feature: "tone_mapping",
            })
        }
    }

    fn set_audio_channels(&mut self, ch: AudioChannels) -> Result<()> {
        self.send(WorkerCmd::SetAudioChannels(ch))
    }

    fn set_pitch_correction(&mut self, enabled: bool) -> Result<()> {
        self.send(WorkerCmd::SetPitchCorrection(enabled))
    }
}

impl Drop for NativeBackend {
    fn drop(&mut self) {
        let _ = self.next_generation();
        let _ = self.tx.send(WorkerCmd::Shutdown);
        if let Some(join) = self.worker.take() {
            let _ = join.join();
        }
    }
}

fn profile_forward_bytes(profile: MemoryProfile) -> usize {
    match profile {
        MemoryProfile::LowRam => 16 * 1024 * 1024,
        MemoryProfile::Balanced => 48 * 1024 * 1024,
        MemoryProfile::HighQuality => 128 * 1024 * 1024,
    }
}

fn profile_threads(profile: MemoryProfile) -> i32 {
    match profile {
        MemoryProfile::LowRam => 2,
        MemoryProfile::Balanced => 4,
        MemoryProfile::HighQuality => 0,
    }
}

struct ActiveMedia {
    fmt: AvFormatCtx,
    cancel: Arc<AtomicBool>,
    generation: u64,
    duration_secs: f64,
    video_stream: Option<ffmpeg::StreamMeta>,
    audio_stream: Option<ffmpeg::StreamMeta>,
    embedded_subs: Vec<(i64, ffmpeg::StreamMeta, Option<AvCodecCtx>, SubtitleTrack)>,
    video_dec: Option<AvCodecCtx>,
    audio_dec: Option<AvCodecCtx>,
    hw_active_label: String,
    swr: Option<SwrCtx>,
    sws: Option<SwsCtx>,
    v_queue: PacketQueue,
    a_queue: PacketQueue,
    pkt_pool: Vec<AvPacket>,
    v_frame: AvFrame,
    v_sw_frame: AvFrame,
    a_frame: AvFrame,
    pending_video: Option<(f64, bool)>,
    raw_pcm: Vec<f32>,
    pending_pcm: Vec<f32>,
    pcm_offset: usize,
    pcm_base_pts: f64,
    audio_anchor_pending: bool,
    eof_reached: bool,
    eof_emitted: bool,
    v_flushed: bool,
    a_flushed: bool,
    swr_flushed: bool,
    seek_target_pts: Option<f64>,
    audio_base_pts: f64,
    audio_submitted_since_base: u64,
    presented_frames: u64,
    dropped_frames: u64,
    consumed_audio_samples: u64,
    last_pos_emit: Instant,
    last_sub_text: Option<String>,
    tracks: Vec<TrackInfo>,
}

#[allow(clippy::too_many_arguments)]
fn run_worker(
    libs: Arc<FfmpegLibs>,
    rx: Receiver<WorkerCmd>,
    bus: EventBus,
    cancel_active: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    latest_gen: Arc<AtomicU64>,
    shared: Arc<Mutex<SharedState>>,
    mut profile: MemoryProfile,
    mut audio_only: bool,
    mut wid: Option<usize>,
) {
    let mut viewport: (u32, u32) = (1280, 720);
    let mut aspect = AspectRatio::Auto;
    let mut hwdec_mode = HwdecMode::AutoSafe;
    let mut audio_channels = AudioChannels::Auto;
    let mut audio_delay_secs = 0.0f64;
    let mut pitch_correction = true;
    let mut dsp = AudioDsp::new(48_000);
    let mut color = VideoColor::default();
    let mut zoom = 0.0f64;
    let mut rotate_deg = 0i32;
    let mut hflip = false;
    let mut vflip = false;
    let mut volume = 85.0f64;
    let mut muted = false;
    let mut sub_style = SubtitleStyle::default();
    let mut sub_tracks: Vec<(i64, SubtitleTrack, String)> = Vec::new();
    let mut selected_sub: Option<i64> = None;

    let mut clock = MasterClock::new();
    let mut media: Option<ActiveMedia> = None;
    let mut bgra_buf: Vec<u8> = Vec::new();
    let mut rot_buf: Vec<u8> = Vec::new();

    #[cfg(target_os = "windows")]
    let mut wasapi: Option<wasapi::WasapiOutput> = None;
    #[cfg(target_os = "windows")]
    let mut presenter: Option<video_out::D3d11Presenter> = None;

    loop {
        // 1. Drain all pending commands first so pause/seek/stop feel instantaneous.
        loop {
            let cmd = if media.is_none() || clock.is_paused() {
                match rx.recv_timeout(Duration::from_millis(25)) {
                    Ok(c) => Some(c),
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
                }
            } else {
                rx.try_recv().ok()
            };
            let Some(cmd) = cmd else { break };

            match cmd {
                WorkerCmd::Shutdown => {
                    drop(media.take());
                    return;
                }
                WorkerCmd::Stop { generation } => {
                    media = None;
                    #[cfg(target_os = "windows")]
                    if let Some(w) = wasapi.as_mut() {
                        w.flush();
                    }
                    clock.reset(0.0);
                    clock.set_paused(true);
                    bus.clear_stale_playback();
                    bus.push(PlayerEvent::PositionChanged {
                        position_secs: 0.0,
                        duration_secs: 0.0,
                    });
                    bus.push(PlayerEvent::StateChanged(PlaybackStatus::Stopped));
                    let _ = generation;
                }
                WorkerCmd::Pause(p) => {
                    clock.set_paused(p);
                    #[cfg(target_os = "windows")]
                    if let Some(w) = wasapi.as_mut() {
                        if p {
                            w.stop();
                        } else {
                            let _ = w.start();
                        }
                    }
                    if media.is_some() {
                        bus.push(PlayerEvent::StateChanged(if p {
                            PlaybackStatus::Paused
                        } else {
                            PlaybackStatus::Playing
                        }));
                    }
                }
                WorkerCmd::SetVolume(v) => {
                    volume = v;
                    bus.push(PlayerEvent::VolumeChanged { volume, muted });
                }
                WorkerCmd::SetMuted(m) => {
                    muted = m;
                    bus.push(PlayerEvent::VolumeChanged { volume, muted });
                }
                WorkerCmd::SetSpeed(s) => {
                    clock.set_speed(s);
                    bus.push(PlayerEvent::SpeedChanged(s));
                }
                WorkerCmd::SetProfile {
                    profile: p,
                    audio_only: ao,
                } => {
                    profile = p;
                    audio_only = ao;
                    if let Some(m) = media.as_mut() {
                        let cap = profile_forward_bytes(profile);
                        m.v_queue.max_bytes = (cap * 3) / 4;
                        m.a_queue.max_bytes = cap / 4;
                    }
                    if ao {
                        #[cfg(target_os = "windows")]
                        {
                            presenter = None;
                        }
                    }
                }
                WorkerCmd::SetWindow(h) => {
                    wid = (h != 0).then_some(h);
                    #[cfg(target_os = "windows")]
                    {
                        presenter = None;
                    }
                }
                WorkerCmd::ResizeViewport(w, h) => {
                    viewport = (w.max(16), h.max(16));
                    #[cfg(target_os = "windows")]
                    if let Some(p) = presenter.as_mut() {
                        let _ = p.resize(viewport.0, viewport.1);
                    }
                }
                WorkerCmd::SetAspect(a) => aspect = a,
                WorkerCmd::SetHwdec(mode) => hwdec_mode = mode,
                WorkerCmd::SetAudioEq(eq) => dsp.set_eq(eq),
                WorkerCmd::SetAudioChannels(ch) => audio_channels = ch,
                WorkerCmd::SetAudioDelay(d) => audio_delay_secs = d,
                WorkerCmd::SetPitchCorrection(pc) => pitch_correction = pc,
                WorkerCmd::SetVideoColor(c) => color = c,
                WorkerCmd::SetVideoZoom(z) => zoom = z,
                WorkerCmd::SetVideoRotate(deg) => rotate_deg = deg,
                WorkerCmd::SetVideoFlip { hflip: hf, vflip: vf } => {
                    hflip = hf;
                    vflip = vf;
                }
                WorkerCmd::SetSubStyle(st) => {
                    sub_style = st;
                    if !sub_style.visible {
                        bus.push(PlayerEvent::SubtitleCueChanged(None));
                    }
                }
                WorkerCmd::AddSubtitle(path) => {
                    if let Ok(tr) = SubtitleTrack::from_file(Path::new(&path)) {
                        let max_ext = sub_tracks.iter().map(|(id, _, _)| *id).max().unwrap_or(0);
                        let max_emb = media
                            .as_ref()
                            .and_then(|m| m.embedded_subs.iter().map(|(id, _, _, _)| *id).max())
                            .unwrap_or(0);
                        let next_id = max_ext.max(max_emb) + 1;
                        sub_tracks.push((next_id, tr, display_title(&path)));
                        selected_sub = Some(next_id);
                        if let Some(m) = media.as_mut() {
                            m.tracks.retain(|t| t.kind != TrackKind::Subtitle || !t.external);
                            for t in &mut m.tracks {
                                if t.kind == TrackKind::Subtitle {
                                    t.selected = false;
                                }
                            }
                            for (id, _, title) in &sub_tracks {
                                m.tracks.push(TrackInfo {
                                    id: *id,
                                    kind: TrackKind::Subtitle,
                                    title: title.clone(),
                                    lang: None,
                                    codec: Some("external".into()),
                                    selected: Some(*id) == selected_sub,
                                    external: true,
                                });
                            }
                            m.last_sub_text = None;
                            bus.push(PlayerEvent::TracksUpdated(m.tracks.clone()));
                        }
                    }
                }
                WorkerCmd::SelectSubtitleTrack(id) => {
                    selected_sub = id;
                    if let Some(m) = media.as_mut() {
                        for t in &mut m.tracks {
                            if t.kind == TrackKind::Subtitle {
                                t.selected = Some(t.id) == id;
                            }
                        }
                        bus.push(PlayerEvent::TracksUpdated(m.tracks.clone()));
                        m.last_sub_text = None;
                    }
                    if id.is_none() {
                        bus.push(PlayerEvent::SubtitleCueChanged(None));
                    }
                }
                WorkerCmd::SelectAudioTrack(id) => {
                    if let Some(m) = media.as_mut() {
                        if let Some(req) = id {
                            let st = m.fmt.streams().into_iter().find(|s| s.index as i64 == req && s.media_type == AVMEDIA_TYPE_AUDIO);
                            if let Some(stream) = st {
                                if let Ok(dec) = AvCodecCtx::open_from_stream(Arc::clone(&libs), &m.fmt, &stream, 2) {
                                    m.audio_stream = Some(stream);
                                    m.audio_dec = Some(dec);
                                    m.swr = None;
                                    m.pending_pcm.clear();
                                    m.pcm_offset = 0;
                                    for t in &mut m.tracks {
                                        if t.kind == TrackKind::Audio {
                                            t.selected = t.id == req;
                                        }
                                    }
                                    bus.push(PlayerEvent::TracksUpdated(m.tracks.clone()));
                                }
                            }
                        }
                    }
                }
                WorkerCmd::Seek {
                    target_secs,
                    exact,
                    generation,
                } => {
                    if generation != latest_gen.load(Ordering::SeqCst) {
                        continue;
                    }
                    if let Some(m) = media.as_mut() {
                        let resolved = if exact {
                            target_secs.clamp(0.0, m.duration_secs.max(target_secs))
                        } else {
                            (clock.now_secs() + target_secs).clamp(0.0, m.duration_secs.max(0.0))
                        };
                        if let Err(err) = m.fmt.seek_backward_secs(resolved) {
                            bus.push(PlayerEvent::LogMessage {
                                level: "error".into(),
                                text: format!("Seek failed: {err}"),
                            });
                            continue;
                        }
                        m.v_queue.clear(&mut m.pkt_pool);
                        m.a_queue.clear(&mut m.pkt_pool);
                        if let Some(vd) = m.video_dec.as_mut() {
                            vd.flush();
                        }
                        if let Some(ad) = m.audio_dec.as_mut() {
                            ad.flush();
                        }
                        m.pending_video = None;
                        m.raw_pcm.clear();
                        m.pending_pcm.clear();
                        m.pcm_offset = 0;
                        m.audio_anchor_pending = true;
                        m.eof_reached = false;
                        m.eof_emitted = false;
                        m.v_flushed = false;
                        m.a_flushed = false;
                        m.swr_flushed = false;
                        m.seek_target_pts = Some(resolved);
                        m.audio_base_pts = resolved;
                        m.audio_submitted_since_base = 0;
                        m.last_sub_text = None;
                        m.generation = generation;
                        dsp.reset();
                        #[cfg(target_os = "windows")]
                        if let Some(w) = wasapi.as_mut() {
                            w.flush();
                        }
                        clock.reset(resolved);
                        bus.clear_stale_playback();
                        bus.push(PlayerEvent::SubtitleCueChanged(None));
                        bus.push(PlayerEvent::PositionChanged {
                            position_secs: resolved,
                            duration_secs: m.duration_secs,
                        });
                    }
                }
                WorkerCmd::FrameStep { forward } => {
                    if let Some(m) = media.as_mut() {
                        clock.set_paused(true);
                        m.pending_video = None;
                        bus.push(PlayerEvent::StateChanged(PlaybackStatus::Paused));
                        if !forward {
                            let step = frame_duration_secs(m);
                            let back = (clock.now_secs() - step * 1.25).max(0.0);
                            if m.fmt.seek_backward_secs(back).is_ok() {
                                m.v_queue.clear(&mut m.pkt_pool);
                                m.a_queue.clear(&mut m.pkt_pool);
                                if let Some(vd) = m.video_dec.as_mut() {
                                    vd.flush();
                                }
                                if let Some(ad) = m.audio_dec.as_mut() {
                                    ad.flush();
                                }
                                m.raw_pcm.clear();
                                m.pending_pcm.clear();
                                m.pcm_offset = 0;
                                m.audio_anchor_pending = true;
                                m.swr_flushed = false;
                                m.eof_reached = false;
                                m.eof_emitted = false;
                                m.v_flushed = false;
                                m.a_flushed = false;
                                dsp.reset();
                                #[cfg(target_os = "windows")]
                                if let Some(w) = wasapi.as_mut() {
                                    w.flush();
                                }
                                clock.reset(back);
                                m.seek_target_pts = Some(back);
                            }
                        }
                        // Ensure packets exist before stepping.
                        fill_packet_queues(m, &libs);
                        if let Some((pts, ok)) = decode_next_video_frame(&libs, m) {
                            if ok {
                                #[cfg(target_os = "windows")]
                                present_video_frame(
                                    &libs, m, &mut presenter, wid, viewport, aspect, color, zoom,
                                    rotate_deg, hflip, vflip, &mut bgra_buf, &mut rot_buf, &shared,
                                );
                                m.presented_frames += 1;
                                clock.reset(pts);
                                bus.push(PlayerEvent::PositionChanged {
                                    position_secs: pts,
                                    duration_secs: m.duration_secs,
                                });
                            }
                        }
                    }
                }
                WorkerCmd::Screenshot { path, _mode: _ } => {
                    let st = shared.lock();
                    if !st.last_bgra.is_empty() && st.last_w > 0 && st.last_h > 0 {
                        if let Err(err) = write_bgra_png(Path::new(&path), &st.last_bgra, st.last_w, st.last_h) {
                            bus.push(PlayerEvent::LogMessage {
                                level: "error".into(),
                                text: format!("Screenshot failed: {err}"),
                            });
                        }
                    }
                }
                WorkerCmd::Load { source, generation } => {
                    if generation != latest_gen.load(Ordering::SeqCst) {
                        continue;
                    }
                    // Drop old media & reset outputs cleanly before opening new source.
                    media = None;
                    sub_tracks.clear();
                    selected_sub = None;
                    #[cfg(target_os = "windows")]
                    if let Some(w) = wasapi.as_mut() {
                        w.flush();
                    }
                    bus.clear_stale_playback();
                    bus.push(PlayerEvent::StateChanged(PlaybackStatus::Loading));

                    let cancel = Arc::new(AtomicBool::new(false));
                    *cancel_active.lock() = Some(Arc::clone(&cancel));
                    match open_media(&libs, &source, cancel, generation, profile, audio_only, hwdec_mode) {
                        Ok(mut m) => {
                            let kind = classify_source(&source);
                            let dur = m.duration_secs;
                            let vw = m.video_stream.as_ref().map(|s| s.width.max(0) as u32).unwrap_or(0);
                            let vh = m.video_stream.as_ref().map(|s| s.height.max(0) as u32).unwrap_or(0);
                            let vcodec = m.video_stream.as_ref().map(|s| s.codec_name.clone());
                            let acodec = m.audio_stream.as_ref().map(|s| s.codec_name.clone());
                            let fps = m.video_stream.as_ref().map(|s| s.fps).unwrap_or(0.0);

                            bus.push(PlayerEvent::MediaLoaded {
                                title: display_title(&source),
                                kind,
                                duration_secs: dur,
                            });
                            bus.push(PlayerEvent::VideoDimensions { width: vw, height: vh });
                            bus.push(PlayerEvent::VideoCodecChanged(vcodec));
                            bus.push(PlayerEvent::AudioCodecChanged(acodec));
                            bus.push(PlayerEvent::FpsChanged(fps));
                            bus.push(PlayerEvent::HwdecChanged(Some(m.hw_active_label.clone())));
                            bus.push(PlayerEvent::TracksUpdated(m.tracks.clone()));
                            let chapters: Vec<ChapterInfo> = m
                                .fmt
                                .chapters()
                                .into_iter()
                                .enumerate()
                                .map(|(i, c)| ChapterInfo {
                                    index: i as i64,
                                    title: c.title,
                                    time_secs: c.time_secs,
                                })
                                .collect();
                            bus.push(PlayerEvent::ChaptersUpdated(chapters));

                            dsp.reset();
                            // Reset WASAPI device if audio stream is present; skip video surface for audio-only.
                            #[cfg(target_os = "windows")]
                            if let Some(ref a_st) = m.audio_stream {
                                let sr = m
                                    .audio_dec
                                    .as_ref()
                                    .map(|d| d.sample_rate().max(0) as u32)
                                    .unwrap_or(48_000);
                                dsp.set_sample_rate(sr);
                                if wasapi.is_none() || wasapi.as_ref().is_some_and(|w| w.sample_rate() != sr) {
                                    wasapi = wasapi::WasapiOutput::open_stereo_f32(sr).ok();
                                } else if let Some(w) = wasapi.as_mut() {
                                    w.flush();
                                }
                                let _ = a_st;
                            } else {
                                #[cfg(target_os = "windows")]
                                if let Some(w) = wasapi.as_mut() {
                                    w.flush();
                                }
                            }
                            if m.video_stream.is_none() {
                                #[cfg(target_os = "windows")]
                                {
                                    presenter = None;
                                }
                            }

                            m.last_pos_emit = Instant::now();
                            clock.reset(0.0);
                            clock.set_paused(false);
                            media = Some(m);
                            bus.push(PlayerEvent::StateChanged(PlaybackStatus::Playing));
                        }
                        Err(err) => {
                            bus.push(PlayerEvent::LogMessage {
                                level: "error".into(),
                                text: format!("Failed to open '{source}': {err}"),
                            });
                            bus.push(PlayerEvent::StateChanged(PlaybackStatus::Error));
                            bus.push(PlayerEvent::EndOfFile {
                                generation,
                                reached_eof: false,
                                error: Some(err.to_string()),
                            });
                        }
                    }
                }
            }
        }

        // 2. Drive active playback loop when not paused.
        let Some(m) = media.as_mut() else { continue };
        if clock.is_paused() || m.eof_emitted {
            continue;
        }
        // Keep active media synced to latest seek generation (never cancel the same file on seek).
        if m.generation != latest_gen.load(Ordering::SeqCst) {
            continue;
        }

        // Fill byte-bounded packet queues without blocking UI.
        fill_packet_queues(m, &libs);

        // Pump audio output & update real heard-sample master clock.
        let gain = if muted { 0.0 } else { (volume / 100.0).clamp(0.0, 1.5) as f32 };
        let audio_done = pump_audio(
            &libs,
            m,
            #[cfg(target_os = "windows")]
            &mut wasapi,
            gain,
            &mut dsp,
            audio_channels,
            audio_delay_secs,
            pitch_correction,
            &mut clock,
        );

        // Decode & schedule video frame against master clock.
        let mut sleep_hint = Duration::from_millis(2);
        let video_done = if m.video_dec.is_some() {
            if m.pending_video.is_none() {
                m.pending_video = decode_next_video_frame(&libs, m);
            }
            if let Some((pts, true)) = m.pending_video {
                if let Some(target) = m.seek_target_pts {
                    let frame_dur = frame_duration_secs(m);
                    if pts + frame_dur * 0.5 < target {
                        m.pending_video = None;
                        false
                    } else {
                        m.seek_target_pts = None;
                        #[cfg(target_os = "windows")]
                        present_video_frame(
                            &libs, m, &mut presenter, wid, viewport, aspect, color, zoom,
                            rotate_deg, hflip, vflip, &mut bgra_buf, &mut rot_buf, &shared,
                        );
                        m.presented_frames += 1;
                        m.pending_video = None;
                        false
                    }
                } else {
                    let frame_dur = frame_duration_secs(m);
                    match schedule_frame(pts, clock.now_secs(), frame_dur) {
                        FrameDecision::Hold(wait) => {
                            sleep_hint = Duration::from_secs_f64(wait.min(0.008));
                            false
                        }
                        FrameDecision::Present => {
                            #[cfg(target_os = "windows")]
                            present_video_frame(
                                &libs, m, &mut presenter, wid, viewport, aspect, color, zoom,
                                rotate_deg, hflip, vflip, &mut bgra_buf, &mut rot_buf, &shared,
                            );
                            m.presented_frames += 1;
                            m.pending_video = None;
                            false
                        }
                        FrameDecision::Drop => {
                            m.dropped_frames += 1;
                            m.pending_video = None;
                            false
                        }
                    }
                }
            } else {
                m.eof_reached && m.v_queue.items.is_empty() && m.v_flushed
            }
        } else {
            true
        };

        // Emit throttled coalesced position, subtitle cue, and queue telemetry.
        let now_pts = clock.now_secs();
        if m.last_pos_emit.elapsed() >= Duration::from_millis(60) {
            m.last_pos_emit = Instant::now();
            bus.push(PlayerEvent::PositionChanged {
                position_secs: now_pts,
                duration_secs: m.duration_secs,
            });
            bus.push(PlayerEvent::Telemetry {
                queued_packet_bytes: m.v_queue.bytes + m.a_queue.bytes,
                live_video_frames: usize::from(m.pending_video.is_some()),
                presented_frames: m.presented_frames,
                dropped_frames: m.dropped_frames,
                consumed_audio_samples: m.consumed_audio_samples,
            });
            if sub_style.visible {
                if let Some(sel) = selected_sub {
                    let ext_cue = sub_tracks
                        .iter()
                        .find(|(id, _, _)| *id == sel)
                        .and_then(|(_, tr, _)| tr.active_text(now_pts, sub_style.delay_secs));
                    let next_text = ext_cue.or_else(|| {
                        m.embedded_subs
                            .iter()
                            .find(|(id, _, _, _)| *id == sel)
                            .and_then(|(_, _, _, tr)| tr.active_text(now_pts, sub_style.delay_secs))
                    });
                    if next_text != m.last_sub_text {
                        m.last_sub_text = next_text.clone();
                        bus.push(PlayerEvent::SubtitleCueChanged(next_text));
                    }
                }
            }
        }

        // Clean single EOF emission after both decoders & audio output drain.
        if m.eof_reached && audio_done && video_done && !m.eof_emitted {
            m.eof_emitted = true;
            bus.push(PlayerEvent::PositionChanged {
                position_secs: m.duration_secs.max(now_pts),
                duration_secs: m.duration_secs,
            });
            bus.push(PlayerEvent::Telemetry {
                queued_packet_bytes: 0,
                live_video_frames: 0,
                presented_frames: m.presented_frames,
                dropped_frames: m.dropped_frames,
                consumed_audio_samples: m.consumed_audio_samples,
            });
            bus.push(PlayerEvent::StateChanged(PlaybackStatus::Ended));
            bus.push(PlayerEvent::EndOfFile {
                generation: m.generation,
                reached_eof: true,
                error: None,
            });
            continue;
        }

        thread::sleep(sleep_hint);
    }
}

fn open_media(
    libs: &Arc<FfmpegLibs>,
    source: &str,
    cancel: Arc<AtomicBool>,
    generation: u64,
    profile: MemoryProfile,
    audio_only: bool,
    hwdec_mode: HwdecMode,
) -> Result<ActiveMedia> {
    let fmt = AvFormatCtx::open(Arc::clone(libs), source, Arc::clone(&cancel))?;
    let streams = fmt.streams();
    let duration_secs = fmt.duration_secs();

    let mut video_stream = None;
    let mut audio_stream = None;
    let mut embedded_subs = Vec::new();
    let mut tracks = Vec::new();
    for s in &streams {
        match s.media_type {
            AVMEDIA_TYPE_VIDEO if !audio_only && video_stream.is_none() => {
                tracks.push(TrackInfo {
                    id: s.index as i64,
                    kind: TrackKind::Video,
                    title: if s.title.is_empty() {
                        format!("{}×{}", s.width, s.height)
                    } else {
                        s.title.clone()
                    },
                    lang: s.lang.clone(),
                    codec: Some(s.codec_name.clone()),
                    selected: true,
                    external: false,
                });
                video_stream = Some(s.clone());
            }
            AVMEDIA_TYPE_VIDEO if !audio_only => {
                tracks.push(TrackInfo {
                    id: s.index as i64,
                    kind: TrackKind::Video,
                    title: s.title.clone(),
                    lang: s.lang.clone(),
                    codec: Some(s.codec_name.clone()),
                    selected: false,
                    external: false,
                });
            }
            AVMEDIA_TYPE_AUDIO => {
                let pick = audio_stream.is_none();
                tracks.push(TrackInfo {
                    id: s.index as i64,
                    kind: TrackKind::Audio,
                    title: s.title.clone(),
                    lang: s.lang.clone(),
                    codec: Some(s.codec_name.clone()),
                    selected: pick,
                    external: false,
                });
                if pick {
                    audio_stream = Some(s.clone());
                }
            }
            AVMEDIA_TYPE_SUBTITLE => {
                let dec = AvCodecCtx::open_from_stream(Arc::clone(libs), &fmt, s, 1).ok();
                let id = s.index as i64;
                tracks.push(TrackInfo {
                    id,
                    kind: TrackKind::Subtitle,
                    title: s.title.clone(),
                    lang: s.lang.clone(),
                    codec: Some(s.codec_name.clone()),
                    selected: false,
                    external: false,
                });
                embedded_subs.push((id, s.clone(), dec, SubtitleTrack::default()));
            }
            _ => {}
        }
    }

    if video_stream.is_none() && audio_stream.is_none() {
        return Err(ViduError::InvalidSource(
            "no playable audio or video streams found".into(),
        ));
    }

    let threads = profile_threads(profile);
    let mut hw_active_label = "native-sw".to_string();
    let video_dec = match &video_stream {
        Some(vs) => {
            let try_hw = matches!(hwdec_mode, HwdecMode::AutoSafe | HwdecMode::AutoCopy);
            let hw_opened = if try_hw {
                HwDeviceCtx::try_create_d3d11va(Arc::clone(libs))
                    .ok()
                    .and_then(|hw| {
                        AvCodecCtx::open_from_stream_hw(Arc::clone(libs), &fmt, vs, threads, Some(hw))
                            .ok()
                    })
            } else {
                None
            };
            if let Some(ctx) = hw_opened {
                hw_active_label = "d3d11va-copy".into();
                Some(ctx)
            } else {
                Some(AvCodecCtx::open_from_stream(Arc::clone(libs), &fmt, vs, threads)?)
            }
        }
        None => None,
    };
    let audio_dec = match &audio_stream {
        Some(aus) => Some(AvCodecCtx::open_from_stream(Arc::clone(libs), &fmt, aus, 1)?),
        None => None,
    };

    let cap = profile_forward_bytes(profile);
    Ok(ActiveMedia {
        fmt,
        cancel,
        generation,
        duration_secs,
        video_stream,
        audio_stream,
        embedded_subs,
        video_dec,
        audio_dec,
        hw_active_label,
        swr: None,
        sws: None,
        v_queue: PacketQueue::new((cap * 3) / 4),
        a_queue: PacketQueue::new(cap / 4),
        pkt_pool: Vec::new(),
        v_frame: AvFrame::new(Arc::clone(libs))?,
        v_sw_frame: AvFrame::new(Arc::clone(libs))?,
        a_frame: AvFrame::new(Arc::clone(libs))?,
        pending_video: None,
        raw_pcm: Vec::new(),
        pending_pcm: Vec::new(),
        pcm_offset: 0,
        pcm_base_pts: 0.0,
        audio_anchor_pending: true,
        eof_reached: false,
        eof_emitted: false,
        v_flushed: false,
        a_flushed: false,
        swr_flushed: false,
        seek_target_pts: None,
        audio_base_pts: 0.0,
        audio_submitted_since_base: 0,
        presented_frames: 0,
        dropped_frames: 0,
        consumed_audio_samples: 0,
        last_pos_emit: Instant::now(),
        last_sub_text: None,
        tracks,
    })
}

fn fill_packet_queues(m: &mut ActiveMedia, libs: &Arc<FfmpegLibs>) {
    let v_idx = m.video_stream.as_ref().map(|s| s.index);
    let a_idx = m.audio_stream.as_ref().map(|s| s.index);
    let has_v = v_idx.is_some();
    let has_a = a_idx.is_some();
    const EMERGENCY_SLACK: usize = 4 * 1024 * 1024;

    for _ in 0..24 {
        if m.eof_reached {
            break;
        }
        let v_full = has_v && m.v_queue.is_full();
        let a_full = has_a && m.a_queue.is_full();
        // Avoid demux deadlock when one queue hits budget while the other is completely empty.
        let need_v_starved = has_v && m.v_queue.items.is_empty() && m.a_queue.bytes < m.a_queue.max_bytes + EMERGENCY_SLACK;
        let need_a_starved = has_a && m.a_queue.items.is_empty() && m.v_queue.bytes < m.v_queue.max_bytes + EMERGENCY_SLACK;
        if (v_full || a_full) && !need_v_starved && !need_a_starved {
            break;
        }
        let mut pkt = m.pkt_pool.pop().or_else(|| AvPacket::new(Arc::clone(libs)).ok());
        let Some(ref mut p) = pkt else { break };
        let rc = m.fmt.read_packet(p);
        if rc == AVERROR_EOF {
            m.eof_reached = true;
            p.unref();
            m.pkt_pool.push(pkt.unwrap());
            break;
        }
        if rc < 0 {
            p.unref();
            m.pkt_pool.push(pkt.unwrap());
            if m.cancel.load(Ordering::Relaxed) {
                break;
            }
            m.eof_reached = true;
            break;
        }
        let si = p.stream_index();
        let owned = pkt.unwrap();
        if Some(si) == v_idx {
            m.v_queue.push(owned);
        } else if Some(si) == a_idx {
            m.a_queue.push(owned);
        } else {
            let mut sub_p = owned;
            if let Some((_, st, Some(dec), tr)) = m
                .embedded_subs
                .iter_mut()
                .find(|(_, st, _, _)| st.index == si)
            {
                if let Some(decoded) = dec.decode_subtitle(&sub_p, st.time_base) {
                    tr.push_live_cue(SubtitleCue {
                        start_secs: decoded.start_secs,
                        end_secs: decoded.end_secs,
                        text: decoded.text,
                    });
                }
            }
            sub_p.unref();
            if m.pkt_pool.len() < 128 {
                m.pkt_pool.push(sub_p);
            }
        }
    }
}

fn decode_next_video_frame(libs: &FfmpegLibs, m: &mut ActiveMedia) -> Option<(f64, bool)> {
    let tb = m.video_stream.as_ref()?.time_base.to_f64();
    let dec = m.video_dec.as_mut()?;

    loop {
        m.v_frame.unref();
        let r = dec.receive_frame(&mut m.v_frame);
        if r >= 0 {
            let raw = m.v_frame.best_pts();
            if AvCodecCtx::is_d3d11_frame(&m.v_frame) {
                m.v_sw_frame.unref();
                if transfer_hw_frame(libs, &mut m.v_sw_frame, &m.v_frame).is_ok() {
                    std::mem::swap(&mut m.v_frame, &mut m.v_sw_frame);
                } else {
                    return None;
                }
            }
            let pts = if raw == AV_NOPTS_VALUE { 0.0 } else { raw as f64 * tb };
            return Some((pts, true));
        }
        if r == AVERROR_EOF {
            m.v_flushed = true;
            return None;
        }
        if r != AVERROR_EAGAIN {
            return None;
        }

        if let Some(mut pkt) = m.v_queue.pop() {
            let _ = dec.send_packet(Some(&pkt));
            pkt.unref();
            if m.pkt_pool.len() < 128 {
                m.pkt_pool.push(pkt);
            }
        } else if m.eof_reached {
            if !m.v_flushed {
                let _ = dec.send_packet(None);
                m.v_flushed = true;
                continue;
            } else {
                return None;
            }
        } else {
            return None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pump_audio(
    libs: &Arc<FfmpegLibs>,
    m: &mut ActiveMedia,
    #[cfg(target_os = "windows")] wasapi: &mut Option<wasapi::WasapiOutput>,
    gain: f32,
    dsp: &mut AudioDsp,
    audio_channels: AudioChannels,
    audio_delay_secs: f64,
    pitch_correction: bool,
    clock: &mut MasterClock,
) -> bool {
    let Some(ref a_st) = m.audio_stream else {
        return true;
    };
    let tb = a_st.time_base.to_f64();
    let Some(dec) = m.audio_dec.as_mut() else {
        return true;
    };

    #[cfg(target_os = "windows")]
    let target_rate = wasapi.as_ref().map(|w| w.sample_rate() as i32).unwrap_or(48_000);
    #[cfg(not(target_os = "windows"))]
    let target_rate = 48_000;

    // Refill stereo f32 PCM scratch if empty.
    while m.pcm_offset >= m.pending_pcm.len() {
        m.a_frame.unref();
        let r = dec.receive_frame(&mut m.a_frame);
        if r >= 0 {
            let raw_pts = m.a_frame.best_pts();
            let pts = if raw_pts == AV_NOPTS_VALUE {
                m.pcm_base_pts
            } else {
                raw_pts as f64 * tb + audio_delay_secs
            };
            if m.swr.is_none() {
                let sr = m.a_frame.sample_rate().max(dec.sample_rate()).max(8_000);
                let fmt = m.a_frame.format();
                let layout = m.a_frame.ch_layout();
                m.swr = SwrCtx::new(Arc::clone(libs), layout, fmt, sr, target_rate).ok();
                dsp.set_sample_rate(target_rate as u32);
            }
            if let Some(swr) = m.swr.as_mut() {
                m.raw_pcm.clear();
                m.pending_pcm.clear();
                m.pcm_offset = 0;
                if swr.convert_frame(&m.a_frame, &mut m.raw_pcm).is_ok() {
                    if let Some(target) = m.seek_target_pts {
                        let dur = (m.raw_pcm.len() / 2) as f64 / target_rate.max(1) as f64;
                        if pts + dur < target {
                            m.raw_pcm.clear();
                            continue;
                        }
                    }
                    if m.audio_anchor_pending {
                        m.audio_base_pts = pts.max(0.0);
                        m.audio_submitted_since_base = 0;
                        m.audio_anchor_pending = false;
                    }
                    dsp.process_stereo(
                        &m.raw_pcm,
                        &mut m.pending_pcm,
                        audio_channels,
                        clock.speed(),
                        pitch_correction,
                    );
                    m.pcm_base_pts = pts;
                }
            }
            break;
        }
        if r == AVERROR_EOF {
            m.a_flushed = true;
            if !m.swr_flushed {
                m.swr_flushed = true;
                if let Some(swr) = m.swr.as_mut() {
                    m.raw_pcm.clear();
                    if swr.flush(&mut m.raw_pcm).is_ok() && !m.raw_pcm.is_empty() {
                        m.pending_pcm.clear();
                        m.pcm_offset = 0;
                        dsp.process_stereo(
                            &m.raw_pcm,
                            &mut m.pending_pcm,
                            audio_channels,
                            clock.speed(),
                            pitch_correction,
                        );
                    }
                }
            }
            break;
        }
        if r != AVERROR_EAGAIN {
            break;
        }
        if let Some(mut pkt) = m.a_queue.pop() {
            let _ = dec.send_packet(Some(&pkt));
            pkt.unref();
            if m.pkt_pool.len() < 128 {
                m.pkt_pool.push(pkt);
            }
        } else if m.eof_reached {
            if !m.a_flushed {
                let _ = dec.send_packet(None);
                m.a_flushed = true;
                continue;
            } else {
                break;
            }
        } else {
            break;
        }
    }

    // Write PCM samples into WASAPI (or advance headless sample counter when no audio device).
    if m.pcm_offset < m.pending_pcm.len() {
        #[cfg(target_os = "windows")]
        if let Some(w) = wasapi.as_mut() {
            match w.write_stereo_f32(&m.pending_pcm[m.pcm_offset..], gain) {
                Ok(written_frames) => {
                    m.pcm_offset += written_frames * 2;
                    m.consumed_audio_samples += written_frames as u64;
                    m.audio_submitted_since_base += written_frames as u64;
                }
                Err(_) => {
                    // Recover cleanly from audio device disconnect/change.
                    *wasapi = wasapi::WasapiOutput::open_stereo_f32(target_rate as u32).ok();
                    m.audio_anchor_pending = true;
                }
            }
        } else {
            let frames = (m.pending_pcm.len() - m.pcm_offset) / 2;
            m.pcm_offset = m.pending_pcm.len();
            m.consumed_audio_samples += frames as u64;
        }
        #[cfg(not(target_os = "windows"))]
        {
            let frames = (m.pending_pcm.len() - m.pcm_offset) / 2;
            m.pcm_offset = m.pending_pcm.len();
            m.consumed_audio_samples += frames as u64;
        }
        let _ = gain;
    }

    // Keep master clock tightly anchored to the real heard-sample WASAPI clock even while draining.
    #[cfg(target_os = "windows")]
    if let Some(w) = wasapi.as_ref() {
        if w.is_started() && !m.audio_anchor_pending {
            let heard = m.audio_base_pts + w.heard_secs_since_flush() * clock.speed();
            clock.update_audio(heard);
        }
    }

    let pending_empty = m.pcm_offset >= m.pending_pcm.len();
    if m.eof_reached && m.a_queue.items.is_empty() && m.a_flushed && pending_empty {
        #[cfg(target_os = "windows")]
        if let Some(w) = wasapi.as_ref() {
            return w.buffered_latency_secs() <= 0.04;
        }
        return true;
    }
    false
}

fn frame_duration_secs(m: &ActiveMedia) -> f64 {
    let fps = m.video_stream.as_ref().map(|s| s.fps).unwrap_or(24.0);
    if fps > 1.0 { 1.0 / fps } else { 1.0 / 24.0 }
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
fn present_video_frame(
    libs: &Arc<FfmpegLibs>,
    m: &mut ActiveMedia,
    presenter: &mut Option<video_out::D3d11Presenter>,
    wid: Option<usize>,
    viewport: (u32, u32),
    aspect: AspectRatio,
    color: VideoColor,
    zoom: f64,
    rotate_deg: i32,
    hflip: bool,
    vflip: bool,
    bgra_buf: &mut Vec<u8>,
    rot_buf: &mut Vec<u8>,
    shared: &Arc<Mutex<SharedState>>,
) {
    let src_w = m.v_frame.width();
    let src_h = m.v_frame.height();
    let src_fmt = m.v_frame.format();
    if src_w <= 0 || src_h <= 0 || src_fmt < 0 {
        return;
    }
    let (win_w, win_h) = (viewport.0.max(16), viewport.1.max(16));
    let deg = rotate_deg.rem_euclid(360);
    let (eff_src_w, eff_src_h) = if deg == 90 || deg == 270 {
        (src_h as u32, src_w as u32)
    } else {
        (src_w as u32, src_h as u32)
    };
    let (off_x, off_y, dst_w, dst_h) = fit_viewport(
        win_w,
        win_h,
        eff_src_w,
        eff_src_h,
        aspect,
        zoom,
    );
    let (scale_w, scale_h) = if deg == 90 || deg == 270 {
        (dst_h, dst_w)
    } else {
        (dst_w, dst_h)
    };
    let flags = if scale_w as i32 >= src_w {
        SWS_BICUBIC
    } else {
        SWS_BILINEAR
    };
    if SwsCtx::ensure(
        &mut m.sws,
        libs,
        src_w,
        src_h,
        src_fmt,
        scale_w as i32,
        scale_h as i32,
        flags,
    )
    .is_err()
    {
        return;
    }
    let stride = scale_w as usize * 4;
    bgra_buf.resize(stride * scale_h as usize, 0);
    if let Some(sws) = m.sws.as_mut() {
        if sws.scale_to_bgra(&m.v_frame, bgra_buf, stride as i32).is_err() {
            return;
        }
    }
    apply_bgra_adjustments(
        bgra_buf,
        scale_w as usize,
        scale_h as usize,
        color.brightness,
        color.contrast,
        color.saturation,
        hflip,
        vflip,
    );
    let (final_buf, final_w, final_h) = if deg != 0 {
        let (rw, rh) = rotate_bgra(bgra_buf, scale_w as usize, scale_h as usize, deg, rot_buf);
        (rot_buf.as_slice(), rw as u32, rh as u32)
    } else {
        (bgra_buf.as_slice(), scale_w, scale_h)
    };
    {
        let mut st = shared.lock();
        st.last_bgra.clear();
        st.last_bgra.extend_from_slice(final_buf);
        st.last_w = final_w;
        st.last_h = final_h;
    }

    if let Some(hwnd) = wid {
        if presenter.is_none() {
            *presenter = video_out::D3d11Presenter::create(hwnd, win_w, win_h).ok();
        }
        if let Some(p) = presenter.as_mut() {
            if p.resize(win_w, win_h).is_ok() {
                if p.present_bgra(final_buf, final_w, final_h, off_x, off_y).is_err() {
                    // Recover cleanly from DXGI device loss on next frame.
                    *presenter = None;
                }
            }
        }
    }
}
