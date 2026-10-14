//! Watching the configuration files for changes (hot reload).

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Debounce window: editors often write files in several steps.
const DEBOUNCE: Duration = Duration::from_millis(300);

/// Watches the directories of the configuration files and calls `on_change` (debounced) when
/// one of the files is modified, created, renamed or removed.
///
/// The returned watcher must be kept alive; dropping it stops watching.
pub fn watch_files(files: &[PathBuf], on_change: impl Fn() + Send + 'static) -> notify::Result<RecommendedWatcher> {
    let targets: Vec<PathBuf> = files.to_vec();
    let (tx, rx) = mpsc::channel::<()>();
    let filter_targets = targets.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        if event.paths.iter().any(|p| filter_targets.iter().any(|t| same_file(p, t))) {
            let _ = tx.send(());
        }
    })?;
    let mut dirs: Vec<&Path> = targets.iter().filter_map(|p| p.parent()).collect();
    dirs.sort();
    dirs.dedup();
    for dir in dirs {
        if dir.exists() {
            watcher.watch(dir, RecursiveMode::NonRecursive)?;
        }
    }
    std::thread::Builder::new()
        .name("tessera-config-watch".into())
        .spawn(move || {
            while rx.recv().is_ok() {
                // Collapse bursts of events into one reload.
                let deadline = Instant::now() + DEBOUNCE;
                while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                    if rx.recv_timeout(left).is_err() {
                        break;
                    }
                }
                on_change();
            }
        })
        .map_err(|e| notify::Error::generic(&e.to_string()))?;
    Ok(watcher)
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
