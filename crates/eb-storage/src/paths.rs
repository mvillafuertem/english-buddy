//! Where data lives, and private directories and files.
//!
//! On Unix the data directory is 0700 and every file in it 0600 (SECURITY).
//! Other platforms rely on the per-user location's default ACLs.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::StorageError;

const APP_DIR: &str = "english-buddy";

/// Resolves the data directory from the real environment; see
/// [`resolve_data_dir`]. Does not create it.
pub fn data_dir() -> Result<PathBuf, StorageError> {
    resolve_data_dir(&|k| std::env::var(k).ok(), cfg!(target_os = "macos"))
        .ok_or(StorageError::NoDataDir)
}

/// Resolution order:
/// 1. `EB_DATA_DIR`, as given;
/// 2. `$XDG_DATA_HOME/english-buddy` (only when absolute, as the XDG spec requires);
/// 3. on macOS, `~/Library/Application Support/english-buddy`;
/// 4. otherwise `~/.local/share/english-buddy`.
///
/// Empty variables count as unset. Returns `None` when nothing applies.
pub fn resolve_data_dir(env: &dyn Fn(&str) -> Option<String>, is_macos: bool) -> Option<PathBuf> {
    let var = |k: &str| env(k).filter(|v| !v.trim().is_empty());
    if let Some(dir) = var("EB_DATA_DIR") {
        return Some(PathBuf::from(dir));
    }
    if let Some(xdg) = var("XDG_DATA_HOME").map(PathBuf::from)
        && xdg.is_absolute()
    {
        return Some(xdg.join(APP_DIR));
    }
    let home = PathBuf::from(var("HOME")?);
    Some(if is_macos {
        home.join("Library")
            .join("Application Support")
            .join(APP_DIR)
    } else {
        home.join(".local").join("share").join(APP_DIR)
    })
}

/// Creates `dir` (and missing parents) and makes it private: 0700 on Unix,
/// tightening an existing directory's permissions too.
pub fn ensure_private_dir(dir: &Path) -> Result<(), StorageError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    fs::create_dir_all(dir)?;
    Ok(())
}

/// Makes an existing file readable and writable by its owner only (Unix).
pub(crate) fn make_private(path: &Path) -> Result<(), StorageError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Opens `path` for writing, creating it 0600 and truncating it.
pub(crate) fn create_private(path: &Path) -> Result<File, StorageError> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    // `mode` only applies on creation; a leftover file keeps its permissions.
    make_private(path)?;
    Ok(file)
}

/// Writes `bytes` to `path` atomically: a 0600 temporary sibling is written
/// and synced, then renamed over `path`.
///
/// Several `ebuddy` processes may write the same file at once (one per
/// Claude Code session), so each write gets its own temporary name
/// (`<name>.<pid>.<n>.tmp`, created exclusively). With one shared name, one
/// writer truncated another's file before it was renamed, which left
/// `profile.json` empty. The last rename wins; no reader sees a partial file.
pub(crate) fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(format!(
        ".{}.{}{TMP_SUFFIX}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(tmp_name);
    let written = write_new_private(&tmp, bytes).and_then(|()| Ok(fs::rename(&tmp, path)?));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written?;
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        // Persist the rename itself.
        File::open(parent)?.sync_all()?;
    }
    Ok(())
}

/// The suffix of every temporary file [`write_private_atomic`] creates.
pub(crate) const TMP_SUFFIX: &str = ".tmp";

/// Creates `path` (which must not exist) 0600, writes `bytes` and syncs.
fn write_new_private(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn resolution_order() {
        // g i v e n
        let all = env(&[
            ("EB_DATA_DIR", "/custom"),
            ("XDG_DATA_HOME", "/xdg"),
            ("HOME", "/home/u"),
        ]);
        let xdg = env(&[("XDG_DATA_HOME", "/xdg"), ("HOME", "/home/u")]);
        let relative_xdg = env(&[("XDG_DATA_HOME", "rel"), ("HOME", "/home/u")]);
        let home = env(&[("HOME", "/home/u"), ("EB_DATA_DIR", "")]);
        let nothing = env(&[]);
        // w h e n
        let got = [
            resolve_data_dir(&all, true),
            resolve_data_dir(&xdg, true),
            resolve_data_dir(&relative_xdg, false),
            resolve_data_dir(&home, true),
            resolve_data_dir(&home, false),
            resolve_data_dir(&nothing, false),
        ];
        // t h e n
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(
            got,
            [
                p("/custom"),
                p("/xdg/english-buddy"),
                p("/home/u/.local/share/english-buddy"),
                p("/home/u/Library/Application Support/english-buddy"),
                p("/home/u/.local/share/english-buddy"),
                None,
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn private_dir_is_created_and_tightened() {
        use std::os::unix::fs::PermissionsExt;
        // g i v e n
        let root = tempfile::tempdir().unwrap();
        let fresh = root.path().join("a").join("b");
        let loose = root.path().join("loose");
        fs::create_dir(&loose).unwrap();
        fs::set_permissions(&loose, fs::Permissions::from_mode(0o755)).unwrap();
        // w h e n
        ensure_private_dir(&fresh).unwrap();
        ensure_private_dir(&loose).unwrap();
        // t h e n
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&fresh), 0o700);
        assert_eq!(mode(&loose), 0o700);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_is_private_and_leaves_no_temp_file() {
        use std::os::unix::fs::PermissionsExt;
        // g i v e n
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("x.json");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        // w h e n
        write_private_atomic(&path, b"new").unwrap();
        // t h e n
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::read_dir(root.path()).unwrap().count(),
            1,
            "no temporary file left"
        );
    }

    #[test]
    fn concurrent_atomic_writes_never_leave_a_partial_file() {
        // g i v e n
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("profile.json");
        let bodies: Vec<Vec<u8>> = (0..8)
            .map(|t| format!("{{\"writer\":{t}}}").repeat(200).into_bytes())
            .collect();
        // w h e n
        std::thread::scope(|scope| {
            for body in &bodies {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..25 {
                        write_private_atomic(path, body).unwrap();
                    }
                });
            }
        });
        // t h e n
        let last = fs::read(&path).unwrap();
        assert!(bodies.contains(&last), "the file holds one whole write");
        assert_eq!(
            fs::read_dir(root.path()).unwrap().count(),
            1,
            "no temporary file left"
        );
    }
}
