//! Advanced mpv-class playback controls: aspect ratio, HWDec, screenshots,
//! 10-band audio EQ / filters, subtitle styling & sync, video color, zoom/rotate,
//! A-B loop, sleep timer, chapters, and `mpv.conf` importing.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const EQ_BANDS_HZ: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AspectRatio {
    #[default]
    Auto,
    Ratio16x9,
    Ratio4x3,
    Ratio21x9,
    Ratio16x10,
    Ratio1x1,
}

impl AspectRatio {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Ratio16x9,
            Self::Ratio16x9 => Self::Ratio4x3,
            Self::Ratio4x3 => Self::Ratio21x9,
            Self::Ratio21x9 => Self::Ratio16x10,
            Self::Ratio16x10 => Self::Ratio1x1,
            Self::Ratio1x1 => Self::Auto,
        }
    }

    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Auto => "-1",
            Self::Ratio16x9 => "16:9",
            Self::Ratio4x3 => "4:3",
            Self::Ratio21x9 => "21:9",
            Self::Ratio16x10 => "16:10",
            Self::Ratio1x1 => "1:1",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Ratio16x9 => "16:9",
            Self::Ratio4x3 => "4:3",
            Self::Ratio21x9 => "21:9",
            Self::Ratio16x10 => "16:10",
            Self::Ratio1x1 => "1:1",
        }
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::Auto => "خودکار",
            Self::Ratio16x9 => "16:9",
            Self::Ratio4x3 => "4:3",
            Self::Ratio21x9 => "21:9",
            Self::Ratio16x10 => "16:10",
            Self::Ratio1x1 => "1:1",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "-1" | "0" => Some(Self::Auto),
            "16:9" | "16x9" => Some(Self::Ratio16x9),
            "4:3" | "4x3" => Some(Self::Ratio4x3),
            "21:9" | "21x9" => Some(Self::Ratio21x9),
            "16:10" | "16x10" => Some(Self::Ratio16x10),
            "1:1" | "1x1" => Some(Self::Ratio1x1),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HwdecMode {
    #[default]
    AutoSafe,
    AutoCopy,
    Software,
}

impl HwdecMode {
    pub fn next(self) -> Self {
        match self {
            Self::AutoSafe => Self::AutoCopy,
            Self::AutoCopy => Self::Software,
            Self::Software => Self::AutoSafe,
        }
    }

    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::AutoSafe => "auto-safe",
            Self::AutoCopy => "auto-copy",
            Self::Software => "no",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::AutoSafe => "auto-safe",
            Self::AutoCopy => "auto-copy",
            Self::Software => "software",
        }
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::AutoSafe => "سخت‌افزاری (Zero-copy)",
            Self::AutoCopy => "سخت‌افزاری (Copy)",
            Self::Software => "نرم‌افزاری (CPU)",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "auto-safe" | "safe" | "yes" => Some(Self::AutoSafe),
            "auto-copy" | "copy" => Some(Self::AutoCopy),
            "no" | "off" | "sw" | "software" => Some(Self::Software),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ScreenshotMode {
    #[default]
    Subtitles,
    Video,
    Window,
}

impl ScreenshotMode {
    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Subtitles => "subtitles",
            Self::Video => "video",
            Self::Window => "window",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToneMapping {
    #[default]
    Auto,
    Bt2446a,
    Hable,
    Mobius,
    Reinhard,
    Clip,
}

impl ToneMapping {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Bt2446a,
            Self::Bt2446a => Self::Hable,
            Self::Hable => Self::Mobius,
            Self::Mobius => Self::Reinhard,
            Self::Reinhard => Self::Clip,
            Self::Clip => Self::Auto,
        }
    }

    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Bt2446a => "bt.2446a",
            Self::Hable => "hable",
            Self::Mobius => "mobius",
            Self::Reinhard => "reinhard",
            Self::Clip => "clip",
        }
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::Auto => "خودکار",
            Self::Bt2446a => "BT.2446a",
            Self::Hable => "Hable",
            Self::Mobius => "Mobius",
            Self::Reinhard => "Reinhard",
            Self::Clip => "Clip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AudioChannels {
    #[default]
    Auto,
    Stereo,
    Mono,
}

impl AudioChannels {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Stereo,
            Self::Stereo => Self::Mono,
            Self::Mono => Self::Auto,
        }
    }

    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Auto => "auto-safe",
            Self::Stereo => "stereo",
            Self::Mono => "mono",
        }
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::Auto => "خودکار",
            Self::Stereo => "استریو",
            Self::Mono => "مونو",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum AudioEqPreset {
    #[default]
    Off,
    Flat,
    BassBoost,
    VocalBoost,
    NightMode,
    Cinema,
    TrebleBoost,
    Custom([f32; 10]),
}

impl AudioEqPreset {
    pub fn next(&self) -> Self {
        match self {
            Self::Off => Self::BassBoost,
            Self::BassBoost => Self::VocalBoost,
            Self::VocalBoost => Self::NightMode,
            Self::NightMode => Self::Cinema,
            Self::Cinema => Self::TrebleBoost,
            Self::TrebleBoost => Self::Off,
            Self::Flat | Self::Custom(_) => Self::Off,
        }
    }

    pub fn label_fa(&self) -> &'static str {
        match self {
            Self::Off => "خاموش",
            Self::Flat => "تخت",
            Self::BassBoost => "تقویت بیس",
            Self::VocalBoost => "تقویت صدا/دیالوگ",
            Self::NightMode => "حالت شب (نرمالایز)",
            Self::Cinema => "سینمایی",
            Self::TrebleBoost => "تقویت زیر",
            Self::Custom(_) => "سفارشی",
        }
    }

    pub fn label_en(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Flat => "flat",
            Self::BassBoost => "bass",
            Self::VocalBoost => "vocal",
            Self::NightMode => "night",
            Self::Cinema => "cinema",
            Self::TrebleBoost => "treble",
            Self::Custom(_) => "custom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Some(Self::Off),
            "flat" => Some(Self::Flat),
            "bass" | "bass-boost" => Some(Self::BassBoost),
            "vocal" | "dialogue" | "voice" => Some(Self::VocalBoost),
            "night" | "night-mode" | "loudnorm" => Some(Self::NightMode),
            "cinema" | "movie" => Some(Self::Cinema),
            "treble" | "treble-boost" => Some(Self::TrebleBoost),
            _ => None,
        }
    }

    pub fn gains_db(&self) -> [f32; 10] {
        match self {
            Self::Off | Self::Flat | Self::NightMode => [0.0; 10],
            Self::BassBoost => [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            Self::VocalBoost => [-2.0, -2.0, -1.0, 1.5, 4.0, 5.0, 4.0, 2.0, 0.0, -1.0],
            Self::Cinema => [4.0, 3.0, 1.0, 0.0, 0.0, 1.0, 2.0, 3.0, 3.5, 2.5],
            Self::TrebleBoost => [0.0, 0.0, 0.0, 0.0, 0.5, 1.5, 3.0, 4.5, 5.5, 6.0],
            Self::Custom(g) => *g,
        }
    }

    /// Builds a valid libmpv `af` property string using FFmpeg `lavfi` filters.
    pub fn mpv_af_string(&self) -> String {
        match self {
            Self::Off | Self::Flat => String::new(),
            Self::NightMode => "lavfi=[dynaudnorm=f=150:g=15:p=0.9]".to_string(),
            other => {
                let gains = other.gains_db();
                let mut filters = Vec::new();
                for (hz, gain) in EQ_BANDS_HZ.iter().zip(gains.iter()) {
                    let g = gain.clamp(-12.0, 12.0);
                    if g.abs() >= 0.1 {
                        filters.push(format!("equalizer=f={hz}:width_type=o:width=1:g={g:.1}"));
                    }
                }
                if filters.is_empty() {
                    String::new()
                } else {
                    format!("lavfi=[{}]", filters.join(","))
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VideoColor {
    /// Range: -100..=100
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub gamma: i32,
    pub hue: i32,
}

impl VideoColor {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_neutral(&self) -> bool {
        self.brightness == 0
            && self.contrast == 0
            && self.saturation == 0
            && self.gamma == 0
            && self.hue == 0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyle {
    pub visible: bool,
    pub scale: f64,
    pub delay_secs: f64,
    pub pos: i32,
    pub font: Option<String>,
    pub color: String,
    pub border_size: f64,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            visible: true,
            scale: 1.0,
            delay_secs: 0.0,
            pos: 96,
            font: None,
            color: "#FFFFFF".into(),
            border_size: 2.5,
        }
    }
}

/// Three-step mpv-style A-B loop state (`Off -> A set -> A+B looping -> Off`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct AbLoop {
    pub a: Option<f64>,
    pub b: Option<f64>,
}

impl AbLoop {
    pub fn cycle(&mut self, current_secs: f64) -> &'static str {
        match (self.a, self.b) {
            (None, _) => {
                self.a = Some(current_secs.max(0.0));
                self.b = None;
                "نقطه A ثبت شد"
            }
            (Some(a), None) => {
                if current_secs > a + 0.1 {
                    self.b = Some(current_secs);
                    "حلقه A–B فعال شد"
                } else {
                    self.a = None;
                    self.b = None;
                    "حلقه A–B لغو شد"
                }
            }
            (Some(_), Some(_)) => {
                self.a = None;
                self.b = None;
                "حلقه A–B خاموش شد"
            }
        }
    }

    pub fn clear(&mut self) {
        self.a = None;
        self.b = None;
    }

    pub fn is_active(&self) -> bool {
        matches!((self.a, self.b), (Some(a), Some(b)) if b > a)
    }
}

/// Lightweight monotonic sleep timer that stops/pauses playback cleanly.
#[derive(Debug, Clone, Default)]
pub struct SleepTimer {
    deadline: Option<Instant>,
}

impl SleepTimer {
    pub fn set_minutes(&mut self, minutes: u64) {
        self.deadline = (minutes > 0).then(|| Instant::now() + Duration::from_secs(minutes * 60));
    }

    pub fn clear(&mut self) {
        self.deadline = None;
    }

    pub fn remaining_secs(&self) -> Option<u64> {
        let dl = self.deadline?;
        let now = Instant::now();
        Some(dl.saturating_duration_since(now).as_secs())
    }

    pub fn check_expired(&mut self) -> bool {
        let Some(dl) = self.deadline else {
            return false;
        };
        if Instant::now() >= dl {
            self.deadline = None;
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub index: i64,
    pub title: String,
    pub time_secs: f64,
}

/// Returns a clean default screenshot destination path inside the user's Pictures folder.
pub fn default_screenshot_path(title: &str, position_secs: f64) -> PathBuf {
    let base = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("Vidu");
    let _ = std::fs::create_dir_all(&base);
    let safe_stem: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(36)
        .collect();
    let stem = if safe_stem.is_empty() {
        "vidu"
    } else {
        safe_stem.trim_matches('_')
    };
    let secs = position_secs.max(0.0).floor() as u64;
    base.join(format!("{stem}_{secs:05}s.png"))
}

/// Parses classic `mpv.conf` files into `(option, value)` pairs for optional user import.
pub fn parse_mpv_conf(content: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for raw in content.lines() {
        let trimmed = raw.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        let line = trimmed.strip_prefix("--").unwrap_or(trimmed);
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if !key.is_empty() {
                out.push((key.to_string(), val.to_string()));
            }
        } else if !line.is_empty() {
            out.push((line.to_string(), "yes".to_string()));
        }
    }
    out
}

pub fn load_mpv_conf(path: &Path) -> std::io::Result<Vec<(String, String)>> {
    let text = std::fs::read_to_string(path)?;
    Ok(parse_mpv_conf(&text))
}

/// Parses classic `input.conf` lines into `(key, command)` pairs.
pub fn parse_input_conf(content: &str) -> Vec<(String, String)> {
    let mut bindings = Vec::new();
    for raw in content.lines() {
        let trimmed = raw.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let Some(key) = parts.next() else { continue };
        let Some(cmd) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if !key.is_empty() {
            bindings.push((key.to_string(), cmd.to_string()));
        }
    }
    bindings
}
