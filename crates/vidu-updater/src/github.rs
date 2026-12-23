//! Official GitHub Releases API client (`ureq` + strict `rustls` TLS).

use crate::manifest::{
    is_allowed_download_url, is_allowed_release_page_url, LatestManifest, OFFICIAL_LATEST_API_URL,
};
use crate::verification::{verify_manifest_ed25519, verify_manifest_with_embedded_key};
use crate::version::{is_newer_stable, parse_version};
use crate::UpdaterError;
use serde::Deserialize;
use std::io::Read;
use std::time::Duration;

const USER_AGENT: &str = concat!("Vidu/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Zhivar84/vidu)");
const MAX_METADATA_BYTES: u64 = 1024 * 1024; // 1 MiB safety cap for JSON/sig responses

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

#[derive(Debug, Clone)]
pub struct CheckedRelease {
    pub version: String,
    pub published_at: String,
    pub release_url: String,
    pub manifest: LatestManifest,
    pub manifest_verified: bool,
    pub verification_error: Option<String>,
}

pub fn build_http_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(timeout_secs))
        .redirects(5)
        .user_agent(USER_AGENT)
        .build()
}

/// Checks GitHub's `/releases/latest` endpoint, ignores Draft/Pre-release entries,
/// downloads `latest.json` + `latest.json.sig`, and verifies Ed25519 authenticity.
pub fn fetch_latest_verified(
    current_version: &str,
    explicit_public_key: Option<&[u8; 32]>,
) -> Result<Option<CheckedRelease>, UpdaterError> {
    let agent = build_http_agent(20);
    let resp = agent
        .get(OFFICIAL_LATEST_API_URL)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(map_ureq_err)?;

    let body = read_limited_string(resp, MAX_METADATA_BYTES)?;
    let release: GithubRelease = serde_json::from_str(&body)
        .map_err(|e| UpdaterError::InvalidManifest(format!("GitHub release JSON error: {e}")))?;

    if release.draft || release.prerelease {
        return Ok(None);
    }

    let candidate_ver = parse_version(&release.tag_name)?.to_string();
    if !is_newer_stable(current_version, &candidate_ver)? {
        return Ok(None);
    }

    if !release.html_url.is_empty() && !is_allowed_release_page_url(&release.html_url) {
        return Err(UpdaterError::UntrustedUrl(release.html_url));
    }

    // Require signed `latest.json` + `latest.json.sig` assets for safe automatic updates.
    let manifest_asset = release.assets.iter().find(|a| a.name == "latest.json");
    let sig_asset = release.assets.iter().find(|a| a.name == "latest.json.sig");

    let (Some(m_asset), Some(s_asset)) = (manifest_asset, sig_asset) else {
        // Return release metadata marked strictly unverified so UI can inform the user
        // WITHOUT allowing automatic download/install.
        let fallback_manifest = LatestManifest {
            version: candidate_ver.clone(),
            published_at: release.published_at.clone(),
            notes: release.body.clone(),
            release_url: release.html_url.clone(),
            assets: Vec::new(),
        };
        return Ok(Some(CheckedRelease {
            version: candidate_ver,
            published_at: release.published_at,
            release_url: release.html_url,
            manifest: fallback_manifest,
            manifest_verified: false,
            verification_error: Some("فایل امضاشدهٔ latest.json یا latest.json.sig در این نسخه موجود نیست.".into()),
        }));
    };

    if !is_allowed_download_url(&m_asset.browser_download_url) {
        return Err(UpdaterError::UntrustedUrl(m_asset.browser_download_url.clone()));
    }
    if !is_allowed_download_url(&s_asset.browser_download_url) {
        return Err(UpdaterError::UntrustedUrl(s_asset.browser_download_url.clone()));
    }

    let m_resp = agent
        .get(&m_asset.browser_download_url)
        .call()
        .map_err(map_ureq_err)?;
    let manifest_bytes = read_limited_bytes(m_resp, MAX_METADATA_BYTES)?;

    let s_resp = agent
        .get(&s_asset.browser_download_url)
        .call()
        .map_err(map_ureq_err)?;
    let sig_text = read_limited_string(s_resp, 16 * 1024)?;

    let verify_res = match explicit_public_key {
        Some(pk) => verify_manifest_ed25519(&manifest_bytes, &sig_text, pk),
        None => verify_manifest_with_embedded_key(&manifest_bytes, &sig_text),
    };

    let manifest: LatestManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| UpdaterError::InvalidManifest(format!("latest.json parse error: {e}")))?;
    manifest.validate_urls_and_digests()?;

    // Verify manifest version itself is newer & matches release tag.
    let manifest_ver = parse_version(&manifest.version)?.to_string();
    if manifest_ver != candidate_ver || !is_newer_stable(current_version, &manifest_ver)? {
        return Err(UpdaterError::InvalidManifest(format!(
            "manifest version '{manifest_ver}' does not match release tag '{candidate_ver}'"
        )));
    }

    // Keep fallback release notes if manifest omitted them.
    let mut final_manifest = manifest;
    if final_manifest.notes.trim().is_empty() {
        final_manifest.notes = release.body.clone();
    }
    if final_manifest.release_url.trim().is_empty() {
        final_manifest.release_url = release.html_url.clone();
    }

    let _ = m_asset.size;

    match verify_res {
        Ok(()) => Ok(Some(CheckedRelease {
            version: candidate_ver,
            published_at: final_manifest.published_at.clone(),
            release_url: final_manifest.release_url.clone(),
            manifest: final_manifest,
            manifest_verified: true,
            verification_error: None,
        })),
        Err(err) => Ok(Some(CheckedRelease {
            version: candidate_ver,
            published_at: final_manifest.published_at.clone(),
            release_url: final_manifest.release_url.clone(),
            manifest: final_manifest,
            manifest_verified: false,
            verification_error: Some(err.to_string()),
        })),
    }
}

pub fn map_ureq_err(err: ureq::Error) -> UpdaterError {
    match err {
        ureq::Error::Status(code, _resp) => UpdaterError::Network(format!("HTTP {code}")),
        ureq::Error::Transport(t) => UpdaterError::Network(t.to_string()),
    }
}

fn read_limited_bytes(resp: ureq::Response, limit: u64) -> Result<Vec<u8>, UpdaterError> {
    let mut out = Vec::new();
    resp.into_reader()
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(|e| UpdaterError::Network(e.to_string()))?;
    if out.len() as u64 > limit {
        return Err(UpdaterError::InvalidManifest("metadata response exceeded size cap".into()));
    }
    Ok(out)
}

fn read_limited_string(resp: ureq::Response, limit: u64) -> Result<String, UpdaterError> {
    let bytes = read_limited_bytes(resp, limit)?;
    String::from_utf8(bytes)
        .map_err(|e| UpdaterError::InvalidManifest(format!("invalid UTF-8 metadata: {e}")))
}
