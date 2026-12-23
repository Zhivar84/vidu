//! Strict Semantic Versioning parsing and comparison for Vidu updates.

use crate::UpdaterError;
use semver::Version;

/// Parses a version string with an optional leading `'v'` or `'V'`.
pub fn parse_version(raw: &str) -> Result<Version, UpdaterError> {
    let trimmed = raw.trim();
    let cleaned = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    Version::parse(cleaned)
        .map_err(|e| UpdaterError::InvalidVersion(format!("'{raw}': {e}")))
}

/// Returns `true` strictly when `candidate` is a stable release newer than `current`.
/// Pre-release versions (e.g. `0.4.0-beta.1`), equal versions, and downgrades return `false`.
pub fn is_newer_stable(current: &str, candidate: &str) -> Result<bool, UpdaterError> {
    let cur = parse_version(current)?;
    let cand = parse_version(candidate)?;
    if !cand.pre.is_empty() {
        return Ok(false);
    }
    Ok(cand > cur)
}

/// Validates that `candidate` is strictly newer than `current`, returning an error on downgrade.
pub fn ensure_upgrade(current: &str, candidate: &str) -> Result<Version, UpdaterError> {
    let cur = parse_version(current)?;
    let cand = parse_version(candidate)?;
    if !cand.pre.is_empty() {
        return Err(UpdaterError::PreReleaseRejected(candidate.to_string()));
    }
    if cand < cur {
        return Err(UpdaterError::DowngradeRejected {
            current: cur.to_string(),
            candidate: cand.to_string(),
        });
    }
    if cand == cur {
        return Err(UpdaterError::AlreadyUpToDate(cur.to_string()));
    }
    Ok(cand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_and_rejects_downgrade_or_prerelease() {
        assert!(is_newer_stable("0.3.0", "v0.3.1").unwrap());
        assert!(is_newer_stable("0.3.0", "0.10.0").unwrap());
        assert!(!is_newer_stable("0.3.0", "0.3.0").unwrap());
        assert!(!is_newer_stable("0.3.1", "0.3.0").unwrap());
        assert!(!is_newer_stable("0.3.0", "0.4.0-rc.1").unwrap());

        assert!(matches!(
            ensure_upgrade("0.3.1", "0.3.0"),
            Err(UpdaterError::DowngradeRejected { .. })
        ));
        assert!(matches!(
            ensure_upgrade("0.3.0", "0.4.0-alpha.1"),
            Err(UpdaterError::PreReleaseRejected(_))
        ));
        assert!(matches!(
            ensure_upgrade("0.3.0", "0.3.0"),
            Err(UpdaterError::AlreadyUpToDate(_))
        ));
    }
}
