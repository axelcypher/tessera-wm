//! File system access for package directories: resolving paths without escaping the package
//! directory and reading files with size limits.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::manifest::validate_relative_path;

/// Largest accepted manifest.
pub const MAX_MANIFEST_SIZE: u64 = 64 * 1024;
/// Largest accepted shader source.
pub const MAX_SHADER_SIZE: u64 = 1024 * 1024;
/// Largest accepted texture file.
pub const MAX_TEXTURE_SIZE: u64 = 32 * 1024 * 1024;

/// Resolves `relative` (as written in a manifest) inside `dir`.
///
/// The path is checked syntactically first (see [`validate_relative_path`]), then both paths are
/// canonicalized so that symbolic links or junctions cannot point outside the package. The
/// target must be an existing regular file.
pub fn resolve_in_package(dir: &Path, relative: &str) -> Result<PathBuf, String> {
    let normalized = validate_relative_path(relative)?;
    let root = dir.canonicalize().map_err(|e| format!("cannot access package directory {}: {e}", dir.display()))?;
    let mut candidate = root.clone();
    for part in normalized.split('/') {
        candidate.push(part);
    }
    let resolved = candidate.canonicalize().map_err(|e| format!("'{relative}' not found ({e})"))?;
    if !resolved.starts_with(&root) {
        return Err(format!("'{relative}' resolves outside the package directory"));
    }
    let meta = fs::metadata(&resolved).map_err(|e| format!("'{relative}': {e}"))?;
    if !meta.is_file() {
        return Err(format!("'{relative}' is not a file"));
    }
    Ok(resolved)
}

/// Reads at most `limit` bytes; larger files are an error (instead of being truncated).
pub fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut buf = Vec::new();
    file.take(limit + 1).read_to_end(&mut buf).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if buf.len() as u64 > limit {
        return Err(format!("{} is larger than {} KiB", path.display(), limit / 1024));
    }
    Ok(buf)
}

/// Reads a UTF-8 text file with a size limit, removing a byte order mark.
pub fn read_text(path: &Path, limit: u64) -> Result<String, String> {
    let bytes = read_limited(path, limit)?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{} is not valid UTF-8", path.display()))?;
    Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
}

/// A cheap fingerprint of a file (size and modification time) used to notice changed
/// textures during hot reload without reading them.
#[must_use]
pub fn fingerprint(path: &Path) -> u64 {
    let Ok(meta) = fs::metadata(path) else { return 0 };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    meta.len() ^ modified.rotate_left(17)
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A temporary directory removed on drop.
    #[derive(Debug)]
    pub(crate) struct TempDir(pub PathBuf);

    impl TempDir {
        pub(crate) fn new(tag: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("tessera-fx-test-{}-{tag}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }

        pub(crate) fn write(&self, rel: &str, text: &str) -> PathBuf {
            let p = self.0.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
            p
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::TempDir;
    use super::*;

    #[test]
    fn resolves_inside_package_only() {
        let tmp = TempDir::new("resolve");
        tmp.write("pkg/shader.hlsl", "x");
        tmp.write("pkg/sub/tex.png", "x");
        tmp.write("secret.hlsl", "x");
        let pkg = tmp.path().join("pkg");
        assert!(resolve_in_package(&pkg, "shader.hlsl").is_ok());
        assert!(resolve_in_package(&pkg, "sub/tex.png").is_ok());
        assert!(resolve_in_package(&pkg, "sub\\tex.png").is_ok());
        assert!(resolve_in_package(&pkg, "../secret.hlsl").is_err());
        assert!(resolve_in_package(&pkg, "missing.hlsl").unwrap_err().contains("not found"));
        assert!(resolve_in_package(&pkg, "sub").unwrap_err().contains("not a file"));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_escape() {
        let tmp = TempDir::new("symlink");
        tmp.write("pkg/ok.hlsl", "x");
        let secret = tmp.write("secret.hlsl", "x");
        let pkg = tmp.path().join("pkg");
        std::os::unix::fs::symlink(&secret, pkg.join("link.hlsl")).unwrap();
        assert!(resolve_in_package(&pkg, "link.hlsl").unwrap_err().contains("outside"));
    }

    #[test]
    fn size_limits() {
        let tmp = TempDir::new("limits");
        let p = tmp.write("big.txt", &"a".repeat(100));
        assert!(read_limited(&p, 100).is_ok());
        assert!(read_limited(&p, 99).unwrap_err().contains("larger"));
        let bom = tmp.write("bom.txt", "\u{feff}hello");
        assert_eq!(read_text(&bom, 100).unwrap(), "hello");
        std::fs::write(tmp.path().join("bin.txt"), [0xff, 0xfe]).unwrap();
        assert!(read_text(&tmp.path().join("bin.txt"), 100).is_err());
    }
}
