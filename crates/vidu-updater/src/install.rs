//! Install-type detection (`Portable` vs `Installed`), silent Inno Setup upgrade
//! launcher, and safe official GitHub Release URL opener.

use crate::manifest::{is_allowed_release_page_url, ManifestAsset};
use crate::portable::{current_exe_dir, is_portable_dir, spawn_portable_helper};
use crate::UpdaterError;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    Portable,
    Installed,
}

impl InstallKind {
    pub fn detect() -> Self {
        if let Some(dir) = current_exe_dir() {
            if is_portable_dir(&dir) {
                return Self::Portable;
            }
        }
        Self::Installed
    }

    pub fn manifest_kind(self) -> &'static str {
        match self {
            Self::Portable => "portable",
            Self::Installed => "installer",
        }
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::Portable => "پرتابل (Portable)",
            Self::Installed => "نصبی (Setup)",
        }
    }
}

pub fn current_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "android") {
        "android"
    } else {
        "unknown"
    }
}

pub fn current_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "arm") {
        "arm"
    } else {
        "unknown"
    }
}

/// Launches the verified update according to install kind (`Portable` vs `Installed`).
/// Caller must save `config.toml` + current resume position first and exit right after `Ok(())`.
pub fn launch_verified_update(
    install_kind: InstallKind,
    downloaded_file: &Path,
    relaunch_after: bool,
) -> Result<(), UpdaterError> {
    if !downloaded_file.is_file() {
        return Err(UpdaterError::Io(format!(
            "downloaded update missing: {}",
            downloaded_file.display()
        )));
    }
    match install_kind {
        InstallKind::Portable => {
            let target_dir = current_exe_dir()
                .ok_or_else(|| UpdaterError::Io("cannot resolve executable directory".into()))?;
            spawn_portable_helper(downloaded_file, &target_dir, relaunch_after)
        }
        InstallKind::Installed => {
            if !cfg!(windows) {
                return Err(UpdaterError::Unsupported(
                    "automatic installer upgrade currently supports Windows only",
                ));
            }
            // Inno Setup silent upgrade reusing existing AppId (no duplicate shortcuts/installs).
            let mut cmd = Command::new(downloaded_file);
            cmd.arg("/SP-")
                .arg("/VERYSILENT")
                .arg("/SUPPRESSMSGBOXES")
                .arg("/CLOSEAPPLICATIONS")
                .arg("/NORESTART")
                .arg(if relaunch_after {
                    "/VIDURELAUNCH=1"
                } else {
                    "/VIDURELAUNCH=0"
                });
            cmd.spawn().map_err(|e| UpdaterError::Io(e.to_string()))?;
            Ok(())
        }
    }
}

pub fn pick_matching_asset<'a>(
    manifest: &'a crate::manifest::LatestManifest,
    install_kind: InstallKind,
) -> Option<&'a ManifestAsset> {
    manifest.find_asset(current_platform(), current_arch(), install_kind.manifest_kind())
}

/// Opens ONLY allowlisted official `https://github.com/Zhivar84/vidu/releases...` pages.
pub fn open_official_url(url: &str) -> Result<(), UpdaterError> {
    if !is_allowed_release_page_url(url) {
        return Err(UpdaterError::UntrustedUrl(url.to_string()));
    }
    #[cfg(target_os = "windows")]
    {
        // Use rundll32 url.dll,FileProtocolHandler — never spawns cmd.exe shell parsing.
        Command::new("rundll32.exe")
            .arg("url.dll,FileProtocolHandler")
            .arg(url)
            .spawn()
            .map_err(|e| UpdaterError::Io(e.to_string()))?;
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| UpdaterError::Io(e.to_string()))?;
        return Ok(());
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = url;
        Err(UpdaterError::Unsupported("browser open not available on this platform"))
    }
}
