//! Persistence of the session (window arrangement) and of quick-save layout states.
//!
//! Files are written atomically (temporary file, flush, rename) so that a crash or power loss
//! while saving never leaves a truncated file behind.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Upper bound for files read back (a corrupted or foreign file must not exhaust memory).
const MAX_FILE_SIZE: u64 = 32 * 1024 * 1024;

/// Serializes `value` as JSON and atomically replaces `path`.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let data = serde_json::to_vec(value).map_err(io::Error::other)?;
    let tmp = temp_path(path);
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&data)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Reads a JSON file written by [`save_json`]. A missing file is `Ok(None)`.
pub fn load_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if meta.len() > MAX_FILE_SIZE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{} is too large", path.display())));
    }
    let data = fs::read(path)?;
    serde_json::from_slice(&data).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tessera-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn roundtrip_and_missing() {
        let d = dir("roundtrip");
        let path = d.join("nested").join("session.json");
        assert!(load_json::<BTreeMap<String, u32>>(&path).unwrap().is_none());
        let mut v = BTreeMap::new();
        v.insert("a".to_owned(), 1u32);
        save_json(&path, &v).unwrap();
        assert_eq!(load_json::<BTreeMap<String, u32>>(&path).unwrap(), Some(v));
        assert!(!temp_path(&path).exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn corrupt_files_are_errors_not_panics() {
        let d = dir("corrupt");
        fs::create_dir_all(&d).unwrap();
        let path = d.join("session.json");
        fs::write(&path, b"{\"a\": tru").unwrap();
        let err = load_json::<BTreeMap<String, bool>>(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        fs::remove_dir_all(d).unwrap();
    }
}
