//! Post-release smoke test using the previous version's trusted public key.
use std::{env, fs, path::PathBuf};
use vidu_updater::{github::fetch_latest_verified, verification::*, LatestManifest};

#[test]
#[ignore = "requires downloaded official packages and a trusted public key"]
fn signed_windows_packages() {
    let dir = PathBuf::from(env::var_os("VIDU_RELEASE_DIR").unwrap());
    let key = decode_fixed_32(&env::var("VIDU_UPDATER_PUBLIC_KEY").unwrap()).unwrap();
    let raw = fs::read(dir.join("latest.json")).unwrap();
    let signature = fs::read_to_string(dir.join("latest.json.sig")).unwrap();
    verify_manifest_ed25519(&raw, &signature, &key).unwrap();
    let manifest: LatestManifest = serde_json::from_slice(&raw).unwrap();
    manifest.validate_urls_and_digests().unwrap();
    for kind in ["installer", "portable"] {
        let asset = manifest.find_asset("windows", "x64", kind).unwrap();
        verify_file_integrity(&dir.join(&asset.filename), &asset.sha256, asset.size).unwrap();
    }
}

#[test]
#[ignore = "contacts GitHub after publication"]
fn previous_version_detects_release() {
    let key = decode_fixed_32(&env::var("VIDU_UPDATER_PUBLIC_KEY").unwrap()).unwrap();
    let previous = env::var("VIDU_PREVIOUS_VERSION").unwrap();
    let release = fetch_latest_verified(&previous, Some(&key))
        .unwrap()
        .unwrap();
    assert!(
        release.manifest_verified,
        "{:?}",
        release.verification_error
    );
    assert_eq!(release.version, env!("CARGO_PKG_VERSION"));
    assert!(fetch_latest_verified(&release.version, Some(&key))
        .unwrap()
        .is_none());
}
