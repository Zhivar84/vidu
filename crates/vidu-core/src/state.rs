use crate::media::{MediaKind, TrackInfo};
use crate::profile::MemoryProfile;
use serde::{Deserialize, Serialize};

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
    pub video_width: u32,
    pub video_height: u32,
    pub tracks: Vec<TrackInfo>,
    pub selected_audio_track: Option<i64>,
    pub selected_sub_track: Option<i64>,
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
            video_width: 0,
            video_height: 0,
            tracks: Vec::new(),
            selected_audio_track: None,
            selected_sub_track: None,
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
    TracksUpdated(Vec<TrackInfo>),
    EndOfFile {
        reached_eof: bool,
        error: Option<String>,
    },
    LogMessage {
        level: String,
        text: String,
    },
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
