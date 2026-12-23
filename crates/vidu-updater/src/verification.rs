//! Cryptographic authenticity & integrity checks (Ed25519 + streaming SHA-256).
//!
//! Signature verification is NEVER bypassed: if the embedded Ed25519 public key
//! is missing or invalid, verification fails cleanly with `PublicKeyNotConfigured`.

use crate::UpdaterError;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Base64-encoded 32-byte Ed25519 public key baked in at compile time via
/// `VIDU_UPDATER_PUBLIC_KEY`. Leave empty when unconfigured — verification will
/// strictly refuse unverified manifests until the real key is configured.
pub const EMBEDDED_PUBLIC_KEY_B64: &str = match option_env!("VIDU_UPDATER_PUBLIC_KEY") {
    Some(v) => v,
    None => "",
};

/// Returns the configured 32-byte Ed25519 public key, or an explicit error if unset.
pub fn embedded_public_key_bytes() -> Result<[u8; 32], UpdaterError> {
    let trimmed = EMBEDDED_PUBLIC_KEY_B64.trim();
    if trimmed.is_empty() {
        return Err(UpdaterError::PublicKeyNotConfigured);
    }
    decode_fixed_32(trimmed)
}

pub fn decode_fixed_32(b64_or_hex: &str) -> Result<[u8; 32], UpdaterError> {
    let raw = decode_b64_or_hex(b64_or_hex)?;
    raw.try_into()
        .map_err(|_| UpdaterError::InvalidSignature("expected 32-byte Ed25519 public key".into()))
}

pub fn decode_b64_or_hex(input: &str) -> Result<Vec<u8>, UpdaterError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(UpdaterError::InvalidSignature("empty signature or key".into()));
    }
    // Accept hex strictly when length is even and all chars are ASCII hex digits.
    if s.len() % 2 == 0 && (s.len() == 64 || s.len() == 128) && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut out = Vec::with_capacity(s.len() / 2);
        let bytes = s.as_bytes();
        for pair in bytes.chunks_exact(2) {
            let hi = hex_nibble(pair[0])?;
            let lo = hex_nibble(pair[1])?;
            out.push((hi << 4) | lo);
        }
        return Ok(out);
    }
    BASE64_STD
        .decode(s)
        .map_err(|e| UpdaterError::InvalidSignature(format!("base64 decode failed: {e}")))
}

fn hex_nibble(b: u8) -> Result<u8, UpdaterError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(UpdaterError::InvalidSignature("invalid hex character".into())),
    }
}

/// Verifies `manifest_bytes` against `sig_text` using the embedded Ed25519 public key.
pub fn verify_manifest_with_embedded_key(
    manifest_bytes: &[u8],
    sig_text: &str,
) -> Result<(), UpdaterError> {
    let key = embedded_public_key_bytes()?;
    verify_manifest_ed25519(manifest_bytes, sig_text, &key)
}

/// Verifies `manifest_bytes` against `sig_text` (base64 or hex 64-byte signature) using `public_key`.
pub fn verify_manifest_ed25519(
    manifest_bytes: &[u8],
    sig_text: &str,
    public_key: &[u8; 32],
) -> Result<(), UpdaterError> {
    let verifying_key = VerifyingKey::from_bytes(public_key)
        .map_err(|e| UpdaterError::InvalidSignature(format!("invalid public key: {e}")))?;
    let sig_raw = decode_b64_or_hex(sig_text)?;
    let sig_arr: [u8; 64] = sig_raw
        .try_into()
        .map_err(|_| UpdaterError::InvalidSignature("expected 64-byte Ed25519 signature".into()))?;
    let signature = Signature::from_bytes(&sig_arr);
    verifying_key
        .verify(manifest_bytes, &signature)
        .map_err(|_| UpdaterError::InvalidSignature("Ed25519 signature mismatch".into()))
}

/// Computes SHA-256 of a file using a small 64 KiB streaming buffer (low RAM).
pub fn sha256_file_hex(path: &Path) -> Result<String, UpdaterError> {
    let mut file = File::open(path).map_err(|e| UpdaterError::Io(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| UpdaterError::Io(e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(bytes_to_lower_hex(&hasher.finalize()))
}

/// Verifies a file's SHA-256 digest (and exact size when `expected_size > 0`) in constant time.
pub fn verify_file_integrity(
    path: &Path,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<(), UpdaterError> {
    if expected_size > 0 {
        let actual_size = std::fs::metadata(path)
            .map_err(|e| UpdaterError::Io(e.to_string()))?
            .len();
        if actual_size != expected_size {
            return Err(UpdaterError::HashMismatch {
                expected: format!("{expected_size} bytes"),
                actual: format!("{actual_size} bytes"),
            });
        }
    }
    let actual = sha256_file_hex(path)?;
    let expected = expected_sha256.trim().to_ascii_lowercase();
    if !constant_time_eq(actual.as_bytes(), expected.as_bytes()) {
        return Err(UpdaterError::HashMismatch { expected, actual });
    }
    Ok(())
}

pub fn bytes_to_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn ed25519_accepts_valid_and_rejects_tampered_or_wrong_key() {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let other_sk = SigningKey::from_bytes(&[9u8; 32]);
        let pk = sk.verifying_key().to_bytes();
        let other_pk = other_sk.verifying_key().to_bytes();

        let payload = br#"{"version":"0.3.1","published_at":"2026-12-23","assets":[]}"#;
        let sig = sk.sign(payload);
        let sig_b64 = BASE64_STD.encode(sig.to_bytes());
        let sig_hex = bytes_to_lower_hex(&sig.to_bytes());

        assert!(verify_manifest_ed25519(payload, &sig_b64, &pk).is_ok());
        assert!(verify_manifest_ed25519(payload, &sig_hex, &pk).is_ok());

        let tampered = br#"{"version":"0.9.9","published_at":"2026-12-23","assets":[]}"#;
        assert!(verify_manifest_ed25519(tampered, &sig_b64, &pk).is_err());
        assert!(verify_manifest_ed25519(payload, &sig_b64, &other_pk).is_err());
        assert!(verify_manifest_ed25519(payload, "not-valid-sig", &pk).is_err());
    }

    #[test]
    fn sha256_detects_corrupted_file() {
        let p = std::env::temp_dir().join(format!("vidu_sha_test_{}.bin", std::process::id()));
        std::fs::write(&p, b"hello vidu updater").unwrap();
        let expected = sha256_file_hex(&p).unwrap();
        assert!(verify_file_integrity(&p, &expected, 18).is_ok());
        assert!(verify_file_integrity(&p, &expected, 99).is_err());
        std::fs::write(&p, b"corrupted payload!").unwrap();
        assert!(verify_file_integrity(&p, &expected, 18).is_err());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn missing_embedded_key_fails_closed() {
        if EMBEDDED_PUBLIC_KEY_B64.trim().is_empty() {
            assert!(matches!(
                verify_manifest_with_embedded_key(b"{}", "AA=="),
                Err(UpdaterError::PublicKeyNotConfigured)
            ));
        }
    }
}
