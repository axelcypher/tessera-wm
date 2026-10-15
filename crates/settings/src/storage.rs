//! Reading and writing `tessera.toml` safely.
//!
//! * [`read`] returns the text together with a [`Fingerprint`] (existence, length and a hash of
//!   the content) that identifies the version the editor is based on.
//! * [`save`] refuses to write when the file on disk no longer has the expected fingerprint
//!   (someone else changed it) and writes nothing when the content would not change. Otherwise
//!   it keeps the previous version as a backup ([`backup_paths`]: the last
//!   [`BACKUP_GENERATIONS`] versions) and writes the new text:
//!   * normally to a temporary file next to the file, flushed to disk and renamed over the
//!     file. Readers (the daemon's file watcher) see either the old or the new file, never a
//!     partial one, and the file never disappears;
//!   * a symbolic link (e.g. into a dotfiles repository) is followed: the file it points to is
//!     replaced the same way (the temporary file is created next to it) and the link stays;
//!   * a file with several hard links, or one in a folder where no temporary file can be
//!     created (reachable through a symbolic link: the backups are written next to the link), is
//!     rewritten in place (a rename would detach it from its other names): the new content is
//!     written over the old one and flushed to disk. This is not atomic; the backup was written
//!     before, and if writing fails the previous content is written back.
//!
//! The backup is written first, through a temporary file next to `path`. In a folder without
//! write permission it cannot be written, so the save fails and the file stays as it was.
//!
//! On Unix the permissions of the file are kept. On Windows the replaced file gets the
//! permissions its folder passes on to new files (a custom access list set on the file itself
//! is not copied).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Configuration files larger than this are refused (same limit as the loader).
pub const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;

/// Number of previous versions kept as backups.
pub const BACKUP_GENERATIONS: usize = 5;

/// How many symbolic links are followed at most (protection against link loops).
const MAX_LINKS: usize = 32;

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

/// The raw content of the file (following symbolic links); `None` if it does not exist.
fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, StorageError> {
    match fs::metadata(path) {
        Ok(m) if m.len() > MAX_FILE_SIZE => return Err(StorageError::TooLarge(path.display().to_string())),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_err("read", path, &e)),
    }
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err("read", path, &e)),
    }
}

fn decode(path: &Path, bytes: Option<&[u8]>) -> Result<DiskState, StorageError> {
    let Some(bytes) = bytes else {
        return Ok(DiskState {
            path: path.to_path_buf(),
            text: String::new(),
            bom: false,
            fingerprint: Fingerprint::missing(),
        });
    };
    let fingerprint = Fingerprint::of(bytes);
    // Any byte order mark (UTF-8 or UTF-16) is kept as a UTF-8 byte order mark when saving;
    // UTF-16 files are written back as UTF-8, which the loader reads as well.
    let bom = bytes.starts_with(BOM.as_bytes()) || bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    let text = crate::backend::config::decode_text(bytes)
        .map_err(|e| StorageError::NotUtf8(format!("{}: {e}", path.display())))?;
    Ok(DiskState { path: path.to_path_buf(), text, bom, fingerprint })
}

/// Reads the file. A missing file is not an error (its state says so).
pub fn read(path: &Path) -> Result<DiskState, StorageError> {
    decode(path, read_bytes(path)?.as_deref())
}

/// The newest backup of a configuration file (`tessera.toml.bak`).
#[must_use]
pub fn backup_path(path: &Path) -> PathBuf {
    backup_generation(path, 0)
}

/// All backups of a configuration file, newest first: `tessera.toml.bak`, then
/// `tessera.toml.bak.1` up to `tessera.toml.bak.4`.
#[must_use]
pub fn backup_paths(path: &Path) -> Vec<PathBuf> {
    (0..BACKUP_GENERATIONS).map(|n| backup_generation(path, n)).collect()
}

fn backup_generation(path: &Path, n: usize) -> PathBuf {
    let mut name = path.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
    name.push(".bak");
    if n > 0 {
        name.push(format!(".{n}"));
    }
    path.with_file_name(name)
}

fn temp_path(path: &Path, purpose: &str) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{purpose}-{}", std::process::id()))
}

/// The file a path refers to: symbolic links are followed (also when the file they point to
/// does not exist yet). Relative link targets are relative to the folder of the link.
fn resolve_links(path: &Path) -> Result<PathBuf, StorageError> {
    let mut current = path.to_path_buf();
    for _ in 0..MAX_LINKS {
        match fs::symlink_metadata(&current) {
            Ok(m) if m.file_type().is_symlink() => {
                let target = fs::read_link(&current).map_err(|e| io_err("follow the link", &current, &e))?;
                current = match current.parent() {
                    Some(dir) if target.is_relative() => dir.join(target),
                    _ => target,
                };
            }
            _ => return Ok(current),
        }
    }
    Err(StorageError::Io(format!("{}: too many levels of symbolic links", path.display())))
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

/// Gives `copy` the permissions of `original` on Unix (e.g. a file only its owner may read). On
/// Windows new files get the permissions of their folder.
fn keep_permissions(original: &Path, copy: &Path) {
    #[cfg(unix)]
    if let Ok(meta) = fs::metadata(original) {
        let _ = fs::set_permissions(copy, meta.permissions());
    }
    #[cfg(not(unix))]
    let _ = (original, copy);
}

/// Writes `bytes` over the content of the existing file `target` (keeping the file itself, so
/// all its hard links see the new content) and flushes it to disk.
fn overwrite(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::OpenOptions::new().write(true).open(target)?;
    f.write_all(bytes)?;
    f.set_len(bytes.len() as u64)?;
    f.sync_all()
}

/// Keeps `previous` (the current content of the file) as the newest backup next to `path`;
/// the older backups move one generation down and the oldest is dropped.
fn write_backup(path: &Path, previous: &[u8]) -> Result<(), StorageError> {
    let backups = backup_paths(path);
    for n in (1..backups.len()).rev() {
        if backups[n - 1].exists()
            && let Err(e) = rename_with_retry(&backups[n - 1], &backups[n])
        {
            // Older generations are a convenience; the newest backup below is what counts.
            tracing::warn!("cannot keep {} as {}: {e}", backups[n - 1].display(), backups[n].display());
        }
    }
    let tmp = temp_path(path, "bak");
    let written = write_synced(&tmp, previous).and_then(|()| {
        keep_permissions(path, &tmp);
        rename_with_retry(&tmp, &backups[0])
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(io_err("back up", path, &e));
    }
    Ok(())
}

/// Replaces the content of `target` atomically: a temporary file next to it, renamed over it.
/// Returns `Ok(false)` if no temporary file can be created there (the caller writes in place).
fn replace_atomically(target: &Path, bytes: &[u8]) -> Result<bool, StorageError> {
    let tmp = temp_path(target, "new");
    if let Err(e) = write_synced(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        if e.kind() == io::ErrorKind::PermissionDenied && target.exists() {
            return Ok(false);
        }
        return Err(io_err("write", &tmp, &e));
    }
    keep_permissions(target, &tmp);
    if let Err(e) = rename_with_retry(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(io_err("replace", target, &e));
    }
    Ok(true)
}

/// Writes `text` if the file still has the `expected` fingerprint and returns the new state of
/// the file. Nothing is written when the file already has this content. The previous version
/// is kept as [`backup_path`] (older ones as [`backup_paths`]). See the module documentation for
/// symbolic and hard links.
pub fn save(path: &Path, text: &str, bom: bool, expected: &Fingerprint) -> Result<DiskState, StorageError> {
    let previous = read_bytes(path)?;
    let current = decode(path, previous.as_deref())?;
    if current.fingerprint != *expected {
        return Err(StorageError::Conflict(Box::new(current)));
    }
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if bom {
        bytes.extend_from_slice(BOM.as_bytes());
    }
    bytes.extend_from_slice(text.as_bytes());
    if previous.as_deref() == Some(bytes.as_slice()) {
        return Ok(current);
    }
    let target = resolve_links(path)?;
    if let Some(dir) = target.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| io_err("create", dir, &e))?;
    }
    if let Some(previous) = &previous {
        write_backup(path, previous)?;
    }
    let shared = previous.is_some() && crate::platform::link_count(&target).is_some_and(|n| n > 1);
    let replaced = !shared && replace_atomically(&target, &bytes)?;
    if !replaced && let Err(e) = overwrite(&target, &bytes) {
        let restored = previous.as_deref().is_some_and(|p| overwrite(&target, p).is_ok());
        let note = if restored { "the previous content was written back" } else { "see the backup" };
        return Err(StorageError::Io(format!("cannot write {}: {e} ({note})", target.display())));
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
    fn unchanged_content_is_not_written() {
        let d = dir("noop");
        let path = d.join("tessera.toml");
        fs::write(&path, "a = 1\n").unwrap();
        let s = read(&path).unwrap();
        let again = save(&path, "a = 1\n", false, &s.fingerprint).unwrap();
        assert_eq!(again, s);
        assert!(!backup_path(&path).exists(), "no backup for a save without changes");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn several_backup_generations() {
        let d = dir("generations");
        let path = d.join("tessera.toml");
        let mut state = save(&path, "v = 0\n", false, &Fingerprint::missing()).unwrap();
        for v in 1..=7 {
            state = save(&path, &format!("v = {v}\n"), false, &state.fingerprint).unwrap();
        }
        let kept: Vec<String> = backup_paths(&path).iter().map(|p| fs::read_to_string(p).unwrap()).collect();
        assert_eq!(kept, ["v = 6\n", "v = 5\n", "v = 4\n", "v = 3\n", "v = 2\n"], "newest first");
        assert_eq!(backup_paths(&path)[1], d.join("tessera.toml.bak.1"));
        assert!(!d.join(format!("tessera.toml.bak.{BACKUP_GENERATIONS}")).exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_followed() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("symlink");
        let repo = d.join("dotfiles");
        fs::create_dir_all(&repo).unwrap();
        let target = repo.join("tessera.toml");
        fs::write(&target, "a = 1\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let link = d.join("tessera.toml");
        // A relative link, like `ln -s dotfiles/tessera.toml`.
        std::os::unix::fs::symlink("dotfiles/tessera.toml", &link).unwrap();
        let s = read(&link).unwrap();
        let saved = save(&link, "a = 2\n", false, &s.fingerprint).unwrap();
        assert_eq!(saved.path, link);
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the link stays");
        assert_eq!(fs::read_to_string(&target).unwrap(), "a = 2\n");
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600, "permissions kept");
        assert_eq!(fs::read_to_string(backup_path(&link)).unwrap(), "a = 1\n", "backup next to the link");
        assert!(!repo.join("tessera.toml.bak").exists(), "nothing else in the linked folder");
        assert_eq!(fs::read_dir(&repo).unwrap().count(), 1, "no temporary files left");
        // A link to a file that does not exist yet creates that file.
        let dangling = d.join("new.toml");
        std::os::unix::fs::symlink("dotfiles/new.toml", &dangling).unwrap();
        save(&dangling, "b = 1\n", false, &Fingerprint::missing()).unwrap();
        assert!(fs::symlink_metadata(&dangling).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(repo.join("new.toml")).unwrap(), "b = 1\n");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn hard_links_are_written_in_place() {
        let d = dir("hardlink");
        let path = d.join("tessera.toml");
        let other = d.join("other-name.toml");
        fs::write(&path, "a = 1\nlonger = \"content\"\n").unwrap();
        if fs::hard_link(&path, &other).is_err() || crate::platform::link_count(&path).is_none() {
            return; // File system without hard links (or no way to count them).
        }
        let s = read(&path).unwrap();
        save(&path, "a = 2\n", false, &s.fingerprint).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a = 2\n");
        assert_eq!(fs::read_to_string(&other).unwrap(), "a = 2\n", "the other name sees the new content");
        assert_eq!(crate::platform::link_count(&path), Some(2), "still the same file");
        assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), "a = 1\nlonger = \"content\"\n");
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
