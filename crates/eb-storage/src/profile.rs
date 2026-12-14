//! The profile file, `profile.json` in the data directory.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use eb_domain::Profile;

use crate::error::StorageError;
use crate::paths::{ensure_private_dir, write_private_atomic};

pub const PROFILE_FILE: &str = "profile.json";

/// Loads the profile. `Ok(None)` when there is none yet.
///
/// A file that does not parse or validate is reported as
/// [`StorageError::Corrupt`] and left untouched, so it is never overwritten
/// silently.
pub fn load_profile(dir: &Path) -> Result<Option<Profile>, StorageError> {
    let bytes = match fs::read(dir.join(PROFILE_FILE)) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let profile: Profile = serde_json::from_slice(&bytes).map_err(|e| StorageError::Corrupt {
        what: PROFILE_FILE.to_owned(),
        detail: format!("{e}; fix or move the file aside to start again"),
    })?;
    profile.validate().map_err(|errors| StorageError::Corrupt {
        what: PROFILE_FILE.to_owned(),
        detail: errors.join("; "),
    })?;
    Ok(Some(profile))
}

/// Validates and saves the profile atomically (a unique 0600 temporary file,
/// then renamed). An invalid profile is rejected and the file left as it was.
pub fn save_profile(dir: &Path, profile: &Profile) -> Result<(), StorageError> {
    profile.validate().map_err(StorageError::InvalidProfile)?;
    let json =
        serde_json::to_vec_pretty(profile).map_err(|e| StorageError::encode("profile", &e))?;
    ensure_private_dir(dir)?;
    write_private_atomic(&dir.join(PROFILE_FILE), &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eb_domain::tag;

    #[test]
    fn missing_profile_is_none() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        // w h e n
        let loaded = load_profile(dir.path()).unwrap();
        // t h e n
        assert_eq!(loaded, None);
    }

    #[test]
    fn round_trip_is_atomic_and_private() {
        // g i v e n
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("data");
        let mut profile = Profile::starter();
        profile.languages.writing_target = tag("fr-FR");
        // w h e n
        save_profile(&dir, &profile).unwrap();
        let loaded = load_profile(&dir).unwrap();
        // t h e n
        assert_eq!(loaded, Some(profile));
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "no temporary file left"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir.join(PROFILE_FILE)), 0o600);
            assert_eq!(mode(&dir), 0o700);
        }
    }

    #[test]
    fn corrupt_profile_is_reported_and_kept() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PROFILE_FILE);
        fs::write(&path, b"{ not json").unwrap();
        // w h e n
        let result = load_profile(dir.path());
        // t h e n
        assert!(
            matches!(&result, Err(StorageError::Corrupt { what, .. }) if what == PROFILE_FILE),
            "{result:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"{ not json");
    }

    #[test]
    fn invalid_profile_is_not_saved() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        let good = Profile::starter();
        save_profile(dir.path(), &good).unwrap();
        let mut bad = Profile::starter();
        bad.active_context = Some("missing".into());
        // w h e n
        let result = save_profile(dir.path(), &bad);
        // t h e n
        assert!(matches!(result, Err(StorageError::InvalidProfile(_))));
        assert_eq!(load_profile(dir.path()).unwrap(), Some(good));
    }
}
