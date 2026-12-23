//! Signed `latest.json` manifest schema and official GitHub URL allowlist.

use crate::UpdaterError;
use serde::{Deserialize, Serialize};

pub const REPO_OWNER: &str = "Zhivar84";
pub const REPO_NAME: &str = "vidu";
pub const OFFICIAL_REPO_URL: &str = "https://github.com/Zhivar84/vidu";
pub const OFFICIAL_RELEASES_URL: &str = "https://github.com/Zhivar84/vidu/releases";
pub const OFFICIAL_LATEST_API_URL: &str =
    "https://api.github.com/repos/Zhivar84/vidu/releases/latest";

/// Verified update manifest published as `latest.json` on each GitHub Release.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LatestManifest {
    pub version: String,
    pub published_at: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub release_url: String,
    pub assets: Vec<ManifestAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManifestAsset {
    /// Target platform (`"windows"`, `"linux"`, `"android"`).
    pub platform: String,
    /// CPU architecture (`"x64"`, `"arm64"`, etc.).
    pub arch: String,
    /// Package type (`"installer"` or `"portable"`).
    pub kind: String,
    pub filename: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex SHA-256 digest (64 hex chars).
    pub sha256: String,
}

impl LatestManifest {
    pub fn find_asset(&self, platform: &str, arch: &str, kind: &str) -> Option<&ManifestAsset> {
        self.assets.iter().find(|a| {
            a.platform.eq_ignore_ascii_case(platform)
                && a.arch.eq_ignore_ascii_case(arch)
                && a.kind.eq_ignore_ascii_case(kind)
        })
    }

    pub fn validate_urls_and_digests(&self) -> Result<(), UpdaterError> {
        if !self.release_url.is_empty() && !is_allowed_release_page_url(&self.release_url) {
            return Err(UpdaterError::UntrustedUrl(self.release_url.clone()));
        }
        for asset in &self.assets {
            if !is_allowed_download_url(&asset.url) {
                return Err(UpdaterError::UntrustedUrl(asset.url.clone()));
            }
            if asset.filename.contains('/')
                || asset.filename.contains('\\')
                || asset.filename.contains("..")
                || asset.filename.is_empty()
            {
                return Err(UpdaterError::InvalidManifest(format!(
                    "unsafe asset filename '{}'",
                    asset.filename
                )));
            }
            if asset.sha256.len() != 64 || !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(UpdaterError::InvalidManifest(format!(
                    "invalid sha256 digest for '{}'",
                    asset.filename
                )));
            }
            if asset.size == 0 {
                return Err(UpdaterError::InvalidManifest(format!(
                    "zero byte size for '{}'",
                    asset.filename
                )));
            }
        }
        Ok(())
    }

    pub fn change_bullets(&self, max_items: usize) -> Vec<String> {
        extract_change_bullets(&self.notes, max_items)
    }
}

/// Strictly allows HTTPS URLs belonging to the official repository release endpoints
/// or GitHub's official release-asset CDN hosts.
pub fn is_allowed_download_url(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix("https://") else {
        return false;
    };
    if rest.contains('\\') || rest.contains('@') || rest.contains('\0') {
        return false;
    }
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host_low = host.to_ascii_lowercase();
    let path_prefix = format!("{REPO_OWNER}/{REPO_NAME}/releases/download/").to_ascii_lowercase();
    let api_prefix = format!("repos/{REPO_OWNER}/{REPO_NAME}/releases/").to_ascii_lowercase();

    match host_low.as_str() {
        "github.com" => path.to_ascii_lowercase().starts_with(&path_prefix),
        "api.github.com" => path.to_ascii_lowercase().starts_with(&api_prefix),
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => {
            !path.is_empty()
        }
        _ => false,
    }
}

/// Strictly allows opening only official GitHub Release HTML pages in the user's browser.
pub fn is_allowed_release_page_url(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix("https://github.com/") else {
        return false;
    };
    if rest.contains('\\') || rest.contains('@') || rest.contains('"') || rest.contains('`') {
        return false;
    }
    let prefix = format!("{REPO_OWNER}/{REPO_NAME}/releases").to_ascii_lowercase();
    rest.to_ascii_lowercase().starts_with(&prefix)
}

/// Converts Markdown release notes strictly into safe plain-text bullets (never executes anything).
pub fn extract_change_bullets(notes: &str, max_items: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in notes.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("```")
            || trimmed.starts_with('|')
        {
            continue;
        }
        let cleaned = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
            .unwrap_or(trimmed)
            .replace("**", "")
            .replace('`', "");
        let cleaned = cleaned.trim();
        if !cleaned.is_empty() {
            out.push(cleaned.chars().take(120).collect());
            if out.len() >= max_items {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_official_https_allowlist() {
        assert!(is_allowed_download_url(
            "https://github.com/Zhivar84/vidu/releases/download/v0.3.1/Vidu-0.3.1-Portable-x64.zip"
        ));
        assert!(is_allowed_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset-123/file"
        ));
        assert!(is_allowed_download_url(
            "https://release-assets.githubusercontent.com/asset-123/file"
        ));
        assert!(!is_allowed_download_url(
            "http://github.com/Zhivar84/vidu/releases/download/v0.3.1/file.zip"
        ));
        assert!(!is_allowed_download_url(
            "https://evil.example.com/Zhivar84/vidu/releases/download/v0.3.1/file.zip"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/other/repo/releases/download/v1.0.0/file.zip"
        ));
        assert!(!is_allowed_download_url(
            "https://user@github.com/Zhivar84/vidu/releases/download/v0.3.1/file.zip"
        ));
    }

    #[test]
    fn extracts_plain_text_bullets_without_code_fences() {
        let md = "## Changes\n- **Faster** seek\n* Fixed `ASS` subtitles\n```sh\nrm -rf /\n```";
        let bullets = extract_change_bullets(md, 5);
        assert_eq!(bullets[0], "Faster seek");
        assert_eq!(bullets[1], "Fixed ASS subtitles");
        assert!(!bullets.iter().any(|b| b.contains("```")));
    }
}
