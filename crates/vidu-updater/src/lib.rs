//! Lightweight, Ed25519-verified Rust auto-updater for Vidu.
//!
//! No Windows service, no autostart entry, no WebView, and zero background
//! processes once Vidu closes.

pub mod download;
pub mod github;
pub mod install;
pub mod manifest;
pub mod portable;
pub mod verification;
pub mod version;

use crossbeam_channel::{unbounded, Receiver, Sender};
use download::{download_and_verify, DownloadProgress};
use github::{fetch_latest_verified, CheckedRelease};
pub use install::{open_official_url, InstallKind};
pub use manifest::{LatestManifest, ManifestAsset, OFFICIAL_RELEASES_URL};
pub use portable::run_portable_helper_from_args;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
pub const OFFLINE_RETRY_SECS: u64 = 60;

#[derive(Debug, Error)]
pub enum UpdaterError {
    #[error("network error: {0}")]
    Network(String),
    #[error("invalid version {0}")]
    InvalidVersion(String),
    #[error("downgrade rejected (current={current}, candidate={candidate})")]
    DowngradeRejected { current: String, candidate: String },
    #[error("pre-release rejected: {0}")]
    PreReleaseRejected(String),
    #[error("already up to date ({0})")]
    AlreadyUpToDate(String),
    #[error("invalid manifest: {0}")]
    InvalidManifest(String),
    #[error("untrusted URL rejected: {0}")]
    UntrustedUrl(String),
    #[error("updater public key not configured")]
    PublicKeyNotConfigured,
    #[error("signature verification failed: {0}")]
    InvalidSignature(String),
    #[error("integrity hash mismatch: expected {expected}, got {actual}")]
    HashMismatch { expected: String, actual: String },
    #[error("unsafe archive path rejected: {0}")]
    PathTraversal(String),
    #[error("download cancelled")]
    Cancelled,
    #[error("io error: {0}")]
    Io(String),
    #[error("unsupported: {0}")]
    Unsupported(&'static str),
}

#[derive(Debug, Clone)]
pub enum UpdaterEvent {
    CheckStarted,
    UpToDate {
        checked_at_unix: i64,
    },
    Offline {
        error: String,
    },
    UpdateAvailable(CheckedRelease),
    CheckError(String),
    DownloadStarted {
        total_bytes: u64,
    },
    DownloadProgress(DownloadProgress),
    DownloadReady {
        path: PathBuf,
        asset: ManifestAsset,
        version: String,
    },
    DownloadCancelled,
    DownloadFailed(String),
}

#[derive(Debug, Clone, Default)]
pub struct UpdateSnapshot {
    pub current_version: String,
    pub install_kind: Option<InstallKind>,
    pub checking: bool,
    pub downloading: bool,
    pub last_check_offline: bool,
    pub last_checked_unix: Option<i64>,
    pub latest_version: Option<String>,
    pub available: Option<CheckedRelease>,
    pub matching_asset: Option<ManifestAsset>,
    pub progress: DownloadProgress,
    pub downloaded_file: Option<PathBuf>,
    pub pending_install_on_exit: bool,
    pub last_error: Option<String>,
}

pub struct UpdateManager {
    current_version: String,
    install_kind: InstallKind,
    tx: Sender<UpdaterEvent>,
    rx: Receiver<UpdaterEvent>,
    check_in_flight: Arc<AtomicBool>,
    download_in_flight: Arc<AtomicBool>,
    download_cancel: Arc<AtomicBool>,
    pub snapshot: UpdateSnapshot,
}

impl UpdateManager {
    pub fn new(current_version: &str) -> Self {
        let (tx, rx) = unbounded();
        let install_kind = InstallKind::detect();
        Self {
            current_version: current_version.to_string(),
            install_kind,
            tx,
            rx,
            check_in_flight: Arc::new(AtomicBool::new(false)),
            download_in_flight: Arc::new(AtomicBool::new(false)),
            download_cancel: Arc::new(AtomicBool::new(false)),
            snapshot: UpdateSnapshot {
                current_version: current_version.to_string(),
                install_kind: Some(install_kind),
                ..UpdateSnapshot::default()
            },
        }
    }

    pub fn install_kind(&self) -> InstallKind {
        self.install_kind
    }

    pub fn current_version(&self) -> &str {
        &self.current_version
    }

    pub fn now_unix() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64
    }

    /// Returns `true` when an automatic background check is due (24h throttle;
    /// retries quietly after `OFFLINE_RETRY_SECS` if the previous check was offline).
    pub fn should_auto_check(&self, auto_enabled: bool, last_checked_unix: Option<i64>) -> bool {
        if !auto_enabled || self.snapshot.downloading || self.snapshot.downloaded_file.is_some() || self.check_in_flight.load(Ordering::Relaxed) {
            return false;
        }
        let now = Self::now_unix();
        if self.snapshot.last_check_offline {
            let last = self.snapshot.last_checked_unix.unwrap_or(0);
            return now.saturating_sub(last) >= OFFLINE_RETRY_SECS as i64;
        }
        match self.snapshot.last_checked_unix.or(last_checked_unix) {
            None => true,
            Some(prev) => now.saturating_sub(prev) >= CHECK_INTERVAL_SECS as i64,
        }
    }

    /// Spawns a single non-blocking background update check (deduplicated).
    pub fn trigger_check(&mut self, manual: bool) {
        if self
            .check_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        if manual {
            self.snapshot.last_error = None;
        }
        let tx = self.tx.clone();
        let flag = Arc::clone(&self.check_in_flight);
        let cur_ver = self.current_version.clone();
        let _ = tx.send(UpdaterEvent::CheckStarted);

        let _ = thread::Builder::new()
            .name("vidu-updater-check".into())
            .spawn(move || {
                let checked_at = Self::now_unix();
                match fetch_latest_verified(&cur_ver, None) {
                    Ok(None) => {
                        let _ = tx.send(UpdaterEvent::UpToDate {
                            checked_at_unix: checked_at,
                        });
                    }
                    Ok(Some(release)) => {
                        let _ = tx.send(UpdaterEvent::UpdateAvailable(release));
                    }
                    Err(UpdaterError::Network(msg)) => {
                        let _ = tx.send(UpdaterEvent::Offline { error: msg });
                    }
                    Err(err) => {
                        let _ = tx.send(UpdaterEvent::CheckError(err.to_string()));
                    }
                }
                flag.store(false, Ordering::SeqCst);
            });
    }

    /// Starts streaming download of the matching verified release asset in the background.
    pub fn start_download(&mut self) -> Result<(), UpdaterError> {
        let Some(ref rel) = self.snapshot.available else {
            return Err(UpdaterError::InvalidManifest("no update available".into()));
        };
        if !rel.manifest_verified {
            return Err(UpdaterError::InvalidSignature(
                rel.verification_error
                    .clone()
                    .unwrap_or_else(|| "manifest signature not verified".into()),
            ));
        }
        let Some(asset) = install::pick_matching_asset(&rel.manifest, self.install_kind).cloned()
        else {
            return Err(UpdaterError::Unsupported(
                "no matching update asset for this OS/architecture/install mode",
            ));
        };
        if self
            .download_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(());
        }
        self.download_cancel.store(false, Ordering::SeqCst);
        let dest_dir = std::env::temp_dir().join("vidu-updates").join(&rel.version);
        let tx = self.tx.clone();
        let flag = Arc::clone(&self.download_in_flight);
        let cancel = Arc::clone(&self.download_cancel);
        let version = rel.version.clone();
        let total = asset.size;
        let _ = tx.send(UpdaterEvent::DownloadStarted { total_bytes: total });

        let _ = thread::Builder::new()
            .name("vidu-updater-dl".into())
            .spawn(move || {
                let res = download_and_verify(&asset, &dest_dir, &cancel, |prog| {
                    let _ = tx.send(UpdaterEvent::DownloadProgress(prog));
                });
                match res {
                    Ok(path) => {
                        let _ = tx.send(UpdaterEvent::DownloadReady {
                            path,
                            asset,
                            version,
                        });
                    }
                    Err(UpdaterError::Cancelled) => {
                        let _ = tx.send(UpdaterEvent::DownloadCancelled);
                    }
                    Err(err) => {
                        let _ = tx.send(UpdaterEvent::DownloadFailed(err.to_string()));
                    }
                }
                flag.store(false, Ordering::SeqCst);
            });
        Ok(())
    }

    pub fn cancel_download(&mut self) {
        self.download_cancel.store(true, Ordering::SeqCst);
    }

    /// Applies the verified downloaded package immediately (caller must save config & exit).
    pub fn apply_downloaded_now(&mut self, relaunch_after: bool) -> Result<(), UpdaterError> {
        let Some(ref path) = self.snapshot.downloaded_file else {
            return Err(UpdaterError::Io("no downloaded update ready".into()));
        };
        let asset = self.snapshot.matching_asset.as_ref()
            .ok_or_else(|| UpdaterError::InvalidManifest("missing package metadata".into()))?;
        let release = self.snapshot.available.as_ref()
            .filter(|release| release.manifest_verified)
            .ok_or_else(|| UpdaterError::InvalidSignature("update not verified".into()))?;
        if install::pick_matching_asset(&release.manifest,self.install_kind) != Some(asset) {
            return Err(UpdaterError::InvalidManifest("package does not match release".into()));
        }
        // The user may defer installation for hours after download.
        verification::verify_file_integrity(path, &asset.sha256, asset.size)?;
        install::launch_verified_update(self.install_kind, path, relaunch_after)
    }

    /// Drains updater background events without blocking the UI thread.
    pub fn poll_events(&mut self) -> Vec<UpdaterEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match &ev {
                UpdaterEvent::CheckStarted => {
                    self.snapshot.checking = true;
                }
                UpdaterEvent::UpToDate { checked_at_unix } => {
                    self.snapshot.checking = false;
                    self.snapshot.last_check_offline = false;
                    self.snapshot.last_checked_unix = Some(*checked_at_unix);
                    self.snapshot.latest_version = Some(self.current_version.clone());
                    self.snapshot.available = None;
                    self.snapshot.matching_asset = None;
                    self.snapshot.last_error = None;
                }
                UpdaterEvent::Offline { error } => {
                    self.snapshot.checking = false;
                    self.snapshot.last_check_offline = true;
                    self.snapshot.last_checked_unix = Some(Self::now_unix());
                    self.snapshot.last_error = Some(error.clone());
                }
                UpdaterEvent::UpdateAvailable(rel) => {
                    self.snapshot.checking = false;
                    self.snapshot.last_check_offline = false;
                    self.snapshot.last_checked_unix = Some(Self::now_unix());
                    self.snapshot.latest_version = Some(rel.version.clone());
                    self.snapshot.matching_asset =
                        install::pick_matching_asset(&rel.manifest, self.install_kind).cloned();
                    self.snapshot.last_error = rel.verification_error.clone();
                    self.snapshot.available = Some(rel.clone());
                }
                UpdaterEvent::CheckError(msg) => {
                    self.snapshot.checking = false;
                    self.snapshot.last_checked_unix = Some(Self::now_unix());
                    self.snapshot.last_error = Some(msg.clone());
                }
                UpdaterEvent::DownloadStarted { total_bytes } => {
                    self.snapshot.downloading = true;
                    self.snapshot.progress = DownloadProgress {
                        downloaded_bytes: 0,
                        total_bytes: *total_bytes,
                        speed_bps: 0.0,
                        eta_secs: None,
                    };
                    self.snapshot.last_error = None;
                }
                UpdaterEvent::DownloadProgress(p) => {
                    self.snapshot.progress = p.clone();
                }
                UpdaterEvent::DownloadReady { path, asset, .. } => {
                    self.snapshot.downloading = false;
                    self.snapshot.downloaded_file = Some(path.clone());
                    self.snapshot.matching_asset = Some(asset.clone());
                    self.snapshot.last_error = None;
                }
                UpdaterEvent::DownloadCancelled => {
                    self.snapshot.downloading = false;
                    self.snapshot.progress = DownloadProgress::default();
                }
                UpdaterEvent::DownloadFailed(msg) => {
                    self.snapshot.downloading = false;
                    self.snapshot.last_error = Some(msg.clone());
                }
            }
            out.push(ev);
        }
        out
    }
}

impl Drop for UpdateManager {
    fn drop(&mut self) {
        self.download_cancel.store(true, Ordering::SeqCst);
    }
}

/// Formats byte counts compactly (`42.3 MB` / `512 KB`).
pub fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const KIB: f64 = 1024.0;
    if bytes as f64 >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB)
    } else if bytes as f64 >= KIB {
        format!("{:.0} KB", bytes as f64 / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_check_throttle_and_offline_retry() {
        let mut mgr = UpdateManager::new("0.3.0");
        assert!(mgr.should_auto_check(true, None));
        assert!(!mgr.should_auto_check(false, None));
        let now = UpdateManager::now_unix();
        assert!(!mgr.should_auto_check(true, Some(now - 60)));
        assert!(mgr.should_auto_check(true, Some(now - CHECK_INTERVAL_SECS as i64 - 5)));

        mgr.snapshot.last_checked_unix = Some(now);
        assert!(!mgr.should_auto_check(true,Some(now-100000)));
        mgr.snapshot.downloaded_file = Some("pending.zip".into());
        mgr.snapshot.last_checked_unix = None;
        assert!(!mgr.should_auto_check(true,None));
        mgr.snapshot.downloaded_file = None;
        mgr.snapshot.last_check_offline = true;
        mgr.snapshot.last_checked_unix = Some(now - 10);
        assert!(!mgr.should_auto_check(true, Some(now - 10)));
        mgr.snapshot.last_checked_unix = Some(now - OFFLINE_RETRY_SECS as i64 - 5);
        assert!(mgr.should_auto_check(true, Some(now - OFFLINE_RETRY_SECS as i64 - 5)));
    }

    #[test]
    fn update_available_never_downloads_without_explicit_consent() {
        let mut mgr = UpdateManager::new("0.3.0");
        let fake_manifest = LatestManifest {
            version: "0.3.1".into(),
            published_at: "2026-12-23T00:00:00Z".into(),
            notes: "- Security update".into(),
            release_url: "https://github.com/Zhivar84/vidu/releases/tag/v0.3.1".into(),
            assets: vec![],
        };
        let _ = mgr.tx.send(UpdaterEvent::UpdateAvailable(CheckedRelease {
            version: "0.3.1".into(),
            published_at: "2026-12-23T00:00:00Z".into(),
            release_url: "https://github.com/Zhivar84/vidu/releases/tag/v0.3.1".into(),
            manifest: fake_manifest,
            manifest_verified: false,
            verification_error: Some("missing sig".into()),
        }));
        let evs = mgr.poll_events();
        assert_eq!(evs.len(), 1);
        assert!(!mgr.snapshot.downloading);
        assert!(mgr.snapshot.downloaded_file.is_none());
        // Unsigned manifest must strictly refuse download!
        assert!(matches!(
            mgr.start_download(),
            Err(UpdaterError::InvalidSignature(_))
        ));
    }
}
