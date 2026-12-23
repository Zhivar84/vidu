use serde::{Deserialize, Serialize};
use std::path::Path;

/// High-level media category detected from URI/extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Video,
    Audio,
    Subtitle,
    Playlist,
    NetworkStream,
    Unknown,
}

impl MediaKind {
    pub fn is_audio_only(self) -> bool {
        self == Self::Audio
    }

    pub fn is_playable(self) -> bool {
        matches!(
            self,
            Self::Video | Self::Audio | Self::Playlist | Self::NetworkStream | Self::Unknown
        )
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::Video => "ویدیو",
            Self::Audio => "صوت",
            Self::Subtitle => "زیرنویس",
            Self::Playlist => "لیست پخش",
            Self::NetworkStream => "استریم",
            Self::Unknown => "رسانه",
        }
    }
}

/// Comprehensive extension tables matching formats supported by mpv/FFmpeg.
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "avi", "mov", "wmv", "flv", "f4v", "ts", "m2ts", "mts", "mpg",
    "mpeg", "mpe", "vob", "ogv", "3gp", "3g2", "asf", "rm", "rmvb", "divx", "xvid", "hevc",
    "h264", "h265", "264", "265", "av1", "mxf", "nut", "dv", "y4m", "bik", "gifv", "iso",
];

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "wav", "wave", "aac", "m4a", "m4b", "alac", "wma", "ape",
    "wv", "tta", "aiff", "aif", "aifc", "ac3", "eac3", "dts", "dtshd", "mka", "amr", "mid", "midi",
    "dsf", "dff", "caf", "spx", "mpc", "tak", "shn", "ra", "au",
];

pub const SUBTITLE_EXTENSIONS: &[&str] = &[
    "srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "pgs", "smi", "lrc", "mpl2", "rt", "ttml",
];

pub const PLAYLIST_EXTENSIONS: &[&str] = &["m3u", "m3u8", "pls", "xspf", "cue", "asx"];

pub const STREAM_SCHEMES: &[&str] = &[
    "http://", "https://", "rtsp://", "rtmp://", "rtmps://", "mms://", "mmsh://", "udp://",
    "rtp://", "srt://", "smb://", "ftp://", "sftp://", "hls://", "dash://", "dvd://", "bd://",
    "edl://", "lavfi://", "ytdl://",
];

/// Classifies a local file path or URL into a [`MediaKind`].
pub fn classify_source(source: &str) -> MediaKind {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return MediaKind::Unknown;
    }

    let lower = trimmed.to_ascii_lowercase();
    if STREAM_SCHEMES.iter().any(|scheme| lower.starts_with(scheme)) {
        // Check URL path extension without query string / fragment.
        let path_part = lower
            .split(['?', '#'])
            .next()
            .unwrap_or(&lower);
        if let Some(ext) = extension_from_str(path_part) {
            if ext == "m3u8" || ext == "mpd" {
                return MediaKind::NetworkStream;
            }
            if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
                return MediaKind::Audio;
            }
            if SUBTITLE_EXTENSIONS.contains(&ext.as_str()) {
                return MediaKind::Subtitle;
            }
        }
        return MediaKind::NetworkStream;
    }

    let Some(ext) = extension_from_str(&lower) else {
        return MediaKind::Unknown;
    };

    if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        MediaKind::Video
    } else if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        MediaKind::Audio
    } else if SUBTITLE_EXTENSIONS.contains(&ext.as_str()) {
        MediaKind::Subtitle
    } else if PLAYLIST_EXTENSIONS.contains(&ext.as_str()) {
        MediaKind::Playlist
    } else {
        MediaKind::Unknown
    }
}

/// Extracts a clean display title from a path or URL.
pub fn display_title(source: &str) -> String {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return String::from("بدون عنوان");
    }

    let clean = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let path = Path::new(clean);
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if !name.is_empty() {
            return name.to_string();
        }
    }
    trimmed.to_string()
}

/// Builds a file-picker filter string listing all supported video/audio formats.
pub fn all_media_extensions() -> Vec<&'static str> {
    let mut exts = Vec::with_capacity(
        VIDEO_EXTENSIONS.len() + AUDIO_EXTENSIONS.len() + PLAYLIST_EXTENSIONS.len(),
    );
    exts.extend_from_slice(VIDEO_EXTENSIONS);
    exts.extend_from_slice(AUDIO_EXTENSIONS);
    exts.extend_from_slice(PLAYLIST_EXTENSIONS);
    exts
}

fn extension_from_str(s: &str) -> Option<String> {
    Path::new(s)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackInfo {
    pub id: i64,
    pub kind: TrackKind,
    pub title: String,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
    pub external: bool,
}

impl TrackInfo {
    pub fn display_label(&self) -> String {
        let mut parts = Vec::with_capacity(3);
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        if let Some(lang) = &self.lang {
            if !lang.is_empty() && !self.title.to_lowercase().contains(&lang.to_lowercase()) {
                parts.push(lang.to_uppercase());
            }
        }
        if let Some(codec) = &self.codec {
            if !codec.is_empty() {
                parts.push(codec.to_uppercase());
            }
        }
        if parts.is_empty() {
            format!("Track #{}", self.id)
        } else {
            parts.join(" • ")
        }
    }
}
