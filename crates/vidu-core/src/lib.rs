pub mod backend;
pub mod config;
pub mod controls;
pub mod error;
pub mod media;
pub mod playlist;
pub mod profile;
pub mod state;

#[cfg(feature = "mpv")]
pub mod mpv_backend;

#[cfg(feature = "native")]
pub mod native;

pub use backend::{FailedBackend, MockBackend, PlaybackBackend};
pub use config::{KeymapMode, UiLanguage, ViduConfig};
pub use controls::{
    default_screenshot_path, load_mpv_conf, parse_input_conf, parse_mpv_conf, AbLoop, AspectRatio,
    AudioChannels, AudioEqPreset, ChapterInfo, HwdecMode, ScreenshotMode, SleepTimer,
    SubtitleStyle, ToneMapping, VideoColor, EQ_BANDS_HZ,
};
pub use error::{Result, ViduError};
pub use media::{
    all_media_extensions, classify_source, discover_sibling_audio, discover_sibling_subtitles,
    display_title, MediaKind, TrackInfo, TrackKind, AUDIO_EXTENSIONS, PLAYLIST_EXTENSIONS,
    SUBTITLE_EXTENSIONS, VIDEO_EXTENSIONS,
};
pub use playlist::{load_m3u_file, parse_m3u_content, Playlist, PlaylistItem, RepeatMode};
pub use profile::{MemoryProfile, ProfileTuning};
pub use state::{format_timestamp, EventBus, PlaybackStatus, PlayerEvent, PlayerSnapshot};

use std::path::Path;

/// Explicit playback engine selector.
///
/// `Mock` is **never** chosen silently when a real engine fails to initialize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    /// Picks the compiled default engine (`native` when built without `mpv`, else `mpv`).
    Default,
    /// Forces Vidu's independent Rust engine (FFmpeg + WASAPI + D3D11).
    Native,
    /// Forces the legacy dynamic `libmpv` compatibility backend.
    Mpv,
    /// Explicit simulation backend for unit tests or UI preview (`--mock`).
    Mock,
}

/// Main cross-platform controller wrapping a playback backend, playlist, and state snapshot.
pub struct ViduPlayer {
    backend: Box<dyn PlaybackBackend>,
    bus: EventBus,
    pub snapshot: PlayerSnapshot,
    pub playlist: Playlist,
    pub config: ViduConfig,
    sleep_timer: SleepTimer,
    diagnostic: String,
    active_generation: u64,
}

impl ViduPlayer {
    /// Creates a player using the compiled default engine (`Native` or `Mpv`), or `Mock`
    /// only when `force_mock == true`. Never silently degrades a broken real engine to mock.
    pub fn new(config: ViduConfig, force_mock: bool) -> Self {
        let kind = if force_mock {
            EngineKind::Mock
        } else {
            EngineKind::Default
        };
        Self::new_with_engine(config, kind, None)
    }

    pub fn new_with_window(
        config: ViduConfig,
        force_mock: bool,
        initial_wid: Option<usize>,
    ) -> Self {
        let kind = if force_mock {
            EngineKind::Mock
        } else {
            EngineKind::Default
        };
        Self::new_with_engine(config, kind, initial_wid)
    }

    /// Strict constructor returning `Err(ViduError)` if the requested real engine fails.
    pub fn try_new(
        config: ViduConfig,
        kind: EngineKind,
        initial_wid: Option<usize>,
    ) -> Result<Self> {
        let bus = EventBus::new();
        let (backend, diagnostic) = create_backend_strict(bus.clone(), &config, kind, initial_wid)?;
        Ok(Self::from_parts(backend, bus, config, diagnostic))
    }

    /// Non-panicking constructor that wraps initialization failures in [`FailedBackend`]
    /// so UI can display an accurate diagnostic and `open()` always returns an error.
    pub fn new_with_engine(
        config: ViduConfig,
        kind: EngineKind,
        initial_wid: Option<usize>,
    ) -> Self {
        let bus = EventBus::new();
        match create_backend_strict(bus.clone(), &config, kind, initial_wid) {
            Ok((backend, diagnostic)) => Self::from_parts(backend, bus, config, diagnostic),
            Err(err) => {
                let engine_name = match kind {
                    EngineKind::Native => "native-rust",
                    EngineKind::Mpv => "libmpv",
                    EngineKind::Mock => "mock-preview",
                    EngineKind::Default => {
                        if cfg!(feature = "native") && !cfg!(feature = "mpv") {
                            "native-rust"
                        } else {
                            "libmpv"
                        }
                    }
                };
                let msg = err.to_string();
                let mut player = Self::from_parts(
                    Box::new(FailedBackend::new(engine_name, msg.clone())),
                    bus,
                    config,
                    format!("خطای راه‌اندازی موتور: {msg}"),
                );
                player.snapshot.status = PlaybackStatus::Error;
                player.snapshot.last_error = Some(msg);
                player
            }
        }
    }

    pub fn from_parts(
        mut backend: Box<dyn PlaybackBackend>,
        bus: EventBus,
        config: ViduConfig,
        diagnostic: String,
    ) -> Self {
        let _ = backend.set_volume(config.default_volume);
        let _ = backend.set_speed(config.default_speed);
        let snapshot = PlayerSnapshot {
            backend_name: backend.name().to_string(),
            mpv_available: backend.is_real_engine(),
            volume: config.default_volume,
            speed: config.default_speed,
            profile: config.profile,
            audio_only: config.audio_only_mode,
            ..PlayerSnapshot::default()
        };
        Self {
            backend,
            bus,
            snapshot,
            playlist: Playlist::new(),
            config,
            sleep_timer: SleepTimer::default(),
            diagnostic,
            active_generation: 0,
        }
    }

    pub fn diagnostic(&self) -> &str {
        &self.diagnostic
    }

    pub fn is_real_engine(&self) -> bool {
        self.backend.is_real_engine()
    }

    pub fn is_native_engine(&self) -> bool {
        self.backend.name() == "native-rust"
    }

    pub fn open(&mut self, source: impl Into<String>) -> Result<()> {
        let source = source.into();
        let trimmed = source.trim();
        if trimmed.is_empty() {
            return Err(ViduError::InvalidSource("empty media source".into()));
        }
        let kind = classify_source(trimmed);
        if kind == MediaKind::Subtitle {
            return self.add_subtitle(trimmed);
        }
        if kind == MediaKind::Playlist {
            let path = Path::new(trimmed);
            if path.is_file() {
                if let Ok(entries) = load_m3u_file(path) {
                    if !entries.is_empty() {
                        self.save_current_resume();
                        self.playlist.clear();
                        for (src, title) in entries {
                            self.playlist.push_with_title(src, title);
                        }
                        if let Some(first) = self.playlist.select(0).map(|i| i.source.clone()) {
                            return self.open_internal(&first);
                        }
                    }
                }
            }
        }
        self.save_current_resume();
        self.playlist.replace_single(trimmed);
        self.open_internal(trimmed)
    }

    pub fn enqueue(&mut self, source: impl Into<String>, autoplay_if_idle: bool) -> Result<usize> {
        let source = source.into();
        let trimmed = source.trim();
        if trimmed.is_empty() {
            return Err(ViduError::InvalidSource("empty media source".into()));
        }
        let kind = classify_source(trimmed);
        if kind == MediaKind::Subtitle {
            self.add_subtitle(trimmed)?;
            return Ok(self.playlist.current_index().unwrap_or(0));
        }
        if kind == MediaKind::Playlist {
            let path = Path::new(trimmed);
            if path.is_file() {
                if let Ok(entries) = load_m3u_file(path) {
                    if !entries.is_empty() {
                        let first_idx = self.playlist.len();
                        for (src, title) in entries {
                            self.playlist.push_with_title(src, title);
                        }
                        if autoplay_if_idle
                            && matches!(
                                self.snapshot.status,
                                PlaybackStatus::Idle
                                    | PlaybackStatus::Stopped
                                    | PlaybackStatus::Ended
                            )
                        {
                            if let Some(first) =
                                self.playlist.select(first_idx).map(|i| i.source.clone())
                            {
                                self.open_internal(&first)?;
                            }
                        }
                        return Ok(first_idx);
                    }
                }
            }
        }
        let idx = self.playlist.push(trimmed);
        if autoplay_if_idle
            && matches!(
                self.snapshot.status,
                PlaybackStatus::Idle | PlaybackStatus::Stopped | PlaybackStatus::Ended
            )
        {
            self.playlist.select(idx);
            self.open_internal(trimmed)?;
        }
        Ok(idx)
    }

    pub fn play_index(&mut self, index: usize) -> Result<()> {
        let src = self
            .playlist
            .select(index)
            .map(|item| item.source.clone())
            .ok_or_else(|| ViduError::InvalidState(format!("playlist index {index} out of range")))?;
        self.open_internal(&src)
    }

    pub fn next(&mut self) -> Result<bool> {
        let Some(src) = self.playlist.advance_next(false).map(|i| i.source.clone()) else {
            return Ok(false);
        };
        self.open_internal(&src)?;
        Ok(true)
    }

    pub fn prev(&mut self) -> Result<bool> {
        let Some(src) = self.playlist.advance_prev().map(|i| i.source.clone()) else {
            return Ok(false);
        };
        self.open_internal(&src)?;
        Ok(true)
    }

    pub fn remove_playlist_item(&mut self, index: usize) {
        self.playlist.remove(index);
    }

    pub fn clear_playlist(&mut self) {
        self.playlist.clear();
    }

    pub fn save_current_resume(&mut self) {
        if let Some(src) = self.snapshot.source.as_deref() {
            self.config.save_resume_position(
                src,
                self.snapshot.position_secs,
                self.snapshot.duration_secs,
            );
        }
    }

    pub fn resume_position_for(&self, source: &str) -> Option<f64> {
        self.config.get_resume_position(source)
    }

    pub fn save_state(&mut self) -> Result<()> {
        self.save_current_resume();
        self.config.save(None)
    }

    pub fn toggle_repeat(&mut self) -> RepeatMode {
        self.playlist.repeat = self.playlist.repeat.next();
        self.playlist.repeat
    }

    fn open_internal(&mut self, source: &str) -> Result<()> {
        self.save_current_resume();
        self.active_generation = self.active_generation.wrapping_add(1);
        self.snapshot.generation = self.active_generation;
        let kind = classify_source(source);
        self.snapshot.source = Some(source.to_string());
        self.snapshot.title = display_title(source);
        self.snapshot.kind = kind;
        self.snapshot.position_secs = 0.0;
        self.snapshot.buffered_secs = 0.0;
        self.snapshot.active_subtitle = None;
        self.snapshot.last_error = None;
        self.config.push_recent(source);

        // Automatically disengage video output for pure audio files to save RAM.
        let effective_audio_only = self.config.audio_only_mode || kind.is_audio_only();
        let _ = self
            .backend
            .apply_profile(self.snapshot.profile, effective_audio_only);

        let res = self.backend.load(source);
        match res {
            Ok(()) => {
                if kind == MediaKind::Video {
                    let path = Path::new(source);
                    if path.is_file() {
                        for sub in discover_sibling_subtitles(path).into_iter().take(4) {
                            let _ = self.backend.add_subtitle_file(&sub.to_string_lossy());
                        }
                        for aud in discover_sibling_audio(path).into_iter().take(2) {
                            let _ = self.backend.add_audio_file(&aud.to_string_lossy());
                        }
                    }
                }
                Ok(())
            }
            Err(err) => {
                self.snapshot.status = PlaybackStatus::Error;
                self.snapshot.last_error = Some(err.to_string());
                Err(err)
            }
        }
    }

    pub fn play(&mut self) -> Result<()> {
        self.backend.set_paused(false)?;
        if self.snapshot.source.is_some() && self.snapshot.status != PlaybackStatus::Error {
            self.snapshot.status = PlaybackStatus::Playing;
        }
        Ok(())
    }

    pub fn pause(&mut self) -> Result<()> {
        self.backend.set_paused(true)?;
        if self.snapshot.source.is_some() && self.snapshot.status != PlaybackStatus::Error {
            self.snapshot.status = PlaybackStatus::Paused;
        }
        Ok(())
    }

    pub fn toggle_pause(&mut self) -> Result<()> {
        match self.snapshot.status {
            PlaybackStatus::Playing => self.pause(),
            PlaybackStatus::Paused => self.play(),
            PlaybackStatus::Ended => {
                self.seek_absolute(0.0)?;
                self.play()
            }
            PlaybackStatus::Error => {
                Err(ViduError::InvalidState(
                    self.snapshot
                        .last_error
                        .clone()
                        .unwrap_or_else(|| "playback engine in error state".into()),
                ))
            }
            _ => {
                if let Some(src) = self.playlist.current_item().map(|i| i.source.clone()) {
                    self.open_internal(&src)
                } else {
                    Ok(())
                }
            }
        }
    }

    pub fn stop(&mut self) -> Result<()> {
        self.save_current_resume();
        self.active_generation = self.active_generation.wrapping_add(1);
        self.snapshot.generation = self.active_generation;
        self.backend.stop()?;
        self.snapshot.status = PlaybackStatus::Stopped;
        self.snapshot.position_secs = 0.0;
        self.snapshot.active_subtitle = None;
        Ok(())
    }

    pub fn seek_absolute(&mut self, seconds: f64) -> Result<()> {
        let clamped = if self.snapshot.duration_secs > 0.0 {
            seconds.clamp(0.0, self.snapshot.duration_secs)
        } else {
            seconds.max(0.0)
        };
        self.backend.seek_absolute(clamped)?;
        self.snapshot.position_secs = clamped;
        Ok(())
    }

    pub fn seek_exact(&mut self, seconds: f64) -> Result<()> {
        let clamped = if self.snapshot.duration_secs > 0.0 {
            seconds.clamp(0.0, self.snapshot.duration_secs)
        } else {
            seconds.max(0.0)
        };
        self.backend.seek_exact(clamped)?;
        self.snapshot.position_secs = clamped;
        Ok(())
    }

    pub fn seek_relative(&mut self, delta_seconds: f64) -> Result<()> {
        let target = self.snapshot.position_secs + delta_seconds;
        let clamped = if self.snapshot.duration_secs > 0.0 {
            target.clamp(0.0, self.snapshot.duration_secs)
        } else {
            target.max(0.0)
        };
        self.backend.seek_absolute(clamped)?;
        self.snapshot.position_secs = clamped;
        Ok(())
    }

    pub fn resize_video_viewport(&mut self, width: u32, height: u32) {
        self.backend.resize_video_viewport(width, height);
    }

    pub fn set_volume(&mut self, volume: f64) -> Result<()> {
        let clamped = volume.clamp(0.0, 150.0);
        self.backend.set_volume(clamped)?;
        self.snapshot.volume = clamped;
        self.config.default_volume = clamped;
        Ok(())
    }

    pub fn toggle_mute(&mut self) -> Result<()> {
        let muted = !self.snapshot.muted;
        self.backend.set_muted(muted)?;
        self.snapshot.muted = muted;
        Ok(())
    }

    pub fn set_speed(&mut self, speed: f64) -> Result<()> {
        let clamped = speed.clamp(0.25, 4.0);
        self.backend.set_speed(clamped)?;
        self.snapshot.speed = clamped;
        self.config.default_speed = clamped;
        Ok(())
    }

    pub fn cycle_speed(&mut self) -> Result<f64> {
        const STEPS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
        let next = STEPS
            .iter()
            .copied()
            .find(|&s| s > self.snapshot.speed + 0.01)
            .unwrap_or(STEPS[0]);
        self.set_speed(next)?;
        Ok(next)
    }

    pub fn set_profile(&mut self, profile: MemoryProfile) -> Result<()> {
        let audio_only = self.snapshot.audio_only || self.snapshot.kind.is_audio_only();
        self.backend.apply_profile(profile, audio_only)?;
        self.snapshot.profile = profile;
        self.config.profile = profile;
        Ok(())
    }

    pub fn cycle_profile(&mut self) -> Result<MemoryProfile> {
        let next = self.snapshot.profile.next();
        self.set_profile(next)?;
        Ok(next)
    }

    pub fn set_audio_only(&mut self, audio_only: bool) -> Result<()> {
        self.backend.apply_profile(self.snapshot.profile, audio_only)?;
        self.snapshot.audio_only = audio_only;
        self.config.audio_only_mode = audio_only;
        Ok(())
    }

    pub fn select_audio_track(&mut self, id: Option<i64>) -> Result<()> {
        self.backend.select_audio_track(id)?;
        self.snapshot.selected_audio_track = id;
        Ok(())
    }

    pub fn select_subtitle_track(&mut self, id: Option<i64>) -> Result<()> {
        self.backend.select_subtitle_track(id)?;
        self.snapshot.selected_sub_track = id;
        Ok(())
    }

    pub fn cycle_audio_track(&mut self) -> Result<Option<i64>> {
        let ids: Vec<i64> = self
            .snapshot
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Audio)
            .map(|t| t.id)
            .collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let next = match self.snapshot.selected_audio_track {
            Some(cur) => ids
                .iter()
                .position(|&id| id == cur)
                .map(|i| ids[(i + 1) % ids.len()])
                .or_else(|| ids.first().copied()),
            None => ids.first().copied(),
        };
        self.select_audio_track(next)?;
        Ok(next)
    }

    pub fn cycle_subtitle_track(&mut self) -> Result<Option<i64>> {
        let ids: Vec<i64> = self
            .snapshot
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Subtitle)
            .map(|t| t.id)
            .collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let next = match self.snapshot.selected_sub_track {
            None => ids.first().copied(),
            Some(cur) => match ids.iter().position(|&id| id == cur) {
                Some(i) if i + 1 < ids.len() => Some(ids[i + 1]),
                _ => None,
            },
        };
        self.select_subtitle_track(next)?;
        Ok(next)
    }

    pub fn add_subtitle(&mut self, path: &str) -> Result<()> {
        self.backend.add_subtitle_file(path)
    }

    pub fn set_video_window(&mut self, handle: usize) -> Result<()> {
        self.backend.set_video_window(handle)
    }

    pub fn set_aspect_ratio(&mut self, ratio: AspectRatio) -> Result<()> {
        self.backend.set_aspect_ratio(ratio)?;
        self.snapshot.aspect_ratio = ratio;
        Ok(())
    }

    pub fn cycle_aspect_ratio(&mut self) -> Result<AspectRatio> {
        let next = self.snapshot.aspect_ratio.next();
        self.set_aspect_ratio(next)?;
        Ok(next)
    }

    pub fn set_hwdec_mode(&mut self, mode: HwdecMode) -> Result<()> {
        self.backend.set_hwdec_mode(mode)?;
        self.snapshot.hwdec_mode = mode;
        self.config.hwdec_enabled = mode != HwdecMode::Software;
        Ok(())
    }

    pub fn cycle_hwdec_mode(&mut self) -> Result<HwdecMode> {
        let next = self.snapshot.hwdec_mode.next();
        self.set_hwdec_mode(next)?;
        Ok(next)
    }

    pub fn set_audio_eq(&mut self, preset: AudioEqPreset) -> Result<()> {
        self.backend.set_audio_eq(&preset)?;
        self.snapshot.audio_eq = preset;
        Ok(())
    }

    pub fn cycle_audio_eq(&mut self) -> Result<AudioEqPreset> {
        let next = self.snapshot.audio_eq.next();
        self.set_audio_eq(next.clone())?;
        Ok(next)
    }

    pub fn set_audio_delay(&mut self, secs: f64) -> Result<()> {
        let clamped = secs.clamp(-30.0, 30.0);
        self.backend.set_audio_delay(clamped)?;
        self.snapshot.audio_delay_secs = clamped;
        Ok(())
    }

    pub fn adjust_sub_scale(&mut self, delta: f64) -> Result<f64> {
        self.snapshot.sub_style.scale = (self.snapshot.sub_style.scale + delta).clamp(0.4, 3.0);
        self.backend.set_subtitle_style(&self.snapshot.sub_style)?;
        Ok(self.snapshot.sub_style.scale)
    }

    pub fn adjust_sub_delay(&mut self, delta_secs: f64) -> Result<f64> {
        self.snapshot.sub_style.delay_secs =
            (self.snapshot.sub_style.delay_secs + delta_secs).clamp(-30.0, 30.0);
        self.backend.set_subtitle_style(&self.snapshot.sub_style)?;
        Ok(self.snapshot.sub_style.delay_secs)
    }

    pub fn set_subtitle_font(&mut self, font: Option<String>) -> Result<()> {
        self.snapshot.sub_style.font = font;
        self.backend.set_subtitle_style(&self.snapshot.sub_style)
    }

    pub fn set_video_color(&mut self, color: VideoColor) -> Result<()> {
        self.backend.set_video_color(color)?;
        self.snapshot.video_color = color;
        Ok(())
    }

    pub fn adjust_brightness(&mut self, delta: i32) -> Result<i32> {
        let mut c = self.snapshot.video_color;
        c.brightness = (c.brightness + delta).clamp(-100, 100);
        self.set_video_color(c)?;
        Ok(c.brightness)
    }

    pub fn adjust_contrast(&mut self, delta: i32) -> Result<i32> {
        let mut c = self.snapshot.video_color;
        c.contrast = (c.contrast + delta).clamp(-100, 100);
        self.set_video_color(c)?;
        Ok(c.contrast)
    }

    pub fn adjust_saturation(&mut self, delta: i32) -> Result<i32> {
        let mut c = self.snapshot.video_color;
        c.saturation = (c.saturation + delta).clamp(-100, 100);
        self.set_video_color(c)?;
        Ok(c.saturation)
    }

    pub fn reset_video_color(&mut self) -> Result<()> {
        self.set_video_color(VideoColor::default())
    }

    pub fn adjust_video_zoom(&mut self, delta: f64) -> Result<f64> {
        let next = (self.snapshot.video_zoom + delta).clamp(-1.0, 3.0);
        self.backend.set_video_zoom(next)?;
        self.snapshot.video_zoom = next;
        Ok(next)
    }

    pub fn cycle_video_rotate(&mut self) -> Result<i32> {
        let next = (self.snapshot.video_rotate + 90).rem_euclid(360);
        self.backend.set_video_rotate(next)?;
        self.snapshot.video_rotate = next;
        Ok(next)
    }

    pub fn toggle_deinterlace(&mut self) -> Result<bool> {
        let next = !self.snapshot.deinterlace;
        self.backend.set_deinterlace(next)?;
        self.snapshot.deinterlace = next;
        Ok(next)
    }

    pub fn toggle_deband(&mut self) -> Result<bool> {
        let next = !self.snapshot.deband;
        self.backend.set_deband(next)?;
        self.snapshot.deband = next;
        Ok(next)
    }

    pub fn cycle_tone_mapping(&mut self) -> Result<ToneMapping> {
        let next = self.snapshot.tone_mapping.next();
        self.backend.set_tone_mapping(next)?;
        self.snapshot.tone_mapping = next;
        Ok(next)
    }

    pub fn toggle_hflip(&mut self) -> Result<bool> {
        let next = !self.snapshot.video_hflip;
        self.backend.set_video_flip(next, self.snapshot.video_vflip)?;
        self.snapshot.video_hflip = next;
        Ok(next)
    }

    pub fn toggle_vflip(&mut self) -> Result<bool> {
        let next = !self.snapshot.video_vflip;
        self.backend.set_video_flip(self.snapshot.video_hflip, next)?;
        self.snapshot.video_vflip = next;
        Ok(next)
    }

    pub fn toggle_sub_visibility(&mut self) -> Result<bool> {
        self.snapshot.sub_style.visible = !self.snapshot.sub_style.visible;
        self.backend.set_subtitle_style(&self.snapshot.sub_style)?;
        Ok(self.snapshot.sub_style.visible)
    }

    pub fn cycle_audio_channels(&mut self) -> Result<AudioChannels> {
        let next = self.snapshot.audio_channels.next();
        self.backend.set_audio_channels(next)?;
        self.snapshot.audio_channels = next;
        Ok(next)
    }

    pub fn toggle_pitch_correction(&mut self) -> Result<bool> {
        let next = !self.snapshot.pitch_correction;
        self.backend.set_pitch_correction(next)?;
        self.snapshot.pitch_correction = next;
        Ok(next)
    }

    pub fn send_raw_command(&mut self, args: &[&str]) -> Result<()> {
        self.backend.send_raw_command(args)
    }

    pub fn toggle_ontop(&mut self) -> bool {
        self.snapshot.ontop = !self.snapshot.ontop;
        self.snapshot.ontop
    }

    pub fn toggle_shuffle(&mut self) -> bool {
        self.snapshot.shuffle = !self.snapshot.shuffle;
        self.snapshot.shuffle
    }

    pub fn cycle_ab_loop(&mut self) -> Result<&'static str> {
        let msg = self.snapshot.ab_loop.cycle(self.snapshot.position_secs);
        self.backend
            .set_ab_loop(self.snapshot.ab_loop.a, self.snapshot.ab_loop.b)?;
        Ok(msg)
    }

    pub fn clear_ab_loop(&mut self) -> Result<()> {
        self.snapshot.ab_loop.clear();
        self.backend.set_ab_loop(None, None)
    }

    pub fn set_sleep_timer_minutes(&mut self, minutes: u64) {
        self.sleep_timer.set_minutes(minutes);
        self.snapshot.sleep_remaining_secs = self.sleep_timer.remaining_secs();
    }

    pub fn cycle_sleep_timer(&mut self) -> u64 {
        let next = match self.snapshot.sleep_remaining_secs {
            None => 15,
            Some(s) if s > 50 * 60 => 0,
            Some(s) if s > 25 * 60 => 60,
            Some(_) => 30,
        };
        self.set_sleep_timer_minutes(next);
        next
    }

    pub fn frame_step(&mut self, forward: bool) -> Result<()> {
        self.backend.frame_step(forward)
    }

    pub fn take_screenshot(&mut self, mode: ScreenshotMode) -> Result<std::path::PathBuf> {
        let path = default_screenshot_path(&self.snapshot.title, self.snapshot.position_secs);
        self.backend.screenshot(&path.to_string_lossy(), mode)?;
        Ok(path)
    }

    pub fn next_chapter(&mut self) -> Result<Option<ChapterInfo>> {
        if self.snapshot.chapters.is_empty() {
            return Ok(None);
        }
        let target_idx = (self.snapshot.current_chapter + 1)
            .clamp(0, self.snapshot.chapters.len() as i64 - 1);
        let ch = self.snapshot.chapters[target_idx as usize].clone();
        self.backend.set_chapter(target_idx)?;
        let _ = self.seek_absolute(ch.time_secs);
        self.snapshot.current_chapter = target_idx;
        Ok(Some(ch))
    }

    pub fn prev_chapter(&mut self) -> Result<Option<ChapterInfo>> {
        if self.snapshot.chapters.is_empty() {
            return Ok(None);
        }
        let target_idx = (self.snapshot.current_chapter - 1)
            .clamp(0, self.snapshot.chapters.len() as i64 - 1);
        let ch = self.snapshot.chapters[target_idx as usize].clone();
        self.backend.set_chapter(target_idx)?;
        let _ = self.seek_absolute(ch.time_secs);
        self.snapshot.current_chapter = target_idx;
        Ok(Some(ch))
    }

    pub fn import_mpv_conf(&mut self, path: &Path) -> Result<usize> {
        let pairs = load_mpv_conf(path)?;
        let mut applied = 0usize;
        for (k, v) in pairs {
            if self.backend.set_raw_option(&k, &v).is_ok() {
                applied += 1;
            }
        }
        Ok(applied)
    }

    /// Drives simulated backends and drains events from the coalescing [`EventBus`].
    pub fn poll_events(&mut self) -> Vec<PlayerEvent> {
        self.backend.tick();
        let drained = self.bus.drain();
        let mut advance_eof = false;

        for ev in &drained {
            match ev {
                PlayerEvent::StateChanged(status) => self.snapshot.status = *status,
                PlayerEvent::MediaLoaded {
                    title,
                    kind,
                    duration_secs,
                } => {
                    self.snapshot.title = title.clone();
                    self.snapshot.kind = *kind;
                    if *duration_secs > 0.0 {
                        self.snapshot.duration_secs = *duration_secs;
                    }
                }
                PlayerEvent::PositionChanged {
                    position_secs,
                    duration_secs,
                } => {
                    self.snapshot.position_secs = *position_secs;
                    if *duration_secs >= 0.0 {
                        self.snapshot.duration_secs = *duration_secs;
                    }
                }
                PlayerEvent::BufferedChanged(secs) => self.snapshot.buffered_secs = *secs,
                PlayerEvent::VolumeChanged { volume, muted } => {
                    self.snapshot.volume = *volume;
                    self.snapshot.muted = *muted;
                }
                PlayerEvent::SpeedChanged(speed) => self.snapshot.speed = *speed,
                PlayerEvent::VideoDimensions { width, height } => {
                    self.snapshot.video_width = *width;
                    self.snapshot.video_height = *height;
                }
                PlayerEvent::HwdecChanged(hwdec) => self.snapshot.hwdec_active = hwdec.clone(),
                PlayerEvent::VideoCodecChanged(c) => self.snapshot.video_codec = c.clone(),
                PlayerEvent::AudioCodecChanged(c) => self.snapshot.audio_codec = c.clone(),
                PlayerEvent::FpsChanged(fps) => self.snapshot.fps = *fps,
                PlayerEvent::ChaptersUpdated(chs) => self.snapshot.chapters = chs.clone(),
                PlayerEvent::ChapterChanged(idx) => self.snapshot.current_chapter = *idx,
                PlayerEvent::TracksUpdated(tracks) => {
                    self.snapshot.selected_audio_track = tracks
                        .iter()
                        .find(|t| t.kind == TrackKind::Audio && t.selected)
                        .map(|t| t.id);
                    self.snapshot.selected_sub_track = tracks
                        .iter()
                        .find(|t| t.kind == TrackKind::Subtitle && t.selected)
                        .map(|t| t.id);
                    self.snapshot.tracks = tracks.clone();
                }
                PlayerEvent::SubtitleCueChanged(cue) => {
                    self.snapshot.active_subtitle = cue.clone();
                }
                PlayerEvent::Telemetry {
                    queued_packet_bytes,
                    live_video_frames,
                    presented_frames,
                    dropped_frames,
                    consumed_audio_samples,
                } => {
                    self.snapshot.queued_packet_bytes = *queued_packet_bytes;
                    self.snapshot.live_video_frames = *live_video_frames;
                    self.snapshot.presented_frames = *presented_frames;
                    self.snapshot.dropped_frames = *dropped_frames;
                    self.snapshot.consumed_audio_samples = *consumed_audio_samples;
                }
                PlayerEvent::EndOfFile {
                    generation: _,
                    reached_eof,
                    error,
                } => {
                    if let Some(err) = error {
                        self.snapshot.last_error = Some(err.clone());
                    } else if *reached_eof && self.snapshot.status != PlaybackStatus::Stopped {
                        advance_eof = true;
                    }
                }
                PlayerEvent::LogMessage { level, text } => {
                    if level == "error" || level == "fatal" {
                        self.snapshot.last_error = Some(text.clone());
                    }
                    append_log_line(text);
                }
            }
        }

        if advance_eof {
            if let Some(next_src) = self.playlist.advance_next(true).map(|i| i.source.clone()) {
                let _ = self.open_internal(&next_src);
            }
        }

        self.snapshot.sleep_remaining_secs = self.sleep_timer.remaining_secs();
        if self.sleep_timer.check_expired() {
            let _ = self.pause();
            self.snapshot.sleep_remaining_secs = None;
        }
        if let (Some(a), Some(b)) = (self.snapshot.ab_loop.a, self.snapshot.ab_loop.b) {
            if b > a
                && self.snapshot.position_secs >= b
                && self.snapshot.status == PlaybackStatus::Playing
            {
                let _ = self.seek_absolute(a);
            }
        }

        drained
    }
}

fn create_backend_strict(
    bus: EventBus,
    config: &ViduConfig,
    kind: EngineKind,
    initial_wid: Option<usize>,
) -> Result<(Box<dyn PlaybackBackend>, String)> {
    let resolved = match kind {
        EngineKind::Default => {
            if cfg!(feature = "native") && !cfg!(feature = "mpv") {
                EngineKind::Native
            } else if cfg!(feature = "mpv") {
                EngineKind::Mpv
            } else if cfg!(feature = "native") {
                EngineKind::Native
            } else {
                return Err(ViduError::EngineUnavailable {
                    engine: "none",
                    reason: "compiled without 'native' or 'mpv' feature".into(),
                });
            }
        }
        other => other,
    };

    match resolved {
        EngineKind::Mock => Ok((
            Box::new(MockBackend::new(bus, config.profile, config.audio_only_mode)),
            "حالت پیش‌نمایش صریح (mock)".into(),
        )),
        EngineKind::Native => {
            #[cfg(feature = "native")]
            {
                let native = native::NativeBackend::try_new(
                    bus,
                    config.profile,
                    config.audio_only_mode,
                    config.ffmpeg_library_dir.as_deref(),
                    initial_wid,
                )?;
                let msg = format!(
                    "موتور بومی Rust فعال (FFmpeg از {})",
                    native.loaded_dir().display()
                );
                Ok((Box::new(native), msg))
            }
            #[cfg(not(feature = "native"))]
            {
                let _ = (bus, initial_wid);
                Err(ViduError::EngineUnavailable {
                    engine: "native",
                    reason: "feature 'native' is not enabled in this build".into(),
                })
            }
        }
        EngineKind::Mpv => {
            #[cfg(feature = "mpv")]
            {
                let mpv = mpv_backend::MpvBackend::try_new(
                    bus,
                    config.profile,
                    config.audio_only_mode,
                    config.mpv_library_path.as_deref(),
                    initial_wid,
                )?;
                let msg = format!(
                    "libmpv فعال ({}, API v{}.{})",
                    mpv.loaded_library_path().display(),
                    mpv.api_version() >> 16,
                    mpv.api_version() & 0xffff
                );
                Ok((Box::new(mpv), msg))
            }
            #[cfg(not(feature = "mpv"))]
            {
                let _ = (bus, initial_wid);
                Err(ViduError::EngineUnavailable {
                    engine: "mpv",
                    reason: "feature 'mpv' is not enabled in this build".into(),
                })
            }
        }
        EngineKind::Default => unreachable!(),
    }
}

fn append_log_line(line: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("vidu-native.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 256 * 1024 {
            let _ = std::fs::write(&path, b"");
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_init_failure_never_falls_back_to_mock_or_playing() {
        let bus = EventBus::new();
        let cfg = ViduConfig::default();
        let mut p = ViduPlayer::from_parts(
            Box::new(FailedBackend::new("native-rust", "injected missing DLL")),
            bus,
            cfg,
            "failed".into(),
        );
        p.snapshot.status = PlaybackStatus::Error;
        assert!(!p.is_real_engine());
        assert!(p.open("movie.mkv").is_err());
        assert_eq!(p.snapshot.status, PlaybackStatus::Error);
        assert_ne!(p.snapshot.status, PlaybackStatus::Playing);
        assert!(p.toggle_pause().is_err());
    }

    #[test]
    fn event_bus_preserves_eof_under_position_flood() {
        let bus = EventBus::new();
        for i in 0..5_000 {
            bus.push(PlayerEvent::PositionChanged {
                position_secs: i as f64 * 0.01,
                duration_secs: 60.0,
            });
        }
        bus.push(PlayerEvent::StateChanged(PlaybackStatus::Ended));
        bus.push(PlayerEvent::EndOfFile {
            generation: 7,
            reached_eof: true,
            error: None,
        });

        let drained = bus.drain();
        assert!(drained.iter().any(|e| matches!(
            e,
            PlayerEvent::EndOfFile {
                generation: 7,
                reached_eof: true,
                error: None
            }
        )));
        let pos = drained.iter().find_map(|e| match e {
            PlayerEvent::PositionChanged { position_secs, .. } => Some(*position_secs),
            _ => None,
        });
        assert!((pos.unwrap() - 49.99).abs() < 0.001);
        // High-frequency position events were coalesced to a single event!
        assert_eq!(
            drained
                .iter()
                .filter(|e| matches!(e, PlayerEvent::PositionChanged { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn classifies_universal_formats() {
        assert_eq!(classify_source("movie.MKV"), MediaKind::Video);
        assert_eq!(classify_source("clip.av1"), MediaKind::Video);
        assert_eq!(classify_source("show.m2ts"), MediaKind::Video);
        assert_eq!(classify_source("track.flac"), MediaKind::Audio);
        assert_eq!(classify_source("voice.opus"), MediaKind::Audio);
        assert_eq!(classify_source("sound.eac3"), MediaKind::Audio);
        assert_eq!(classify_source("fa.ass"), MediaKind::Subtitle);
        assert_eq!(classify_source("en.srt"), MediaKind::Subtitle);
        assert_eq!(classify_source("list.m3u8"), MediaKind::Playlist);
        assert_eq!(
            classify_source("https://example.com/live/stream.m3u8?token=abc"),
            MediaKind::NetworkStream
        );
        assert_eq!(
            classify_source("https://cdn.example.com/audio.opus"),
            MediaKind::Audio
        );
        assert_eq!(
            classify_source("rtsp://camera.local/h265"),
            MediaKind::NetworkStream
        );
    }

    #[test]
    fn memory_profiles_disable_buffer_donation_and_video_for_audio() {
        let low = MemoryProfile::LowRam.mpv_options(false);
        assert!(low.contains(&("demuxer-donate-buffer", "no")));
        assert!(low.contains(&("demuxer-max-bytes", "16MiB")));
        assert!(low.contains(&("cache", "no")));

        let audio = MemoryProfile::Balanced.mpv_options(true);
        assert!(audio.contains(&("vid", "no")));
        assert!(audio.contains(&("vo", "null")));
    }

    #[test]
    fn playlist_navigation_and_repeat_modes() {
        let mut pl = Playlist::with_max_items(3);
        pl.push("a.mkv");
        pl.push("b.mp4");
        pl.push("c.flac");
        assert_eq!(pl.len(), 3);
        assert_eq!(pl.current_item().unwrap().source, "a.mkv");
        assert_eq!(pl.advance_next(true).unwrap().source, "b.mp4");
        assert_eq!(pl.advance_next(true).unwrap().source, "c.flac");
        assert!(pl.advance_next(true).is_none());
        pl.repeat = RepeatMode::One;
        assert_eq!(pl.advance_next(true).unwrap().source, "c.flac");
        assert_eq!(pl.advance_next(false).unwrap().source, "a.mkv");
        pl.repeat = RepeatMode::All;
        assert_eq!(pl.advance_prev().unwrap().source, "c.flac");
        pl.push("d.opus");
        assert_eq!(pl.len(), 3);
        assert_eq!(pl.items()[0].source, "b.mp4");
    }

    #[test]
    fn format_timestamp_handles_hours_and_edge_cases() {
        assert_eq!(format_timestamp(-5.0), "00:00");
        assert_eq!(format_timestamp(f64::NAN), "00:00");
        assert_eq!(format_timestamp(65.9), "01:05");
        assert_eq!(format_timestamp(3661.0), "01:01:01");
    }

    #[test]
    fn player_lifecycle_with_mock_backend() {
        let cfg = ViduConfig::default();
        let mut player = ViduPlayer::new(cfg, true);
        assert!(!player.is_real_engine());
        player.open("D:/Videos/film.mkv").unwrap();
        let _ = player.poll_events();
        assert_eq!(player.snapshot.status, PlaybackStatus::Playing);
        assert_eq!(player.snapshot.kind, MediaKind::Video);
        assert!(!player.snapshot.tracks.is_empty());
        player.seek_absolute(42.0).unwrap();
        let _ = player.poll_events();
        assert!((player.snapshot.position_secs - 42.0).abs() < 0.5);
        player.pause().unwrap();
        let _ = player.poll_events();
        assert_eq!(player.snapshot.status, PlaybackStatus::Paused);
        let next_profile = player.cycle_profile().unwrap();
        assert_eq!(next_profile, MemoryProfile::HighQuality);
        let sub1 = player.cycle_subtitle_track().unwrap();
        assert_eq!(sub1, Some(2));
        let sub2 = player.cycle_subtitle_track().unwrap();
        assert_eq!(sub2, None);
        player.add_subtitle("D:/Videos/persian.ass").unwrap();
        let _ = player.poll_events();
        assert_eq!(player.snapshot.selected_sub_track, Some(3));
    }

    #[test]
    fn parses_m3u_playlist_with_titles_and_relative_paths() {
        let m3u = "\u{feff}#EXTM3U\n#EXTINF:125,اپیزود اول\nep1.mkv\n#EXTINF:-1,Live Stream\nhttps://example.com/live.m3u8\n";
        let base = Path::new("/media/series");
        let parsed = parse_m3u_content(m3u, Some(base));
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].0.ends_with("ep1.mkv"));
        assert_eq!(parsed[0].1.as_deref(), Some("اپیزود اول"));
        assert_eq!(parsed[1].0, "https://example.com/live.m3u8");
    }

    #[test]
    fn discovers_sibling_subtitles_prioritizing_persian() {
        let tmp = std::env::temp_dir().join(format!("vidu_sub_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let video = tmp.join("movie.mkv");
        std::fs::write(&video, b"").unwrap();
        std::fs::write(tmp.join("movie.en.srt"), b"").unwrap();
        std::fs::write(tmp.join("movie.srt"), b"").unwrap();
        std::fs::write(tmp.join("movie.fa.ass"), b"").unwrap();
        std::fs::write(tmp.join("other.srt"), b"").unwrap();
        let found = discover_sibling_subtitles(&video);
        let names: Vec<String> = found
            .iter()
            .filter_map(|p| p.file_name()?.to_str().map(str::to_string))
            .collect();
        assert_eq!(names, vec!["movie.fa.ass", "movie.srt", "movie.en.srt"]);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resume_positions_respect_thresholds_and_bounds() {
        let mut cfg = ViduConfig::default();
        cfg.max_recent_items = 2;
        cfg.save_resume_position("too-early.mkv", 2.0, 120.0);
        assert_eq!(cfg.get_resume_position("too-early.mkv"), None);
        cfg.save_resume_position("near-end.mkv", 115.0, 120.0);
        assert_eq!(cfg.get_resume_position("near-end.mkv"), None);
        cfg.save_resume_position("a.mkv", 45.0, 120.0);
        cfg.save_resume_position("b.mkv", 60.0, 120.0);
        cfg.save_resume_position("c.mkv", 75.0, 120.0);
        assert_eq!(cfg.get_resume_position("a.mkv"), None);
        assert_eq!(cfg.get_resume_position("c.mkv"), Some(75.0));
    }

    #[test]
    fn audio_eq_presets_and_mpv_conf_parser() {
        assert_eq!(AudioEqPreset::Off.mpv_af_string(), "");
        assert!(AudioEqPreset::BassBoost.mpv_af_string().contains("equalizer=f=31"));
        assert!(AudioEqPreset::NightMode.mpv_af_string().contains("dynaudnorm"));
        let conf = "# comment\n--hwdec=auto-safe\nvo=gpu-next\nkeep-open\n[profile]\n";
        let pairs = parse_mpv_conf(conf);
        assert_eq!(pairs.len(), 3);
    }

    #[test]
    fn ab_loop_aspect_chapters_and_sleep_timer() {
        let mut ab = AbLoop::default();
        assert!(!ab.is_active());
        ab.cycle(10.0);
        ab.cycle(25.0);
        assert!(ab.is_active());
        ab.cycle(30.0);
        assert!(!ab.is_active());
        let mut p = ViduPlayer::new(ViduConfig::default(), true);
        p.open("movie.mkv").unwrap();
        let _ = p.poll_events();
        assert_eq!(p.cycle_aspect_ratio().unwrap(), AspectRatio::Ratio16x9);
        assert_eq!(p.cycle_video_rotate().unwrap(), 90);
        assert_eq!(p.adjust_brightness(10).unwrap(), 10);
        p.reset_video_color().unwrap();
        assert!(p.snapshot.video_color.is_neutral());
        assert_eq!(p.snapshot.chapters.len(), 3);
        let ch = p.next_chapter().unwrap().unwrap();
        assert_eq!(ch.index, 1);
        assert_eq!(p.cycle_sleep_timer(), 15);
    }

    #[test]
    fn parses_input_conf_and_new_mpv_toggles() {
        let bindings = parse_input_conf("# ignore\nSPACE cycle pause\nCTRL+s screenshot\n");
        assert_eq!(bindings.len(), 2);
        let mut p = ViduPlayer::new(ViduConfig::default(), true);
        assert!(p.toggle_deband().unwrap());
        assert!(p.toggle_hflip().unwrap());
        assert_eq!(p.cycle_tone_mapping().unwrap(), ToneMapping::Bt2446a);
        assert_eq!(p.cycle_audio_channels().unwrap(), AudioChannels::Stereo);
        assert!(!p.toggle_sub_visibility().unwrap());
        assert!(!p.toggle_pitch_correction().unwrap());
    }

    #[cfg(feature = "mpv")]
    #[test]
    fn parses_mpv_track_and_chapter_json() {
        let raw = r#"[{"id":1,"type":"video","codec":"hevc","selected":true}]"#;
        assert_eq!(mpv_backend::parse_track_list_json(raw).len(), 1);
        let chs = mpv_backend::parse_chapter_list_json(r#"[{"title":"Act 1","time":95.5}]"#);
        assert_eq!(chs.len(), 1);
    }
}
