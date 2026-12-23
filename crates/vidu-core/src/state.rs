use crate::controls::{
    AbLoop, AspectRatio, AudioChannels, AudioEqPreset, ChapterInfo, HwdecMode, SubtitleStyle,
    ToneMapping, VideoColor,
};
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
