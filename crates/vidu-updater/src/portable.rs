//! Safe portable ZIP extraction (Zip-Slip protected), backup/rollback file swap,
//! and pure-Rust Windows portable update helper (zero PowerShell/batch scripts!).

use crate::UpdaterError;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
use zip::ZipArchive;

/// Files preserved untouched inside a portable directory across updates.
const PRESERVED_PORTABLE_FILES: &[&str] = &["config.toml", "vidu.portable", "mpv.conf", "input.conf"];

/// Returns `true` when `exe_dir` contains the `vidu.portable` marker file.
pub fn is_portable_dir(exe_dir: &Path) -> bool {
    exe_dir.join("vidu.portable").is_file()
}

pub fn current_exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// Safely extracts `zip_path` into `dest_dir`, strictly rejecting any entry
/// attempting Zip-Slip path traversal (`..`, absolute paths, drive letters, symlinks).
pub fn safe_extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), UpdaterError> {
    if dest_dir.exists() {
        let _ = fs::remove_dir_all(dest_dir);
    }
    fs::create_dir_all(dest_dir).map_err(|e| UpdaterError::Io(e.to_string()))?;
    let canon_root = dest_dir.canonicalize().map_err(|e| UpdaterError::Io(e.to_string()))?;

    let file = File::open(zip_path).map_err(|e| UpdaterError::Io(e.to_string()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| UpdaterError::InvalidManifest(format!("invalid zip archive: {e}")))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| UpdaterError::InvalidManifest(format!("zip entry error: {e}")))?;

        let raw_name = entry.name().replace('\\', "/");
        let entry_path = Path::new(&raw_name);
        if !is_safe_relative_path(entry_path) {
            return Err(UpdaterError::PathTraversal(raw_name));
        }

        // Reject Unix symlinks packed into ZIP archives.
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(UpdaterError::PathTraversal(format!("symlink rejected: {raw_name}")));
            }
        }

        let target = dest_dir.join(entry_path);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| UpdaterError::Io(e.to_string()))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| UpdaterError::Io(e.to_string()))?;
        }
        // Double-check resolved parent stays strictly inside extraction root.
        let canon_parent = target
            .parent()
            .unwrap_or(dest_dir)
            .canonicalize()
            .map_err(|e| UpdaterError::Io(e.to_string()))?;
        if !canon_parent.starts_with(&canon_root) {
            return Err(UpdaterError::PathTraversal(raw_name));
        }

        let mut out = File::create(&target).map_err(|e| UpdaterError::Io(e.to_string()))?;
        io::copy(&mut entry, &mut out).map_err(|e| UpdaterError::Io(e.to_string()))?;
    }
    Ok(())
}

fn is_safe_relative_path(path: &Path) -> bool {
    if path.as_os_str().is_empty() || path.is_absolute() {
        return false;
    }
    for comp in path.components() {
        match comp {
            Component::Normal(_) => {}
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

/// Replaces files inside `target_dir` with files from `staging_dir` while:
/// - Preserving `config.toml`, `vidu.portable`, `mpv.conf`, `input.conf`
/// - Backing up replaced files into `backup_dir` first
/// - Automatically rolling back EVERY replaced file if any copy fails!
pub fn swap_portable_files_with_rollback(
    staging_dir: &Path,
    target_dir: &Path,
    backup_dir: &Path,
) -> Result<(), UpdaterError> {
    if !staging_dir.is_dir() || !target_dir.is_dir() {
        return Err(UpdaterError::Io("invalid portable update directory".into()));
    }
    if backup_dir.exists() {
        let _ = fs::remove_dir_all(backup_dir);
    }
    fs::create_dir_all(backup_dir).map_err(|e| UpdaterError::Io(e.to_string()))?;

    let mut replaced: Vec<PathBuf> = Vec::new();
    let mut created: Vec<PathBuf> = Vec::new();

    let copy_res = copy_tree_preserving(
        staging_dir,
        staging_dir,
        target_dir,
        backup_dir,
        &mut replaced,
        &mut created,
    );

    if let Err(err) = copy_res {
        // Atomic rollback: restore every backed-up file and remove newly created files.
        for rel in &replaced {
            let b_src = backup_dir.join(rel);
            let t_dst = target_dir.join(rel);
            if b_src.is_file() {
                let _ = fs::copy(&b_src, &t_dst);
            }
        }
        for rel in &created {
            let _ = fs::remove_file(target_dir.join(rel));
        }
        return Err(err);
    }

    // Ensure portable marker stays intact even if an older zip omitted it.
    let marker = target_dir.join("vidu.portable");
    if !marker.is_file() {
        let _ = fs::write(&marker, b"portable=true\n");
    }

    // Cleanup backup & staging cleanly on success.
    let _ = fs::remove_dir_all(backup_dir);
    Ok(())
}

fn copy_tree_preserving(
    root: &Path,
    cur: &Path,
    target_dir: &Path,
    backup_dir: &Path,
    replaced: &mut Vec<PathBuf>,
    created: &mut Vec<PathBuf>,
) -> Result<(), UpdaterError> {
    for entry in fs::read_dir(cur).map_err(|e| UpdaterError::Io(e.to_string()))? {
        let entry = entry.map_err(|e| UpdaterError::Io(e.to_string()))?;
        let src_path = entry.path();
        let rel = src_path
            .strip_prefix(root)
            .map_err(|e| UpdaterError::Io(e.to_string()))?
            .to_path_buf();

        if src_path.is_dir() {
            let dst_sub = target_dir.join(&rel);
            fs::create_dir_all(&dst_sub).map_err(|e| UpdaterError::Io(e.to_string()))?;
            copy_tree_preserving(root, &src_path, target_dir, backup_dir, replaced, created)?;
            continue;
        }

        // Preserve user configuration and portable marker untouched.
        if rel.components().count() == 1 {
            if let Some(name) = rel.file_name().and_then(|n| n.to_str()) {
                if PRESERVED_PORTABLE_FILES
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(name))
                    && target_dir.join(&rel).exists()
                {
                    continue;
                }
            }
        }

        let dst_path = target_dir.join(&rel);
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent).map_err(|e| UpdaterError::Io(e.to_string()))?;
        }
        if dst_path.exists() {
            let bak_path = backup_dir.join(&rel);
            if let Some(bp) = bak_path.parent() {
                fs::create_dir_all(bp).map_err(|e| UpdaterError::Io(e.to_string()))?;
            }
            fs::copy(&dst_path, &bak_path).map_err(|e| UpdaterError::Io(e.to_string()))?;
            replaced.push(rel.clone());
        } else {
            created.push(rel.clone());
        }

        // Retry transient Windows file locks right as the parent process exits.
        let mut last_err = None;
        for _ in 0..10 {
            match fs::copy(&src_path, &dst_path) {
                Ok(_) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    thread::sleep(Duration::from_millis(150));
                }
            }
        }
        if let Some(e) = last_err {
            return Err(UpdaterError::Io(format!(
                "failed copying '{}' -> '{}': {e}",
                src_path.display(),
                dst_path.display()
            )));
        }
    }
    Ok(())
}

/// Copies the current executable to a temp helper path and spawns it with
/// `--apply-portable-update <pid> <staging_dir> <target_dir> <backup_dir>` so
/// zero PowerShell/cmd windows flash and full backup/rollback runs in pure Rust.
pub fn spawn_portable_helper(
    zip_path: &Path,
    target_dir: &Path,
    relaunch_after: bool,
) -> Result<(), UpdaterError> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let work_dir = std::env::temp_dir().join(format!("vidu-portable-update-{ts}"));
    let staging_dir = work_dir.join("staging");
    let backup_dir = work_dir.join("backup");

    safe_extract_zip(zip_path, &staging_dir)?;

    let cur_exe = std::env::current_exe().map_err(|e| UpdaterError::Io(e.to_string()))?;
    let helper_exe = work_dir.join("vidu-updater-helper.exe");
    fs::copy(&cur_exe, &helper_exe).map_err(|e| UpdaterError::Io(e.to_string()))?;

    let pid = std::process::id().to_string();
    let mut cmd = Command::new(&helper_exe);
    cmd.arg("--apply-portable-update")
        .arg(pid)
        .arg(&staging_dir)
        .arg(target_dir)
        .arg(&backup_dir)
        .arg(if relaunch_after { "1" } else { "0" });
    cmd.spawn().map_err(|e| UpdaterError::Io(e.to_string()))?;
    Ok(())
}

/// Entrypoint executed inside the temporary pure-Rust helper binary after exiting Vidu.
pub fn run_portable_helper_from_args(args: &[String]) -> i32 {
    if args.len() < 6 {
        return 2;
    }
    let parent_pid = args[1].parse::<u32>().unwrap_or(0);
    let staging = Path::new(&args[2]);
    let target = Path::new(&args[3]);
    let backup = Path::new(&args[4]);
    let relaunch = args[5] == "1";

    wait_for_pid_exit(parent_pid, Duration::from_secs(15));

    let res = swap_portable_files_with_rollback(staging, target, backup);
    let _ = fs::remove_dir_all(staging);

    if res.is_ok() && relaunch {
        let exe = target.join(if cfg!(windows) {
            "vidu-desktop.exe"
        } else {
            "vidu-desktop"
        });
        if exe.is_file() {
            let _ = Command::new(exe).spawn();
        }
    }
    if res.is_ok() { 0 } else { 1 }
}

fn wait_for_pid_exit(pid: u32, max_wait: Duration) {
    if pid == 0 {
        return;
    }
    let start = Instant::now();
    // Brief unconditional pause lets Windows release exe/DLL file handles reliably.
    thread::sleep(Duration::from_millis(600));
    while start.elapsed() < max_wait {
        if !process_is_alive(pid) {
            return;
        }
        thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(windows)]
fn process_is_alive(pid: u32) -> bool {
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn CloseHandle(handle: isize) -> i32;
        fn GetExitCodeProcess(handle: isize, code: *mut u32) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h == 0 {
        return false;
    }
    let mut code = 0u32;
    let ok = unsafe { GetExitCodeProcess(h, &mut code) };
    unsafe { CloseHandle(h) };
    ok != 0 && code == STILL_ACTIVE
}

#[cfg(not(windows))]
fn process_is_alive(_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn zip_slip_entry_is_rejected() {
        let dir = std::env::temp_dir().join(format!("vidu_zipslip_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let bad_zip = dir.join("evil.zip");
        {
            let f = File::create(&bad_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("../escape.txt", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"pwned").unwrap();
            zw.finish().unwrap();
        }
        let out = dir.join("extract");
        assert!(matches!(
            safe_extract_zip(&bad_zip, &out),
            Err(UpdaterError::PathTraversal(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn portable_swap_preserves_config_and_rolls_back_on_failure() {
        let root = std::env::temp_dir().join(format!("vidu_pswap_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let staging = root.join("staging");
        let target = root.join("target");
        let backup = root.join("backup");
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&target).unwrap();

        fs::write(target.join("config.toml"), b"volume = 42").unwrap();
        fs::write(target.join("vidu.portable"), b"portable=true").unwrap();
        fs::write(target.join("app.bin"), b"OLD_VERSION").unwrap();

        fs::write(staging.join("config.toml"), b"SHOULD_NOT_OVERWRITE").unwrap();
        fs::write(staging.join("app.bin"), b"NEW_VERSION").unwrap();
        fs::write(staging.join("extra.dll"), b"EXTRA").unwrap();

        swap_portable_files_with_rollback(&staging, &target, &backup).unwrap();
        assert_eq!(fs::read_to_string(target.join("config.toml")).unwrap(), "volume = 42");
        assert_eq!(fs::read_to_string(target.join("vidu.portable")).unwrap(), "portable=true");
        assert_eq!(fs::read_to_string(target.join("app.bin")).unwrap(), "NEW_VERSION");
        assert_eq!(fs::read_to_string(target.join("extra.dll")).unwrap(), "EXTRA");
        assert!(!backup.exists(), "backup should be cleaned on success");

        // Now verify automatic rollback when replacing a file fails (destination is a directory).
        let fail_root = root.join("fail_case");
        let f_stage = fail_root.join("staging");
        let f_target = fail_root.join("target");
        let f_backup = fail_root.join("backup");
        fs::create_dir_all(&f_stage).unwrap();
        fs::create_dir_all(&f_target).unwrap();
        fs::create_dir_all(f_target.join("zzz_blocker")).unwrap(); // collides with file copy
        fs::write(f_target.join("aaa_main.bin"), b"GOOD_OLD").unwrap();
        fs::write(f_stage.join("aaa_main.bin"), b"BAD_NEW").unwrap();
        fs::write(f_stage.join("zzz_blocker"), b"FILE_OVER_DIR").unwrap();
        assert!(swap_portable_files_with_rollback(&f_stage, &f_target, &f_backup).is_err());
        assert_eq!(
            fs::read_to_string(f_target.join("aaa_main.bin")).unwrap(),
            "GOOD_OLD",
            "replaced file must roll back cleanly on failure"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
