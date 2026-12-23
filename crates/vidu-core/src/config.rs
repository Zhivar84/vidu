use crate::error::{Result, ViduError};
use crate::profile::MemoryProfile;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiLanguage {
    #[default]
    Fa,
    En,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ViduConfig {
    pub profile: MemoryProfile,
    pub default_volume: f64,
    pub default_speed: f64,
    pub hwdec_enabled: bool,
    pub audio_only_mode: bool,
    pub language: UiLanguage,
    pub preferred_audio_langs: Vec<String>,
    pub preferred_sub_langs: Vec<String>,
    pub mpv_library_path: Option<PathBuf>,
    pub max_recent_items: usize,
    pub recent_items: Vec<String>,
}

impl Default for ViduConfig {
    fn default() -> Self {
        Self {
            profile: MemoryProfile::Balanced,
            default_volume: 85.0,
            default_speed: 1.0,
            hwdec_enabled: true,
            audio_only_mode: false,
            language: UiLanguage::Fa,
            preferred_audio_langs: vec!["fas".into(), "fa".into(), "eng".into(), "en".into()],
            preferred_sub_langs: vec!["fas".into(), "fa".into(), "eng".into(), "en".into()],
            mpv_library_path: None,
            max_recent_items: 25,
            recent_items: Vec::new(),
        }
    }
}

impl ViduConfig {
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("vidu").join("config.toml"))
    }

    pub fn load_or_default(path: Option<&Path>) -> Self {
        let target = path.map(Path::to_path_buf).or_else(Self::default_path);
        let Some(target) = target else {
            return Self::default();
        };
        let Ok(content) = fs::read_to_string(&target) else {
            return Self::default();
        };
        toml::from_str::<Self>(&content).unwrap_or_default()
    }

    pub fn save(&self, path: Option<&Path>) -> Result<()> {
        let target = path
            .map(Path::to_path_buf)
            .or_else(Self::default_path)
            .ok_or_else(|| ViduError::Config("cannot determine platform config directory".into()))?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self)
            .map_err(|e| ViduError::Config(format!("failed to serialize config: {e}")))?;
        fs::write(target, body)?;
        Ok(())
    }

    pub fn push_recent(&mut self, source: impl Into<String>) {
        let source = source.into();
        if source.trim().is_empty() {
            return;
        }
        self.recent_items.retain(|existing| existing != &source);
        self.recent_items.insert(0, source);
        let cap = self.max_recent_items.max(1);
        self.recent_items.truncate(cap);
    }
}
