//! Streaming HTTPS asset downloader with redirect allowlist, cancelation,
//! live speed/ETA reporting, and mandatory SHA-256 + size verification.

use crate::manifest::{is_allowed_download_url, ManifestAsset};
use crate::verification::verify_file_integrity;
use crate::UpdaterError;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_REDIRECTS: usize = 5;
const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB sanity cap
const USER_AGENT: &str = concat!("Vidu/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Zhivar84/vidu)");

#[derive(Debug, Clone, Default)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: f64,
    pub eta_secs: Option<u64>,
}

impl DownloadProgress {
    pub fn percent(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            ((self.downloaded_bytes as f64 / self.total_bytes as f64) * 100.0).clamp(0.0, 100.0)
                as f32
        }
    }
}

/// Downloads `asset` into `dest_dir/<filename>` via a `.part` temp file, verifying
/// every redirect host, exact file size, and SHA-256 digest before promoting.
pub fn download_and_verify<F>(
    asset: &ManifestAsset,
    dest_dir: &Path,
    cancel: &Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<PathBuf, UpdaterError>
where
    F: FnMut(DownloadProgress),
{
    if asset.size > MAX_DOWNLOAD_BYTES {
        return Err(UpdaterError::InvalidManifest(
            "asset exceeds maximum allowed download size".into(),
        ));
    }
    if !is_allowed_download_url(&asset.url) {
        return Err(UpdaterError::UntrustedUrl(asset.url.clone()));
    }

    fs::create_dir_all(dest_dir).map_err(|e| UpdaterError::Io(e.to_string()))?;
    let final_path = dest_dir.join(&asset.filename);
    let part_path = dest_dir.join(format!("{}.part", asset.filename));
    let _ = fs::remove_file(&part_path);

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .redirects(0) // Enforce allowlist on every redirect hop manually
        .user_agent(USER_AGENT)
        .build();

    let mut current_url = asset.url.clone();
    let resp = {
        let mut hop = 0usize;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(UpdaterError::Cancelled);
            }
            if !is_allowed_download_url(&current_url) {
                return Err(UpdaterError::UntrustedUrl(current_url));
            }
            let r = agent
                .get(&current_url)
                .call()
                .map_err(crate::github::map_ureq_err)?;
            let status = r.status();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                hop += 1;
                if hop > MAX_REDIRECTS {
                    return Err(UpdaterError::Network("too many redirects".into()));
                }
                let loc = r
                    .header("Location")
                    .ok_or_else(|| UpdaterError::Network("redirect without Location header".into()))?;
                current_url = loc.to_string();
                continue;
            }
            break r;
        }
    };

    let total_bytes = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(asset.size);

    let mut reader = resp.into_reader();
    let mut out = File::create(&part_path).map_err(|e| UpdaterError::Io(e.to_string()))?;
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err(UpdaterError::Cancelled);
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                drop(out);
                let _ = fs::remove_file(&part_path);
                return Err(UpdaterError::Network(format!("stream interrupted: {e}")));
            }
        };
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > MAX_DOWNLOAD_BYTES {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err(UpdaterError::InvalidManifest("download exceeded size limit".into()));
        }
        out.write_all(&buf[..n]).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            UpdaterError::Io(e.to_string())
        })?;

        if last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let speed_bps = downloaded as f64 / elapsed;
            let eta_secs = if speed_bps > 100.0 && total_bytes > downloaded {
                Some(((total_bytes - downloaded) as f64 / speed_bps).ceil() as u64)
            } else {
                None
            };
            on_progress(DownloadProgress {
                downloaded_bytes: downloaded,
                total_bytes,
                speed_bps,
                eta_secs,
            });
        }
    }

    out.flush().map_err(|e| UpdaterError::Io(e.to_string()))?;
    drop(out);

    // Emit 100% progress right before hash verification.
    let elapsed = started.elapsed().as_secs_f64().max(0.05);
    on_progress(DownloadProgress {
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.max(downloaded),
        speed_bps: downloaded as f64 / elapsed,
        eta_secs: Some(0),
    });

    if let Err(err) = verify_file_integrity(&part_path, &asset.sha256, asset.size) {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    let _ = fs::remove_file(&final_path);
    fs::rename(&part_path, &final_path).map_err(|e| UpdaterError::Io(e.to_string()))?;
    Ok(final_path)
}
