pub mod backend;
pub mod config;
pub mod error;
pub mod media;
pub mod playlist;
pub mod profile;
pub mod state;

#[cfg(feature = "mpv")]
pub mod mpv_backend;

pub use backend::{MockBackend, PlaybackBackend};
pub use config::{UiLanguage, ViduConfig};
pub use error::{Result, ViduError};
pub use media::{
    all_media_extensions, classify_source, discover_sibling_subtitles, display_title, MediaKind,
    TrackInfo, TrackKind, AUDIO_EXTENSIONS, PLAYLIST_EXTENSIONS, SUBTITLE_EXTENSIONS,
    VIDEO_EXTENSIONS,
};
pub use playlist::{load_m3u_file, parse_m3u_content, Playlist, PlaylistItem, RepeatMode};
pub use profile::{MemoryProfile, ProfileTuning};
pub use state::{format_timestamp, PlaybackStatus, PlayerEvent, PlayerSnapshot};

use crossbeam_channel::{bounded, Receiver, Sender};
use std::path::Path;

/// Bounded event channel capacity so slow UI consumers never cause unbounded RAM growth.
pub const EVENT_CHANNEL_CAPACITY: usize = 128;

/// Main cross-platform controller wrapping a playback backend, playlist, and state snapshot.
pub struct ViduPlayer {
    backend: Box<dyn PlaybackBackend>,
    rx: Receiver<PlayerEvent>,
    pub snapshot: PlayerSnapshot,
    pub playlist: Playlist,
    pub config: ViduConfig,
    diagnostic: String,
}

impl ViduPlayer {
    /// Creates a player using `libmpv` when available at runtime, otherwise falling back
    /// cleanly to [`MockBackend`] so UI/CLI/tests stay functional.
    pub fn new(config: ViduConfig, force_mock: bool) -> Self {
        let (tx, rx) = bounded(EVENT_CHANNEL_CAPACITY);
        let (backend, diagnostic) =
            create_backend(tx, &config, force_mock, config.mpv_library_path.as_deref());
        Self::from_parts(backend, rx, config, diagnostic)
    }

    pub fn from_parts(
        mut backend: Box<dyn PlaybackBackend>,
        rx: Receiver<PlayerEvent>,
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
            rx,
            snapshot,
            playlist: Playlist::new(),
            config,
            diagnostic,
        }
    }

    pub fn diagnostic(&self) -> &str {
        &self.diagnostic
    }

    pub fn is_real_engine(&self) -> bool {
        self.backend.is_real_engine()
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
        let kind = classify_source(source);
        self.snapshot.source = Some(source.to_string());
        self.snapshot.title = display_title(source);
        self.snapshot.kind = kind;
        self.snapshot.position_secs = 0.0;
        self.snapshot.buffered_secs = 0.0;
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
                // Auto-load matching local subtitle files (Persian `.fa.*` prioritized first).
                if kind == MediaKind::Video {
                    let path = Path::new(source);
                    if path.is_file() {
                        for sub in discover_sibling_subtitles(path).into_iter().take(4) {
                            let _ = self.backend.add_subtitle_file(&sub.to_string_lossy());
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
        if self.snapshot.source.is_some() {
            self.snapshot.status = PlaybackStatus::Playing;
        }
        Ok(())
    }

    pub fn pause(&mut self) -> Result<()> {
        self.backend.set_paused(true)?;
        if self.snapshot.source.is_some() {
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
        self.backend.stop()?;
        self.snapshot.status = PlaybackStatus::Stopped;
        self.snapshot.position_secs = 0.0;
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

    pub fn seek_relative(&mut self, delta_seconds: f64) -> Result<()> {
        self.backend.seek_relative(delta_seconds)?;
        let target = self.snapshot.position_secs + delta_seconds;
        self.snapshot.position_secs = if self.snapshot.duration_secs > 0.0 {
            target.clamp(0.0, self.snapshot.duration_secs)
        } else {
            target.max(0.0)
        };
        Ok(())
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
        // Cycle: each subtitle track -> None (off) -> first track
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

    /// Drives simulated backends and drains pending events into [`PlayerSnapshot`].
    /// Returns the drained events (capped per poll to keep frame times predictable).
    pub fn poll_events(&mut self) -> Vec<PlayerEvent> {
        self.backend.tick();
        let mut drained = Vec::new();
        let mut advance_eof = false;

        for _ in 0..EVENT_CHANNEL_CAPACITY {
            let Ok(ev) = self.rx.try_recv() else {
                break;
            };
            match &ev {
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
                PlayerEvent::EndOfFile { reached_eof, error } => {
                    if let Some(err) = error {
                        self.snapshot.last_error = Some(err.clone());
                    } else if *reached_eof {
                        advance_eof = true;
                    }
                }
                PlayerEvent::LogMessage { .. } => {}
            }
            drained.push(ev);
        }

        if advance_eof {
            if let Some(next_src) = self.playlist.advance_next(true).map(|i| i.source.clone()) {
                let _ = self.open_internal(&next_src);
            }
        }

        drained
    }
}

fn create_backend(
    tx: Sender<PlayerEvent>,
    config: &ViduConfig,
    force_mock: bool,
    custom_mpv_path: Option<&Path>,
) -> (Box<dyn PlaybackBackend>, String) {
    if force_mock {
        return (
            Box::new(MockBackend::new(tx, config.profile, config.audio_only_mode)),
            "حالت پیش‌نمایش (mock)".into(),
        );
    }

    #[cfg(feature = "mpv")]
    {
        match mpv_backend::MpvBackend::try_new(
            tx.clone(),
            config.profile,
            config.audio_only_mode,
            custom_mpv_path,
        ) {
            Ok(mpv) => {
                let msg = format!(
                    "libmpv فعال ({}, API v{}.{})",
                    mpv.loaded_library_path().display(),
                    mpv.api_version() >> 16,
                    mpv.api_version() & 0xffff
                );
                return (Box::new(mpv), msg);
            }
            Err(err) => {
                let msg = format!("حالت پیش‌نمایش — libmpv یافت نشد ({err})");
                return (
                    Box::new(MockBackend::new(tx, config.profile, config.audio_only_mode)),
                    msg,
                );
            }
        }
    }

    #[cfg(not(feature = "mpv"))]
    {
        let _ = custom_mpv_path;
        (
            Box::new(MockBackend::new(tx, config.profile, config.audio_only_mode)),
            "بدون feature libmpv — حالت پیش‌نمایش".into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

        assert!(
            MemoryProfile::LowRam.cache_budget_mib()
                < MemoryProfile::Balanced.cache_budget_mib()
        );
        assert!(
            MemoryProfile::Balanced.cache_budget_mib()
                < MemoryProfile::HighQuality.cache_budget_mib()
        );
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

        // Bound enforced cleanly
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

        // Subtitle track cycles cleanly including off (None)
        let sub1 = player.cycle_subtitle_track().unwrap();
        assert_eq!(sub1, Some(2));
        let sub2 = player.cycle_subtitle_track().unwrap();
        assert_eq!(sub2, None);

        player.add_subtitle("D:/Videos/persian.ass").unwrap();
        let _ = player.poll_events();
        assert_eq!(player.snapshot.selected_sub_track, Some(3));
    }

    #[cfg(feature = "mpv")]
    #[test]
    fn parses_mpv_track_list_json() {
        let raw = r#"[
            {"id":1,"type":"video","codec":"hevc","selected":true},
            {"id":2,"type":"audio","title":"Persian","lang":"fa","codec":"opus","selected":true},
            {"id":3,"type":"sub","title":"fa.ass","lang":"fa","codec":"ass","selected":false,"external":true}
        ]"#;
        let tracks = mpv_backend::parse_track_list_json(raw);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].kind, TrackKind::Video);
        assert_eq!(tracks[1].lang.as_deref(), Some("fa"));
        assert!(tracks[2].external);
    }

    #[test]
    fn parses_m3u_playlist_with_titles_and_relative_paths() {
        let m3u = "\u{feff}#EXTM3U\n\
                   #EXTINF:125,اپیزود اول\n\
                   ep1.mkv\n\
                   #EXTINF:-1,Live Stream\n\
                   https://example.com/live.m3u8\n";
        let base = Path::new("/media/series");
        let parsed = parse_m3u_content(m3u, Some(base));
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].0.ends_with("ep1.mkv"));
        assert_eq!(parsed[0].1.as_deref(), Some("اپیزود اول"));
        assert_eq!(parsed[1].0, "https://example.com/live.m3u8");
        assert_eq!(parsed[1].1.as_deref(), Some("Live Stream"));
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
}
