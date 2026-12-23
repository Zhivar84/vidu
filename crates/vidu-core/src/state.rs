use crate::controls::{
    AbLoop, AspectRatio, AudioChannels, AudioEqPreset, ChapterInfo, HwdecMode, SubtitleStyle,
    ToneMapping, VideoColor,
};
use crate::media::{MediaKind, TrackInfo};
use crate::profile::MemoryProfile;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlaybackStatus {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Stopped,
    Ended,
    Error,
}

impl PlaybackStatus {
    pub fn label_fa(self) -> &'static str {
        match self {
            Self::Idle => "آماده",
            Self::Loading => "در حال بارگذاری",
            Self::Playing => "در حال پخش",
            Self::Paused => "متوقف",
            Self::Stopped => "ایستاده",
            Self::Ended => "پایان",
            Self::Error => "خطا",
        }
    }
}

/// Snapshot of player state kept lightweight (no video/audio buffers copied into Rust heap).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub status: PlaybackStatus,
    pub backend_name: String,
    pub mpv_available: bool,
    pub source: Option<String>,
    pub title: String,
    pub kind: MediaKind,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub buffered_secs: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub profile: MemoryProfile,
    pub audio_only: bool,
    pub hwdec_active: Option<String>,
    pub hwdec_mode: HwdecMode,
    pub video_width: u32,
    pub video_height: u32,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub fps: f64,
    pub aspect_ratio: AspectRatio,
    pub video_color: VideoColor,
    pub video_zoom: f64,
    pub video_rotate: i32,
    pub video_hflip: bool,
    pub video_vflip: bool,
    pub deinterlace: bool,
    pub deband: bool,
    pub tone_mapping: ToneMapping,
    pub ontop: bool,
    pub audio_eq: AudioEqPreset,
    pub audio_channels: AudioChannels,
    pub pitch_correction: bool,
    pub audio_delay_secs: f64,
    pub sub_style: SubtitleStyle,
    pub ab_loop: AbLoop,
    pub sleep_remaining_secs: Option<u64>,
    pub shuffle: bool,
    pub chapters: Vec<ChapterInfo>,
    pub current_chapter: i64,
    pub tracks: Vec<TrackInfo>,
    pub selected_audio_track: Option<i64>,
    pub selected_sub_track: Option<i64>,
    /// Currently active subtitle line (populated by native Rust subtitle engine).
    pub active_subtitle: Option<String>,
    /// Live queue telemetry for memory verification (Stage 4).
    pub queued_packet_bytes: usize,
    pub live_video_frames: usize,
    pub presented_frames: u64,
    pub dropped_frames: u64,
    pub consumed_audio_samples: u64,
    pub generation: u64,
    pub last_error: Option<String>,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Idle,
            backend_name: "none".into(),
            mpv_available: false,
            source: None,
            title: String::new(),
            kind: MediaKind::Unknown,
            position_secs: 0.0,
            duration_secs: 0.0,
            buffered_secs: 0.0,
            volume: 85.0,
            muted: false,
            speed: 1.0,
            profile: MemoryProfile::Balanced,
            audio_only: false,
            hwdec_active: None,
            hwdec_mode: HwdecMode::AutoSafe,
            video_width: 0,
            video_height: 0,
            video_codec: None,
            audio_codec: None,
            fps: 0.0,
            aspect_ratio: AspectRatio::Auto,
            video_color: VideoColor::default(),
            video_zoom: 0.0,
            video_rotate: 0,
            video_hflip: false,
            video_vflip: false,
            deinterlace: false,
            deband: false,
            tone_mapping: ToneMapping::Auto,
            ontop: false,
            audio_eq: AudioEqPreset::Off,
            audio_channels: AudioChannels::Auto,
            pitch_correction: true,
            audio_delay_secs: 0.0,
            sub_style: SubtitleStyle::default(),
            ab_loop: AbLoop::default(),
            sleep_remaining_secs: None,
            shuffle: false,
            chapters: Vec::new(),
            current_chapter: -1,
            tracks: Vec::new(),
            selected_audio_track: None,
            selected_sub_track: None,
            active_subtitle: None,
            queued_packet_bytes: 0,
            live_video_frames: 0,
            presented_frames: 0,
            dropped_frames: 0,
            consumed_audio_samples: 0,
            generation: 0,
            last_error: None,
        }
    }
}

impl PlayerSnapshot {
    pub fn progress(&self) -> f64 {
        if self.duration_secs <= 0.0 || !self.duration_secs.is_finite() {
            0.0
        } else {
            (self.position_secs / self.duration_secs).clamp(0.0, 1.0)
        }
    }

    pub fn buffered_progress(&self) -> f64 {
        if self.duration_secs <= 0.0 || !self.duration_secs.is_finite() {
            0.0
        } else {
            (self.buffered_secs / self.duration_secs).clamp(0.0, 1.0)
        }
    }
}

/// Asynchronous events emitted on a bounded channel so memory cannot grow unbounded.
#[derive(Debug, Clone)]
pub enum PlayerEvent {
    StateChanged(PlaybackStatus),
    MediaLoaded {
        title: String,
        kind: MediaKind,
        duration_secs: f64,
    },
    PositionChanged {
        position_secs: f64,
        duration_secs: f64,
    },
    BufferedChanged(f64),
    VolumeChanged {
        volume: f64,
        muted: bool,
    },
    SpeedChanged(f64),
    VideoDimensions {
        width: u32,
        height: u32,
    },
    HwdecChanged(Option<String>),
    VideoCodecChanged(Option<String>),
    AudioCodecChanged(Option<String>),
    FpsChanged(f64),
    ChaptersUpdated(Vec<ChapterInfo>),
    ChapterChanged(i64),
    TracksUpdated(Vec<TrackInfo>),
    SubtitleCueChanged(Option<String>),
    Telemetry {
        queued_packet_bytes: usize,
        live_video_frames: usize,
        presented_frames: u64,
        dropped_frames: u64,
        consumed_audio_samples: u64,
    },
    EndOfFile {
        generation: u64,
        reached_eof: bool,
        error: Option<String>,
    },
    LogMessage {
        level: String,
        text: String,
    },
}

/// Coalescing bounded event bus that guarantees critical lifecycle events
/// (`StateChanged`, `EndOfFile`, errors, track updates) are NEVER dropped
/// even if the UI stalls while high-frequency position updates flood in.
#[derive(Clone)]
pub struct EventBus {
    inner: Arc<Mutex<EventBusInner>>,
}

struct EventBusInner {
    critical: VecDeque<PlayerEvent>,
    latest_position: Option<(f64, f64)>,
    latest_buffered: Option<f64>,
    latest_telemetry: Option<(usize, usize, u64, u64, u64)>,
    latest_subtitle: Option<Option<String>>,
    /// Soft cap for non-fatal log messages only; lifecycle events are never discarded.
    max_logs: usize,
    queued_logs: usize,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(EventBusInner {
                critical: VecDeque::with_capacity(32),
                latest_position: None,
                latest_buffered: None,
                latest_telemetry: None,
                latest_subtitle: None,
                max_logs: 64,
                queued_logs: 0,
            })),
        }
    }

    pub fn push(&self, ev: PlayerEvent) {
        let mut inner = self.inner.lock();
        match ev {
            PlayerEvent::PositionChanged {
                position_secs,
                duration_secs,
            } => {
                inner.latest_position = Some((position_secs, duration_secs));
            }
            PlayerEvent::BufferedChanged(secs) => {
                inner.latest_buffered = Some(secs);
            }
            PlayerEvent::Telemetry {
                queued_packet_bytes,
                live_video_frames,
                presented_frames,
                dropped_frames,
                consumed_audio_samples,
            } => {
                inner.latest_telemetry = Some((
                    queued_packet_bytes,
                    live_video_frames,
                    presented_frames,
                    dropped_frames,
                    consumed_audio_samples,
                ));
            }
            PlayerEvent::SubtitleCueChanged(cue) => {
                inner.latest_subtitle = Some(cue);
            }
            PlayerEvent::LogMessage { ref level, .. }
                if level != "error" && level != "fatal" =>
            {
                if inner.queued_logs < inner.max_logs {
                    inner.queued_logs += 1;
                    inner.critical.push_back(ev);
                }
            }
            critical => {
                inner.critical.push_back(critical);
            }
        }
    }

    pub fn drain(&self) -> Vec<PlayerEvent> {
        let mut inner = self.inner.lock();
        let mut out = Vec::with_capacity(inner.critical.len() + 4);
        if let Some((pos, dur)) = inner.latest_position.take() {
            out.push(PlayerEvent::PositionChanged {
                position_secs: pos,
                duration_secs: dur,
            });
        }
        if let Some(buf) = inner.latest_buffered.take() {
            out.push(PlayerEvent::BufferedChanged(buf));
        }
        if let Some((qb, lf, pf, df, cas)) = inner.latest_telemetry.take() {
            out.push(PlayerEvent::Telemetry {
                queued_packet_bytes: qb,
                live_video_frames: lf,
                presented_frames: pf,
                dropped_frames: df,
                consumed_audio_samples: cas,
            });
        }
        if let Some(cue) = inner.latest_subtitle.take() {
            out.push(PlayerEvent::SubtitleCueChanged(cue));
        }
        while let Some(ev) = inner.critical.pop_front() {
            if matches!(&ev, PlayerEvent::LogMessage { level, .. } if level != "error" && level != "fatal")
            {
                inner.queued_logs = inner.queued_logs.saturating_sub(1);
            }
            out.push(ev);
        }
        out
    }

    pub fn clear_stale_playback(&self) {
        let mut inner = self.inner.lock();
        inner.latest_position = None;
        inner.latest_buffered = None;
        inner.latest_subtitle = None;
    }
}

/// Formats seconds as `MM:SS` or `HH:MM:SS`.
pub fn format_timestamp(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "00:00".into();
    }
    let total = secs.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
