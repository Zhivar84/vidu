use crate::controls::{
    AspectRatio, AudioChannels, AudioEqPreset, ChapterInfo, HwdecMode, ScreenshotMode,
    SubtitleStyle, ToneMapping, VideoColor,
};
use crate::error::{Result, ViduError};
use crate::media::{classify_source, display_title, MediaKind, TrackInfo, TrackKind};
use crate::profile::MemoryProfile;
use crate::state::{EventBus, PlaybackStatus, PlayerEvent};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Platform-agnostic backend contract.
///
/// Unimplemented optional controls return [`ViduError::Unsupported`] rather than
/// silently succeeding.
pub trait PlaybackBackend: Send {
    fn name(&self) -> &'static str;
    fn is_real_engine(&self) -> bool;
    fn load(&mut self, source: &str) -> Result<()>;
    fn set_paused(&mut self, paused: bool) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
    fn seek_absolute(&mut self, seconds: f64) -> Result<()>;
    fn seek_relative(&mut self, delta_seconds: f64) -> Result<()>;
    fn seek_exact(&mut self, seconds: f64) -> Result<()> {
        self.seek_absolute(seconds)
    }
    fn set_volume(&mut self, volume: f64) -> Result<()>;
    fn set_muted(&mut self, muted: bool) -> Result<()>;
    fn set_speed(&mut self, speed: f64) -> Result<()>;
    fn select_audio_track(&mut self, id: Option<i64>) -> Result<()>;
    fn select_subtitle_track(&mut self, id: Option<i64>) -> Result<()>;
    fn add_subtitle_file(&mut self, path: &str) -> Result<()>;
    fn apply_profile(&mut self, profile: MemoryProfile, audio_only: bool) -> Result<()>;
    fn set_video_window(&mut self, _handle: usize) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "set_video_window",
        })
    }
    fn set_aspect_ratio(&mut self, _ratio: AspectRatio) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "aspect_ratio",
        })
    }
    fn set_hwdec_mode(&mut self, _mode: HwdecMode) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "hwdec_mode",
        })
    }
    fn set_audio_eq(&mut self, _preset: &AudioEqPreset) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "audio_eq",
        })
    }
    fn set_audio_delay(&mut self, _secs: f64) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "audio_delay",
        })
    }
    fn set_subtitle_style(&mut self, _style: &SubtitleStyle) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "subtitle_style",
        })
    }
    fn set_video_color(&mut self, _color: VideoColor) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "video_color",
        })
    }
    fn set_video_zoom(&mut self, _zoom: f64) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "video_zoom",
        })
    }
    fn set_video_rotate(&mut self, _degrees: i32) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "video_rotate",
        })
    }
    fn set_deinterlace(&mut self, _enabled: bool) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "deinterlace",
        })
    }
    fn set_deband(&mut self, _enabled: bool) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "deband",
        })
    }
    fn set_tone_mapping(&mut self, _tm: ToneMapping) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "tone_mapping",
        })
    }
    fn set_video_flip(&mut self, _hflip: bool, _vflip: bool) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "video_flip",
        })
    }
    fn set_audio_channels(&mut self, _ch: AudioChannels) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "audio_channels",
        })
    }
    fn set_pitch_correction(&mut self, _enabled: bool) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "pitch_correction",
        })
    }
    fn add_audio_file(&mut self, _path: &str) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "external_audio",
        })
    }
    fn send_raw_command(&mut self, _args: &[&str]) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "raw_command",
        })
    }
    fn set_ab_loop(&mut self, _a: Option<f64>, _b: Option<f64>) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "ab_loop",
        })
    }
    fn frame_step(&mut self, _forward: bool) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "frame_step",
        })
    }
    fn screenshot(&mut self, _path: &str, _mode: ScreenshotMode) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "screenshot",
        })
    }
    fn set_chapter(&mut self, _index: i64) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "chapters",
        })
    }
    fn set_raw_option(&mut self, _key: &str, _value: &str) -> Result<()> {
        Err(ViduError::Unsupported {
            engine: self.name(),
            feature: "raw_option",
        })
    }
    fn resize_video_viewport(&mut self, _width: u32, _height: u32) {}
    /// Advances simulated backends (no-op for event-driven engines).
    fn tick(&mut self) {}
}

struct MockState {
    source: Option<String>,
    title: String,
    kind: MediaKind,
    paused: bool,
    stopped: bool,
    position: f64,
    duration: f64,
    volume: f64,
    muted: bool,
    speed: f64,
    profile: MemoryProfile,
    audio_only: bool,
    tracks: Vec<TrackInfo>,
    generation: u64,
    last_tick: Instant,
}

/// Lightweight simulation backend enabled **only** when explicitly requested
/// (`EngineKind::Mock` or `--mock` in tests/development).
pub struct MockBackend {
    state: Arc<Mutex<MockState>>,
    bus: EventBus,
}

impl MockBackend {
    pub fn new(bus: EventBus, profile: MemoryProfile, audio_only: bool) -> Self {
        Self {
            state: Arc::new(Mutex::new(MockState {
                source: None,
                title: String::new(),
                kind: MediaKind::Unknown,
                paused: false,
                stopped: true,
                position: 0.0,
                duration: 0.0,
                volume: 85.0,
                muted: false,
                speed: 1.0,
                profile,
                audio_only,
                tracks: Vec::new(),
                generation: 0,
                last_tick: Instant::now(),
            })),
            bus,
        }
    }

    fn emit(&self, ev: PlayerEvent) {
        self.bus.push(ev);
    }

    fn build_demo_tracks(kind: MediaKind, audio_only: bool) -> Vec<TrackInfo> {
        let mut tracks = Vec::new();
        if !kind.is_audio_only() && !audio_only {
            tracks.push(TrackInfo {
                id: 1,
                kind: TrackKind::Video,
                title: "2160p HDR10".into(),
                lang: None,
                codec: Some("hevc".into()),
                selected: true,
                external: false,
            });
        }
        tracks.push(TrackInfo {
            id: 1,
            kind: TrackKind::Audio,
            title: "Original Stereo".into(),
            lang: Some("fa".into()),
            codec: Some("opus".into()),
            selected: true,
            external: false,
        });
        tracks.push(TrackInfo {
            id: 2,
            kind: TrackKind::Audio,
            title: "Surround 5.1".into(),
            lang: Some("en".into()),
            codec: Some("eac3".into()),
            selected: false,
            external: false,
        });
        if !kind.is_audio_only() {
            tracks.push(TrackInfo {
                id: 1,
                kind: TrackKind::Subtitle,
                title: "فارسی (ASS)".into(),
                lang: Some("fa".into()),
                codec: Some("ass".into()),
                selected: true,
                external: false,
            });
            tracks.push(TrackInfo {
                id: 2,
                kind: TrackKind::Subtitle,
                title: "English (SRT)".into(),
                lang: Some("en".into()),
                codec: Some("subrip".into()),
                selected: false,
                external: false,
            });
        }
        tracks
    }
}

impl PlaybackBackend for MockBackend {
    fn name(&self) -> &'static str {
        "mock-preview"
    }

    fn is_real_engine(&self) -> bool {
        false
    }

    fn load(&mut self, source: &str) -> Result<()> {
        let kind = classify_source(source);
        let title = display_title(source);
        let duration = if kind.is_audio_only() { 238.0 } else { 142.0 };
        let tracks = {
            let mut st = self.state.lock();
            st.source = Some(source.to_string());
            st.title = title.clone();
            st.kind = kind;
            st.paused = false;
            st.stopped = false;
            st.position = 0.0;
            st.duration = duration;
            st.generation = st.generation.wrapping_add(1);
            st.last_tick = Instant::now();
            st.tracks = Self::build_demo_tracks(kind, st.audio_only);
            st.tracks.clone()
        };

        self.emit(PlayerEvent::StateChanged(PlaybackStatus::Loading));
        self.emit(PlayerEvent::MediaLoaded {
            title,
            kind,
            duration_secs: duration,
        });
        self.emit(PlayerEvent::TracksUpdated(tracks));
        if !kind.is_audio_only() {
            self.emit(PlayerEvent::VideoDimensions {
                width: 1920,
                height: 1080,
            });
        } else {
            self.emit(PlayerEvent::VideoDimensions {
                width: 0,
                height: 0,
            });
        }
        self.emit(PlayerEvent::HwdecChanged(Some("preview-none".into())));
        self.emit(PlayerEvent::VideoCodecChanged(if kind.is_audio_only() {
            None
        } else {
            Some("hevc".into())
        }));
        self.emit(PlayerEvent::AudioCodecChanged(Some("opus".into())));
        self.emit(PlayerEvent::FpsChanged(if kind.is_audio_only() { 0.0 } else { 23.976 }));
        if !kind.is_audio_only() {
            self.emit(PlayerEvent::ChaptersUpdated(vec![
                ChapterInfo { index: 0, title: "شروع".into(), time_secs: 0.0 },
                ChapterInfo { index: 1, title: "بخش میانی".into(), time_secs: duration * 0.45 },
                ChapterInfo { index: 2, title: "پایان‌بندی".into(), time_secs: duration * 0.85 },
            ]));
            self.emit(PlayerEvent::ChapterChanged(0));
        } else {
            self.emit(PlayerEvent::ChaptersUpdated(Vec::new()));
            self.emit(PlayerEvent::ChapterChanged(-1));
        }
        self.emit(PlayerEvent::StateChanged(PlaybackStatus::Playing));
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) -> Result<()> {
        let stopped = {
            let mut st = self.state.lock();
            st.paused = paused;
            st.last_tick = Instant::now();
            st.stopped
        };
        if !stopped {
            self.emit(PlayerEvent::StateChanged(if paused {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Playing
            }));
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        {
            let mut st = self.state.lock();
            st.stopped = true;
            st.paused = false;
            st.position = 0.0;
        }
        self.emit(PlayerEvent::PositionChanged {
            position_secs: 0.0,
            duration_secs: 0.0,
        });
        self.emit(PlayerEvent::StateChanged(PlaybackStatus::Stopped));
        Ok(())
    }

    fn seek_absolute(&mut self, seconds: f64) -> Result<()> {
        let (pos, dur) = {
            let mut st = self.state.lock();
            let clamped = seconds.clamp(0.0, st.duration.max(0.0));
            st.position = clamped;
            st.last_tick = Instant::now();
            (st.position, st.duration)
        };
        self.emit(PlayerEvent::PositionChanged {
            position_secs: pos,
            duration_secs: dur,
        });
        Ok(())
    }

    fn seek_relative(&mut self, delta_seconds: f64) -> Result<()> {
        let target = {
            let st = self.state.lock();
            st.position + delta_seconds
        };
        self.seek_absolute(target)
    }

    fn set_volume(&mut self, volume: f64) -> Result<()> {
        let (vol, muted) = {
            let mut st = self.state.lock();
            st.volume = volume.clamp(0.0, 150.0);
            (st.volume, st.muted)
        };
        self.emit(PlayerEvent::VolumeChanged { volume: vol, muted });
        Ok(())
    }

    fn set_muted(&mut self, muted: bool) -> Result<()> {
        let vol = {
            let mut st = self.state.lock();
            st.muted = muted;
            st.volume
        };
        self.emit(PlayerEvent::VolumeChanged { volume: vol, muted });
        Ok(())
    }

    fn set_speed(&mut self, speed: f64) -> Result<()> {
        let speed = speed.clamp(0.25, 4.0);
        self.state.lock().speed = speed;
        self.emit(PlayerEvent::SpeedChanged(speed));
        Ok(())
    }

    fn select_audio_track(&mut self, id: Option<i64>) -> Result<()> {
        let tracks = {
            let mut st = self.state.lock();
            for t in &mut st.tracks {
                if t.kind == TrackKind::Audio {
                    t.selected = Some(t.id) == id;
                }
            }
            st.tracks.clone()
        };
        self.emit(PlayerEvent::TracksUpdated(tracks));
        Ok(())
    }

    fn select_subtitle_track(&mut self, id: Option<i64>) -> Result<()> {
        let tracks = {
            let mut st = self.state.lock();
            for t in &mut st.tracks {
                if t.kind == TrackKind::Subtitle {
                    t.selected = Some(t.id) == id;
                }
            }
            st.tracks.clone()
        };
        self.emit(PlayerEvent::TracksUpdated(tracks));
        Ok(())
    }

    fn add_subtitle_file(&mut self, path: &str) -> Result<()> {
        let tracks = {
            let mut st = self.state.lock();
            let next_id = st
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Subtitle)
                .map(|t| t.id)
                .max()
                .unwrap_or(0)
                + 1;
            for t in &mut st.tracks {
                if t.kind == TrackKind::Subtitle {
                    t.selected = false;
                }
            }
            st.tracks.push(TrackInfo {
                id: next_id,
                kind: TrackKind::Subtitle,
                title: display_title(path),
                lang: None,
                codec: Some("external".into()),
                selected: true,
                external: true,
            });
            st.tracks.clone()
        };
        self.emit(PlayerEvent::TracksUpdated(tracks));
        Ok(())
    }

    fn apply_profile(&mut self, profile: MemoryProfile, audio_only: bool) -> Result<()> {
        let tracks = {
            let mut st = self.state.lock();
            st.profile = profile;
            st.audio_only = audio_only;
            if st.source.is_some() {
                st.tracks = Self::build_demo_tracks(st.kind, audio_only);
                Some(st.tracks.clone())
            } else {
                None
            }
        };
        if let Some(tracks) = tracks {
            self.emit(PlayerEvent::TracksUpdated(tracks));
        }
        Ok(())
    }

    fn tick(&mut self) {
        let (emit_pos, reached_eof) = {
            let mut st = self.state.lock();
            if st.stopped || st.paused || st.duration <= 0.0 {
                st.last_tick = Instant::now();
                return;
            }
            let now = Instant::now();
            let elapsed = now.duration_since(st.last_tick);
            if elapsed < Duration::from_millis(80) {
                return;
            }
            st.last_tick = now;
            st.position += elapsed.as_secs_f64() * st.speed;
            if st.position >= st.duration {
                st.position = st.duration;
                st.paused = true;
                (Some((st.position, st.duration)), true)
            } else {
                (Some((st.position, st.duration)), false)
            }
        };

        if let Some((pos, dur)) = emit_pos {
            let ahead = self.state.lock().profile.cache_budget_mib() as f64 * 0.2;
            self.emit(PlayerEvent::PositionChanged {
                position_secs: pos,
                duration_secs: dur,
            });
            self.emit(PlayerEvent::BufferedChanged((pos + ahead).min(dur)));
        }
        if reached_eof {
            let generation = self.state.lock().generation;
            self.emit(PlayerEvent::StateChanged(PlaybackStatus::Ended));
            self.emit(PlayerEvent::EndOfFile {
                generation,
                reached_eof: true,
                error: None,
            });
        }
    }
    fn set_aspect_ratio(&mut self, _ratio: AspectRatio) -> Result<()> { Ok(()) }
    fn set_hwdec_mode(&mut self, _mode: HwdecMode) -> Result<()> { Ok(()) }
    fn set_audio_eq(&mut self, _preset: &AudioEqPreset) -> Result<()> { Ok(()) }
    fn set_audio_delay(&mut self, _secs: f64) -> Result<()> { Ok(()) }
    fn set_subtitle_style(&mut self, _style: &SubtitleStyle) -> Result<()> { Ok(()) }
    fn set_video_color(&mut self, _color: VideoColor) -> Result<()> { Ok(()) }
    fn set_video_zoom(&mut self, _zoom: f64) -> Result<()> { Ok(()) }
    fn set_video_rotate(&mut self, _degrees: i32) -> Result<()> { Ok(()) }
    fn set_deinterlace(&mut self, _enabled: bool) -> Result<()> { Ok(()) }
    fn set_deband(&mut self, _enabled: bool) -> Result<()> { Ok(()) }
    fn set_tone_mapping(&mut self, _tm: ToneMapping) -> Result<()> { Ok(()) }
    fn set_video_flip(&mut self, _hflip: bool, _vflip: bool) -> Result<()> { Ok(()) }
    fn set_audio_channels(&mut self, _ch: AudioChannels) -> Result<()> { Ok(()) }
    fn set_pitch_correction(&mut self, _enabled: bool) -> Result<()> { Ok(()) }
    fn add_audio_file(&mut self, _path: &str) -> Result<()> { Ok(()) }
    fn send_raw_command(&mut self, _args: &[&str]) -> Result<()> { Ok(()) }
    fn set_ab_loop(&mut self, _a: Option<f64>, _b: Option<f64>) -> Result<()> { Ok(()) }
    fn frame_step(&mut self, _forward: bool) -> Result<()> { Ok(()) }
    fn screenshot(&mut self, _path: &str, _mode: ScreenshotMode) -> Result<()> { Ok(()) }
    fn set_chapter(&mut self, _index: i64) -> Result<()> { Ok(()) }
    fn set_raw_option(&mut self, _key: &str, _value: &str) -> Result<()> { Ok(()) }
    fn set_video_window(&mut self, _handle: usize) -> Result<()> { Ok(()) }
}

/// Backend returned only when an engine failed to initialize so callers always get
/// explicit errors and `open()` can never falsely transition to `PlaybackStatus::Playing`.
pub struct FailedBackend {
    engine_name: &'static str,
    reason: String,
}

impl FailedBackend {
    pub fn new(engine_name: &'static str, reason: impl Into<String>) -> Self {
        Self {
            engine_name,
            reason: reason.into(),
        }
    }

    fn fail<T>(&self) -> Result<T> {
        Err(ViduError::EngineUnavailable {
            engine: self.engine_name,
            reason: self.reason.clone(),
        })
    }
}

impl PlaybackBackend for FailedBackend {
    fn name(&self) -> &'static str { self.engine_name }
    fn is_real_engine(&self) -> bool { false }
    fn load(&mut self, _source: &str) -> Result<()> { self.fail() }
    fn set_paused(&mut self, _paused: bool) -> Result<()> { self.fail() }
    fn stop(&mut self) -> Result<()> { Ok(()) }
    fn seek_absolute(&mut self, _seconds: f64) -> Result<()> { self.fail() }
    fn seek_relative(&mut self, _delta_seconds: f64) -> Result<()> { self.fail() }
    fn set_volume(&mut self, _volume: f64) -> Result<()> { self.fail() }
    fn set_muted(&mut self, _muted: bool) -> Result<()> { self.fail() }
    fn set_speed(&mut self, _speed: f64) -> Result<()> { self.fail() }
    fn select_audio_track(&mut self, _id: Option<i64>) -> Result<()> { self.fail() }
    fn select_subtitle_track(&mut self, _id: Option<i64>) -> Result<()> { self.fail() }
    fn add_subtitle_file(&mut self, _path: &str) -> Result<()> { self.fail() }
    fn apply_profile(&mut self, _profile: MemoryProfile, _audio_only: bool) -> Result<()> { self.fail() }
}
