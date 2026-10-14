//! Reading and writing `tessera.toml` safely.
//!
//! * [`read`] returns the text together with a [`Fingerprint`] (existence, length and a hash of
//!   the content) that identifies the version the editor is based on.
//! * [`save`] refuses to write when the file on disk no longer has the expected fingerprint
//!   (someone else changed it), writes the new text to a temporary file in the same directory,
//!   flushes it to disk, copies the previous version to `tessera.toml.bak` and finally renames
//!   the temporary file over the original. Readers (the daemon's file watcher) therefore see
//!   either the old or the new file, never a partial one, and the file never disappears.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Configuration files larger than this are refused (same limit as the loader).
pub const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;

const BOM: &str = "\u{feff}";

/// Identifies one version of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fingerprint {
    /// The file exists.
    pub exists: bool,
    /// Size in bytes.
    pub len: u64,
    /// FNV-1a hash of the content.
    pub hash: u64,
}

impl Fingerprint {
    /// The fingerprint of raw file content.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self { exists: true, len: bytes.len() as u64, hash: fnv1a(bytes) }
    }

    /// The fingerprint of a missing file.
    #[must_use]
    pub const fn missing() -> Self {
        Self { exists: false, len: 0, hash: 0 }
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The content of the configuration file at one point in time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskState {
    /// The file.
    pub path: PathBuf,
    /// Text without a byte order mark (empty if the file does not exist).
    pub text: String,
    /// The file started with a UTF-8 byte order mark (kept when saving).
    pub bom: bool,
    /// Identifies this version.
    pub fingerprint: Fingerprint,
}

impl DiskState {
    /// Whether the file exists.
    #[must_use]
    pub const fn exists(&self) -> bool {
        self.fingerprint.exists
    }
}

/// Errors of [`read`] and [`save`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StorageError {
    /// The file changed since it was loaded; nothing was written.
    #[error("{} was changed by another program since it was loaded", .0.path.display())]
    Conflict(Box<DiskState>),
    /// The file is too large.
    #[error("{0} is larger than 4 MiB")]
    TooLarge(String),
    /// The file is not text in a supported encoding.
    #[error("{0}")]
    NotUtf8(String),
    /// The loader would refuse the new content (nothing was written).
    #[error("the configuration would not load:\n{}", .0.join("\n"))]
    Invalid(Vec<String>),
    /// Reading or writing failed.
    #[error("{0}")]
    Io(String),
}

fn io_err(action: &str, path: &Path, e: &io::Error) -> StorageError {
    StorageError::Io(format!("cannot {action} {}: {e}", path.display()))
}

/// Reads the file. A missing file is not an error (its state says so).
pub fn read(path: &Path) -> Result<DiskState, StorageError> {
    match fs::metadata(path) {
        Ok(m) if m.len() > MAX_FILE_SIZE => return Err(StorageError::TooLarge(path.display().to_string())),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(DiskState {
                path: path.to_path_buf(),
                text: String::new(),
                bom: false,
                fingerprint: Fingerprint::missing(),
            });
        }
        Err(e) => return Err(io_err("read", path, &e)),
    }
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(DiskState {
                path: path.to_path_buf(),
                text: String::new(),
                bom: false,
                fingerprint: Fingerprint::missing(),
            });
        }
        Err(e) => return Err(io_err("read", path, &e)),
    };
    let fingerprint = Fingerprint::of(&bytes);
    // Any byte order mark (UTF-8 or UTF-16) is kept as a UTF-8 byte order mark when saving;
    // UTF-16 files are written back as UTF-8, which the loader reads as well.
    let bom = bytes.starts_with(BOM.as_bytes()) || bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    let text = crate::backend::config::decode_text(&bytes)
        .map_err(|e| StorageError::NotUtf8(format!("{}: {e}", path.display())))?;
    Ok(DiskState { path: path.to_path_buf(), text, bom, fingerprint })
}

/// The backup file of a configuration file (`tessera.toml.bak`).
#[must_use]
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

fn temp_path(path: &Path, purpose: &str) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{purpose}-{}", std::process::id()))
}

/// Renames with a few retries: on Windows a virus scanner or indexer may briefly hold the
/// target open.
fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempt = 0;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if attempt < 10 && e.kind() == io::ErrorKind::PermissionDenied => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e),
        }
    }
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Writes `text` atomically if the file still has the `expected` fingerprint. The previous
/// version is kept as [`backup_path`]. Returns the new state of the file.
pub fn save(path: &Path, text: &str, bom: bool, expected: &Fingerprint) -> Result<DiskState, StorageError> {
    let current = read(path)?;
    if current.fingerprint != *expected {
        return Err(StorageError::Conflict(Box::new(current)));
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| io_err("create", dir, &e))?;
    }
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if bom {
        bytes.extend_from_slice(BOM.as_bytes());
    }
    bytes.extend_from_slice(text.as_bytes());

    let tmp = temp_path(path, "new");
    if let Err(e) = write_synced(&tmp, &bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(io_err("write", &tmp, &e));
    }
    if current.exists() {
        // Copy (not rename) so the configuration file exists during the whole operation.
        let backup = backup_path(path);
        let backup_tmp = temp_path(path, "bak");
        let copied = fs::copy(path, &backup_tmp).and_then(|_| rename_with_retry(&backup_tmp, &backup));
        if let Err(e) = copied {
            let _ = fs::remove_file(&backup_tmp);
            let _ = fs::remove_file(&tmp);
            return Err(io_err("back up", path, &e));
        }
    }
    if let Err(e) = rename_with_retry(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(io_err("replace", path, &e));
    }
    let written = read(path)?;
    if written.fingerprint != Fingerprint::of(&bytes) {
        return Err(StorageError::Io(format!("{} changed again while it was being saved", path.display())));
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tessera-settings-storage-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_file() {
        let d = dir("missing");
        let s = read(&d.join("tessera.toml")).unwrap();
        assert!(!s.exists());
        assert_eq!(s.text, "");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn save_creates_backup_and_detects_conflicts() {
        let d = dir("save");
        let path = d.join("sub").join("tessera.toml");
        // Creating a new file (and its directory).
        let first = save(&path, "a = 1\n", false, &Fingerprint::missing()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a = 1\n");
        assert!(!backup_path(&path).exists(), "nothing to back up yet");
        // Normal save: the previous version becomes the backup.
        let second = save(&path, "a = 2\n", false, &first.fingerprint).unwrap();
        assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), "a = 1\n");
        assert_eq!(second.text, "a = 2\n");
        // Saving with an outdated fingerprint is refused and reports the current content.
        let err = save(&path, "a = 3\n", false, &first.fingerprint).unwrap_err();
        let StorageError::Conflict(current) = err else { panic!("{err:?}") };
        assert_eq!(current.text, "a = 2\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), "a = 2\n");
        // Saving over a file that appeared meanwhile is refused too.
        let other = d.join("other.toml");
        fs::write(&other, "x = 1").unwrap();
        assert!(matches!(save(&other, "", false, &Fingerprint::missing()), Err(StorageError::Conflict(_))));
        // No temporary files are left behind.
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn bom_is_kept() {
        let d = dir("bom");
        let path = d.join("tessera.toml");
        fs::write(&path, "\u{feff}a = 1\n").unwrap();
        let s = read(&path).unwrap();
        assert!(s.bom);
        assert_eq!(s.text, "a = 1\n");
        save(&path, "a = 2\n", s.bom, &s.fingerprint).unwrap();
        assert_eq!(fs::read(&path).unwrap(), "\u{feff}a = 2\n".as_bytes());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn utf16_files_are_read() {
        let d = dir("utf16");
        let path = d.join("tessera.toml");
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend("a = 1\n".encode_utf16().flat_map(u16::to_le_bytes));
        fs::write(&path, &bytes).unwrap();
        let s = read(&path).unwrap();
        assert_eq!(s.text, "a = 1\n");
        assert!(s.bom);
        fs::write(&path, [0xC3, 0x28]).unwrap();
        assert!(matches!(read(&path), Err(StorageError::NotUtf8(_))));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn fingerprints() {
        assert_eq!(Fingerprint::of(b"abc"), Fingerprint::of(b"abc"));
        assert_ne!(Fingerprint::of(b"abc"), Fingerprint::of(b"abd"));
        assert_ne!(Fingerprint::of(b""), Fingerprint::missing());
        assert_eq!(backup_path(Path::new("/x/tessera.toml")), PathBuf::from("/x/tessera.toml.bak"));
    }
}
