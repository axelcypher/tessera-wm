//! Where lyrics are kept: local `.lrc` files of the user and the cache of what LRCLIB answered.
//!
//! The cache lives in `%LOCALAPPDATA%\Tessera\lyrics` (see [`tessera_config::paths::data_dir`]),
//! one small file per track, named after a hash of the normalized title, artist, album and
//! length: `<hash>.lrc` holds synchronized lyrics, `<hash>.instrumental` marks an instrumental
//! track and `<hash>.none` (holding the time of the lookup) remembers that LRCLIB had nothing,
//! so that it is asked again only after [`MISSING_RETRY_SECS`]. The cache keeps at most
//! [`MAX_CACHE_FILES`] files; the oldest go first. Deleting the folder is always safe.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::Track;
use super::lrc::MAX_LRC_BYTES;

/// How long "LRCLIB has no lyrics for this track" is remembered.
pub const MISSING_RETRY_SECS: u64 = 3 * 24 * 3600;
/// The most files the cache keeps.
pub const MAX_CACHE_FILES: usize = 2_000;

/// A cached answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cached {
    /// Synchronized lyrics (LRC text).
    Synced(String),
    /// An instrumental track.
    Instrumental,
    /// LRCLIB had no synchronized lyrics (recently).
    Missing,
}

/// Lyrics files on disk; a fake replaces it in the tests of the engine.
pub trait LyricsStore {
    /// The text of a local `.lrc` file for the track in `dir`, if there is one.
    fn local(&self, dir: &Path, track: &Track) -> Option<String>;
    /// The cached answer for the track (`None` also for an expired "missing").
    fn cached(&self, track: &Track) -> Option<Cached>;
    /// Remembers an answer.
    fn store(&self, track: &Track, entry: &Cached);
}

/// Lower case, inner whitespace collapsed.
fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The cache key of a track: FNV-1a (64 bit) over the normalized title, artist, album and the
/// length in whole seconds, as 16 hex digits.
#[must_use]
pub fn cache_key(track: &Track) -> String {
    let text = format!(
        "{}\n{}\n{}\n{}",
        normalize(&track.title),
        normalize(&track.artist),
        normalize(&track.album),
        track.duration_ms.map_or(0, |ms| ms / 1000)
    );
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// A name usable as a file name: the characters Windows forbids become `_`, trailing dots and
/// spaces go.
fn file_safe(s: &str) -> String {
    let s: String =
        s.trim()
            .chars()
            .map(|c| {
                if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .collect();
    s.trim_end_matches(['.', ' ']).to_owned()
}

/// The names a local `.lrc` file of the track may have, best first: `Artist - Title.lrc`, then
/// `Title.lrc`.
#[must_use]
pub fn local_names(track: &Track) -> Vec<String> {
    let title = file_safe(&track.title);
    if title.is_empty() {
        return Vec::new();
    }
    let artist = file_safe(&track.artist);
    let mut names = Vec::new();
    if !artist.is_empty() {
        names.push(format!("{artist} - {title}.lrc"));
    }
    names.push(format!("{title}.lrc"));
    names
}

/// Reads a text file of at most [`MAX_LRC_BYTES`].
fn read_text(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_LRC_BYTES as u64 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Lyrics files in real folders.
#[derive(Debug, Clone)]
pub struct FileStore {
    cache_dir: PathBuf,
}

impl FileStore {
    /// A store with its cache in `cache_dir` (created when the first answer is stored).
    #[must_use]
    pub const fn new(cache_dir: PathBuf) -> Self {
        Self { cache_dir }
    }

    /// The store with the cache in Tessera's data folder.
    #[must_use]
    pub fn default_location() -> Self {
        Self::new(tessera_config::paths::data_dir().join("lyrics"))
    }

    fn path(&self, track: &Track, extension: &str) -> PathBuf {
        self.cache_dir.join(format!("{}.{extension}", cache_key(track)))
    }

    /// Deletes the oldest cache files beyond [`MAX_CACHE_FILES`].
    fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(&self.cache_dir) else { return };
        let mut files: Vec<(SystemTime, PathBuf)> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH), e.path()))
            .collect();
        if files.len() <= MAX_CACHE_FILES {
            return;
        }
        files.sort();
        let excess = files.len() - MAX_CACHE_FILES;
        for (_, path) in files.into_iter().take(excess) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A temporary file next to `path` that no other write uses: named after the process and a
/// counter of this process (`<name>.<pid>-<n>.tmp`). Renaming it to `path` replaces an older
/// file in one step.
fn temp_path(path: &Path) -> PathBuf {
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let n = WRITES.fetch_add(1, Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{n}.tmp", std::process::id()));
    path.with_file_name(name)
}

impl LyricsStore for FileStore {
    fn local(&self, dir: &Path, track: &Track) -> Option<String> {
        let wanted = local_names(track);
        if wanted.is_empty() {
            return None;
        }
        // File names are compared without regard to case.
        let entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| (e.file_name().to_string_lossy().to_lowercase(), e.path()))
            .collect();
        wanted.iter().find_map(|name| {
            let name = name.to_lowercase();
            entries.iter().find(|(n, _)| *n == name).and_then(|(_, p)| read_text(p))
        })
    }

    fn cached(&self, track: &Track) -> Option<Cached> {
        if let Some(text) = read_text(&self.path(track, "lrc")) {
            return Some(Cached::Synced(text));
        }
        if self.path(track, "instrumental").is_file() {
            return Some(Cached::Instrumental);
        }
        let when: u64 = read_text(&self.path(track, "none"))?.trim().parse().ok()?;
        (unix_now().saturating_sub(when) < MISSING_RETRY_SECS).then_some(Cached::Missing)
    }

    fn store(&self, track: &Track, entry: &Cached) {
        if let Err(e) = std::fs::create_dir_all(&self.cache_dir) {
            tracing::debug!("cannot create the lyrics cache {}: {e}", self.cache_dir.display());
            return;
        }
        for ext in ["lrc", "instrumental", "none"] {
            let _ = std::fs::remove_file(self.path(track, ext));
        }
        let (ext, text) = match entry {
            Cached::Synced(text) => ("lrc", text.clone()),
            Cached::Instrumental => ("instrumental", String::new()),
            Cached::Missing => ("none", unix_now().to_string()),
        };
        let path = self.path(track, ext);
        // Written to a temporary file first, so a reader never sees half a file; the bar and the
        // wallpaper service may store the same track at the same time (P9v9-N2).
        let tmp = temp_path(&path);
        let result = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path));
        if let Err(e) = result {
            let _ = std::fs::remove_file(&tmp);
            tracing::debug!("cannot write {}: {e}", path.display());
            return;
        }
        self.prune();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// A fresh, empty folder under the temporary directory.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tessera-lyrics-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn track() -> Track {
        Track { title: "Song: Part 1?".into(), artist: "AC/DC".into(), album: "X".into(), duration_ms: Some(200_400) }
    }

    #[test]
    fn keys_ignore_case_spacing_and_milliseconds() {
        let a = track();
        let b =
            Track { title: "song:  part 1?".into(), artist: "ac/dc ".into(), duration_ms: Some(200_999), ..track() };
        assert_eq!(cache_key(&a), cache_key(&b));
        assert_eq!(cache_key(&a).len(), 16);
        assert_ne!(cache_key(&a), cache_key(&Track { album: "Y".into(), ..track() }));
    }

    #[test]
    fn local_files_by_artist_and_title_or_title_alone() {
        assert_eq!(local_names(&track()), ["AC_DC - Song_ Part 1_.lrc", "Song_ Part 1_.lrc"]);
        assert!(local_names(&Track { title: " ".into(), ..track() }).is_empty());
        let dir = temp_dir("local");
        let store = FileStore::new(dir.join("cache"));
        assert_eq!(store.local(&dir, &track()), None);
        std::fs::write(dir.join("song_ part 1_.LRC"), "[00:01.00]title only").unwrap();
        assert_eq!(store.local(&dir, &track()).as_deref(), Some("[00:01.00]title only"), "any case");
        std::fs::write(dir.join("AC_DC - Song_ Part 1_.lrc"), "[00:01.00]both").unwrap();
        assert_eq!(store.local(&dir, &track()).as_deref(), Some("[00:01.00]both"), "artist and title first");
        assert_eq!(store.local(&dir.join("missing"), &track()), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cache_remembers_answers_and_forgets_missing_ones() {
        let dir = temp_dir("cache");
        let store = FileStore::new(dir.join("lyrics"));
        let t = track();
        assert_eq!(store.cached(&t), None);
        store.store(&t, &Cached::Missing);
        assert_eq!(store.cached(&t), Some(Cached::Missing));
        store.store(&t, &Cached::Synced("[00:01.00]x".into()));
        assert_eq!(store.cached(&t), Some(Cached::Synced("[00:01.00]x".into())), "replaces the old answer");
        store.store(&t, &Cached::Instrumental);
        assert_eq!(store.cached(&t), Some(Cached::Instrumental));
        // An old "missing" counts as unknown.
        store.store(&t, &Cached::Missing);
        let old = unix_now() - MISSING_RETRY_SECS - 1;
        std::fs::write(store.path(&t, "none"), old.to_string()).unwrap();
        assert_eq!(store.cached(&t), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P9v9-N2: writers of the same track (the bar and the wallpaper service, or two threads) use
    /// temporary files of their own; the answer is complete and nothing is left behind.
    #[test]
    fn concurrent_writes_of_a_track_do_not_collide() {
        let path = Path::new("C:/cache/0123456789abcdef.lrc");
        let (a, b) = (temp_path(path), temp_path(path));
        assert_ne!(a, b);
        let name = a.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("0123456789abcdef.lrc.") && name.ends_with(".tmp"), "{name}");
        assert!(name.contains(&std::process::id().to_string()), "{name}");

        let dir = temp_dir("concurrent");
        let text = format!("[00:01.00]{}", "la ".repeat(20_000));
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    let store = FileStore::new(dir.clone());
                    for _ in 0..10 {
                        store.store(&track(), &Cached::Synced(text.clone()));
                    }
                });
            }
        });
        // Never half an answer (a rename that loses a race leaves the other writer's file).
        let store = FileStore::new(dir.clone());
        let cached = store.cached(&track());
        assert!(cached.is_none() || cached == Some(Cached::Synced(text.clone())), "a partial answer");
        store.store(&track(), &Cached::Synced(text.clone()));
        assert_eq!(store.cached(&track()), Some(Cached::Synced(text)));
        let names: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cache_is_bounded() {
        let dir = temp_dir("prune");
        let store = FileStore::new(dir.clone());
        for i in 0..MAX_CACHE_FILES + 5 {
            let path = dir.join(format!("{i:05}.none"));
            std::fs::write(&path, "0").unwrap();
            let old = UNIX_EPOCH + Duration::from_secs(1_000_000 + i as u64);
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        }
        store.store(&track(), &Cached::Instrumental);
        let count = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(count, MAX_CACHE_FILES);
        assert_eq!(store.cached(&track()), Some(Cached::Instrumental), "the newest stays");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
