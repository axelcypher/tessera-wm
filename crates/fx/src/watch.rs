//! Hot reload: watching the package search directories.
//!
//! Every search directory that exists is watched recursively, so editing any file of any
//! package (including the active ones), adding a package or deleting one is noticed. A search
//! directory that does not exist yet (typically `~/.config/tessera/wallpapers` before the first
//! user package) is covered by a non-recursive watch on its nearest existing ancestor; once it
//! appears, [`PackageWatcher::layout_changed`] tells the owner to rebuild the watcher.
//!
//! Events are filtered to the file types a package consists of and debounced, because editors
//! save in several steps (temporary file, rename, attribute change).

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};

/// Debounce window: changes closer together than this cause a single reload.
pub const DEBOUNCE: Duration = Duration::from_millis(250);

/// File extensions that belong to packages (compared case-insensitively).
const EXTENSIONS: &[&str] = &["toml", "hlsl", "hlsli", "png", "jpg", "jpeg"];

/// How many ancestors of a missing directory are searched for an existing one to watch.
const MAX_ANCESTORS: usize = 4;

/// Watches package search directories and calls a function (debounced) on relevant changes.
///
/// Dropping the watcher stops watching and ends its debounce thread.
#[derive(Debug)]
pub struct PackageWatcher {
    _watcher: notify::RecommendedWatcher,
    layout: Vec<(PathBuf, bool)>,
}

impl PackageWatcher {
    /// Starts watching `dirs`; `on_change` runs on a background thread after a burst of
    /// relevant changes has settled for [`DEBOUNCE`].
    pub fn new(dirs: &[PathBuf], on_change: impl Fn() + Send + 'static) -> notify::Result<Self> {
        let targets: Vec<PathBuf> = dirs.to_vec();
        let (tx, rx) = mpsc::channel::<()>();
        let filter = targets.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(event) = res else { return };
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            if event.paths.iter().any(|p| is_relevant(p, &filter)) {
                // The receiver only disappears when the debounce thread ended, i.e. never
                // while the watcher is alive.
                let _ = tx.send(());
            }
        })?;
        let mut layout = Vec::with_capacity(targets.len());
        let mut watched: Vec<PathBuf> = Vec::new();
        for dir in &targets {
            let exists = dir.is_dir();
            layout.push((dir.clone(), exists));
            let (path, mode) = if exists {
                (dir.clone(), RecursiveMode::Recursive)
            } else {
                match existing_ancestor(dir) {
                    Some(a) => (a, RecursiveMode::NonRecursive),
                    None => continue,
                }
            };
            if watched.contains(&path) {
                continue;
            }
            match watcher.watch(&path, mode) {
                Ok(()) => watched.push(path),
                // A directory that vanished in the meantime is not fatal; it shows up as a
                // layout change on the next reload.
                Err(e) => tracing::debug!(dir = %path.display(), "cannot watch package directory: {e}"),
            }
        }
        std::thread::Builder::new()
            .name("fx-package-watch".into())
            .spawn(move || debounce(&rx, &on_change))
            .map_err(|e| notify::Error::generic(&e.to_string()))?;
        Ok(Self { _watcher: watcher, layout })
    }

    /// Whether a watched directory appeared or disappeared since the watcher was created (the
    /// watcher must then be rebuilt to watch the right directories).
    #[must_use]
    pub fn layout_changed(&self) -> bool {
        self.layout.iter().any(|(dir, existed)| dir.is_dir() != *existed)
    }
}

/// Collapses bursts of change signals into one call each.
fn debounce(rx: &mpsc::Receiver<()>, on_change: &dyn Fn()) {
    while rx.recv().is_ok() {
        let deadline = Instant::now() + DEBOUNCE;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(()) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        on_change();
    }
}

/// The nearest existing ancestor of a missing directory.
fn existing_ancestor(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().skip(1).take(MAX_ANCESTORS).find(|a| a.is_dir()).map(Path::to_path_buf)
}

/// Whether a changed path matters for the packages below `targets`: a package file inside a
/// target (or a directory, which has no extension), or the creation of a missing target
/// itself (or of one of its parents).
#[must_use]
pub fn is_relevant(path: &Path, targets: &[PathBuf]) -> bool {
    targets.iter().any(|target| {
        if let Ok(rel) = path.strip_prefix(target) {
            let hidden = rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'));
            let wanted = match rel.extension() {
                None => true,
                Some(ext) => {
                    let ext = ext.to_string_lossy();
                    EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e))
                }
            };
            !hidden && wanted
        } else {
            // `path` is the target or one of its ancestors being created or renamed.
            target.starts_with(path)
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::package::files::testutil::TempDir;

    #[test]
    fn relevance_filter() {
        let target = PathBuf::from("/cfg/tessera/wallpapers");
        let t = std::slice::from_ref(&target);
        assert!(is_relevant(Path::new("/cfg/tessera/wallpapers/mine/shader.hlsl"), t));
        assert!(is_relevant(Path::new("/cfg/tessera/wallpapers/mine/wallpaper.TOML"), t));
        assert!(is_relevant(Path::new("/cfg/tessera/wallpapers/mine/img/noise.png"), t));
        assert!(is_relevant(Path::new("/cfg/tessera/wallpapers/mine"), t), "a new package directory");
        assert!(!is_relevant(Path::new("/cfg/tessera/wallpapers/mine/shader.hlsl~"), t), "editor backup");
        assert!(!is_relevant(Path::new("/cfg/tessera/wallpapers/mine/.shader.hlsl.swp"), t), "swap file");
        assert!(!is_relevant(Path::new("/cfg/tessera/wallpapers/.git/index"), t), "hidden directory");
        assert!(!is_relevant(Path::new("/cfg/tessera/tessera.toml"), t), "outside the target");
        assert!(is_relevant(Path::new("/cfg/tessera/wallpapers"), t), "the target itself appears");
        assert!(is_relevant(Path::new("/cfg/tessera"), t), "a parent of the target appears");
        assert!(!is_relevant(Path::new("/cfg/other/wallpapers/x.hlsl"), t));
    }

    fn wait_for(count: &AtomicUsize, at_least: usize) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if count.load(Ordering::SeqCst) >= at_least {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn edits_are_reported_once_per_burst() {
        let tmp = TempDir::new("watch");
        tmp.write("wallpapers/mine/shader.hlsl", "a");
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let watcher = PackageWatcher::new(&[tmp.path().join("wallpapers")], move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        assert!(!watcher.layout_changed());
        for i in 0..5 {
            tmp.write("wallpapers/mine/shader.hlsl", &format!("edit {i}"));
        }
        assert!(wait_for(&count, 1), "the edit was not reported");
        std::thread::sleep(DEBOUNCE * 3);
        assert_eq!(count.load(Ordering::SeqCst), 1, "a burst of writes is one reload");
        drop(watcher);
    }

    #[test]
    fn a_missing_directory_is_noticed_when_created() {
        let tmp = TempDir::new("watch-missing");
        let target = tmp.path().join("wallpapers");
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let watcher = PackageWatcher::new(std::slice::from_ref(&target), move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        std::fs::create_dir_all(target.join("mine")).unwrap();
        assert!(wait_for(&count, 1), "creating the directory was not reported");
        assert!(watcher.layout_changed(), "the owner must rebuild the watcher");
    }
}
