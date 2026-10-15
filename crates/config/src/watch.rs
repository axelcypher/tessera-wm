//! Watching the configuration files for changes (hot reload).
//!
//! The directory of every file is watched (not the file itself), because editors replace files
//! by renaming. A directory that does not exist yet — e.g. `~/.config/tessera` before
//! `tesserac init`, or `C:\ProgramData\Tessera` before a policy is deployed — is handled by
//! watching its nearest existing ancestor; when the missing directories appear, the watch moves
//! down to them, so files created later are picked up without a restart. A file that is a
//! symbolic link (dotfile managers) is also watched where the link points to.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Debounce window: editors often write files in several steps.
const DEBOUNCE: Duration = Duration::from_millis(300);
/// Upper bound of the delay between the first change and the reload while changes keep coming.
const MAX_DELAY: Duration = Duration::from_secs(2);

enum Signal {
    /// Paths of a file system event.
    Event(Vec<PathBuf>),
    /// The watcher returned to the caller was dropped.
    Stop,
}

/// Sends [`Signal::Stop`] when the caller's watcher (which owns it) is dropped.
struct StopOnDrop(mpsc::Sender<Signal>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let _ = self.0.send(Signal::Stop);
    }
}

/// The directory to watch for `target`: its parent, or the nearest existing ancestor of it.
fn watch_dir(target: &Path) -> Option<PathBuf> {
    let mut dir = target.parent()?;
    loop {
        if dir.is_dir() {
            return Some(dir.to_path_buf());
        }
        dir = dir.parent()?;
    }
}

fn watch_dirs(targets: &[PathBuf]) -> BTreeSet<PathBuf> {
    targets.iter().filter_map(|t| watch_dir(t)).collect()
}

/// The files to look for: every target and, when a target is a symbolic link (dotfile managers
/// link `tessera.toml`), the file it finally points to. An editor saving through the link
/// changes that file, in another directory. Resolved again after every change, because the link
/// can be pointed elsewhere.
fn resolve(targets: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = targets.to_vec();
    for target in targets {
        if std::fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink())
            && let Ok(real) = std::fs::canonicalize(target)
            && !out.contains(&real)
        {
            out.push(real);
        }
    }
    out
}

fn forward(res: notify::Result<notify::Event>, tx: &mpsc::Sender<Signal>) {
    let Ok(event) = res else { return };
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    let _ = tx.send(Signal::Event(event.paths));
}

/// Watches the directories of the configuration files and calls `on_change` (debounced) when
/// one of the files is modified, created, renamed or removed.
///
/// The returned watcher must be kept alive; dropping it stops watching. A directory that cannot
/// be watched (e.g. no permission to list it) is skipped with a warning; the other files are
/// still watched.
///
/// # Errors
///
/// Fails if the platform watcher or its thread cannot be created.
pub fn watch_files(files: &[PathBuf], on_change: impl Fn() + Send + 'static) -> notify::Result<RecommendedWatcher> {
    let targets: Vec<PathBuf> = files.to_vec();
    let (tx, rx) = mpsc::channel::<Signal>();
    let stop = StopOnDrop(tx.clone());
    let main_tx = tx.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let _owned_by_this_watcher = &stop;
        forward(res, &main_tx);
    })?;
    let initial = watch_dirs(&resolve(&targets));
    for dir in &initial {
        // A directory that cannot be watched (e.g. a machine directory users may not list) must
        // not switch off watching the other files.
        if let Err(e) = watcher.watch(dir, RecursiveMode::NonRecursive) {
            tracing::warn!(dir = %dir.display(), error = %e, "cannot watch configuration directory; changes in it are noticed after a restart");
        }
    }
    std::thread::Builder::new()
        .name("tessera-config-watch".into())
        .spawn(move || watch_loop(&targets, initial, &tx, &rx, &on_change))
        .map_err(|e| notify::Error::generic(&e.to_string()))?;
    Ok(watcher)
}

/// Debounces events, follows directories that are created later and calls `on_change`.
fn watch_loop(
    targets: &[PathBuf],
    initial: BTreeSet<PathBuf>,
    tx: &mpsc::Sender<Signal>,
    rx: &mpsc::Receiver<Signal>,
    on_change: &dyn Fn(),
) {
    // Watches of directories that appeared after the start (owned by this thread, dropped when
    // it returns).
    let mut _extra: Option<RecommendedWatcher> = None;
    let mut watched = initial;
    let mut resolved = resolve(targets);
    let mut exists: Vec<bool> = targets.iter().map(|t| t.exists()).collect();
    loop {
        let mut target_changed = false;
        let mut ancestor_changed = false;
        let mut classify = |paths: &[PathBuf]| {
            for p in paths {
                if resolved.iter().any(|t| same_file(p, t)) {
                    target_changed = true;
                } else if resolved.iter().any(|t| t.starts_with(p)) {
                    ancestor_changed = true;
                }
            }
        };
        match rx.recv() {
            Ok(Signal::Event(paths)) => classify(&paths),
            Ok(Signal::Stop) | Err(_) => return,
        }
        // Collapse bursts of events into one reload: wait until the files have been quiet for
        // DEBOUNCE (editors save in several steps, and notifications can arrive late), but
        // reload at the latest MAX_DELAY after the first event.
        let latest = Instant::now() + MAX_DELAY;
        let mut deadline = Instant::now() + DEBOUNCE;
        while let Some(left) = deadline.min(latest).checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(Signal::Event(paths)) => {
                    classify(&paths);
                    deadline = Instant::now() + DEBOUNCE;
                }
                Ok(Signal::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        if !target_changed && !ancestor_changed {
            continue;
        }
        resolved = resolve(targets);
        let wanted = watch_dirs(&resolved);
        if wanted != watched {
            _extra = watch_extra(&wanted, tx);
            watched = wanted;
        }
        let now_exists: Vec<bool> = targets.iter().map(|t| t.exists()).collect();
        if target_changed || now_exists != exists {
            exists = now_exists;
            on_change();
        }
    }
}

/// Creates a watcher for `dirs` that forwards into the shared channel.
fn watch_extra(dirs: &BTreeSet<PathBuf>, tx: &mpsc::Sender<Signal>) -> Option<RecommendedWatcher> {
    let tx = tx.clone();
    let mut watcher = match notify::recommended_watcher(move |res| forward(res, &tx)) {
        Ok(w) => w,
        Err(e) => {
            tracing::warn!(error = %e, "cannot watch new configuration directories");
            return None;
        }
    };
    for dir in dirs {
        if let Err(e) = watcher.watch(dir, RecursiveMode::NonRecursive) {
            tracing::warn!(dir = %dir.display(), error = %e, "cannot watch configuration directory");
        }
    }
    Some(watcher)
}

fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.file_name(), b.file_name()) {
        (Some(x), Some(y)) if x.eq_ignore_ascii_case(y) => {
            let pa = a.parent().and_then(|p| p.canonicalize().ok());
            let pb = b.parent().and_then(|p| p.canonicalize().ok());
            pa.is_some() && pa == pb
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tessera-watch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Waits until `count` reaches `expected` (or the timeout elapses) and returns the count.
    fn wait_for(count: &AtomicUsize, expected: usize, timeout: Duration) -> usize {
        let deadline = Instant::now() + timeout;
        while count.load(Ordering::SeqCst) < expected && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        count.load(Ordering::SeqCst)
    }

    #[test]
    fn bursts_of_writes_cause_one_reload() {
        let dir = tmp("burst");
        let file = dir.join("tessera.toml");
        std::fs::write(&file, "").unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let _watcher = watch_files(std::slice::from_ref(&file), move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        for i in 0..5 {
            std::fs::write(&file, format!("# {i}\n")).unwrap();
        }
        assert_eq!(wait_for(&count, 1, Duration::from_secs(5)), 1);
        std::thread::sleep(DEBOUNCE * 3);
        assert_eq!(count.load(Ordering::SeqCst), 1, "the burst is debounced into one reload");
        // Unrelated files in the same directory are ignored.
        std::fs::write(dir.join("other.txt"), "x").unwrap();
        std::thread::sleep(DEBOUNCE * 3);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_in_directories_created_later_are_noticed() {
        // N12: the configuration directory does not exist when watching starts.
        let root = tmp("missing-dir");
        let file = root.join("a").join("b").join("tessera.toml");
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let _watcher = watch_files(std::slice::from_ref(&file), move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::create_dir(root.join("a")).unwrap();
        std::thread::sleep(DEBOUNCE * 2);
        std::fs::create_dir(root.join("a").join("b")).unwrap();
        std::thread::sleep(DEBOUNCE * 2);
        assert_eq!(count.load(Ordering::SeqCst), 0, "creating directories alone is not a change");
        std::fs::write(&file, "[general]\n").unwrap();
        assert_eq!(wait_for(&count, 1, Duration::from_secs(5)), 1, "the new file is noticed");
        // Later modifications are noticed through the new watch as well.
        std::thread::sleep(DEBOUNCE * 2);
        std::fs::write(&file, "[general]\nresize_delta = 10\n").unwrap();
        assert_eq!(wait_for(&count, 2, Duration::from_secs(5)), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_whole_tree_created_at_once_is_noticed() {
        let root = tmp("tree");
        let file = root.join("x").join("y").join("policy.toml");
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let _watcher = watch_files(std::slice::from_ref(&file), move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "").unwrap();
        assert_eq!(wait_for(&count, 1, Duration::from_secs(5)), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn changes_of_a_linked_file_are_noticed() {
        // N10 (phase 2, attempt 2): `tessera.toml` is a symbolic link into a dotfiles directory.
        let root = tmp("symlink");
        let dotfiles = root.join("dotfiles");
        let other = root.join("other");
        let config = root.join("config");
        for dir in [&dotfiles, &other, &config] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(dotfiles.join("tessera.toml"), "").unwrap();
        std::fs::write(other.join("tessera.toml"), "").unwrap();
        let link = config.join("tessera.toml");
        std::os::unix::fs::symlink(dotfiles.join("tessera.toml"), &link).unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let _watcher = watch_files(std::slice::from_ref(&link), move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        // An editor saving through the link writes the file in the dotfiles directory.
        std::fs::write(&link, "[general]\nresize_delta = 10\n").unwrap();
        assert_eq!(wait_for(&count, 1, Duration::from_secs(5)), 1, "the change through the link is noticed");
        std::thread::sleep(DEBOUNCE * 2);
        // The link is pointed elsewhere; changes of the new target are noticed from then on.
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(other.join("tessera.toml"), &link).unwrap();
        assert_eq!(wait_for(&count, 2, Duration::from_secs(5)), 2, "relinking is a change");
        std::thread::sleep(DEBOUNCE * 2);
        std::fs::write(other.join("tessera.toml"), "[general]\nresize_delta = 20\n").unwrap();
        assert_eq!(wait_for(&count, 3, Duration::from_secs(5)), 3, "the new target is watched");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dropping_the_watcher_stops_the_thread() {
        let dir = tmp("drop");
        let file = dir.join("tessera.toml");
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let watcher = watch_files(std::slice::from_ref(&file), move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        drop(watcher);
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(&file, "").unwrap();
        std::thread::sleep(DEBOUNCE * 3);
        assert_eq!(count.load(Ordering::SeqCst), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
