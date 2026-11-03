//! File system work the controller hands to helper threads.
//!
//! The controller thread answers IPC requests and decides the render plan (pausing for a
//! fullscreen window, playlist steps). It must never wait for the file system of a path the
//! user chose: a file or package directory on a network drive that is away blocks a single
//! file system call for about 20 seconds. Two helpers take that work:
//!
//! * [`FileVersions`] reads the modification times of image and video files, so that a replaced
//!   file gets a new plan (and is loaded again), without the decision waiting for it.
//! * [`PackageScanner`] scans the package directories, reads the sources of every package and
//!   watches the directories for hot reload ([`PackageScan`]).
//!
//! Without a helper (the tests of the service, the start) the same work runs on the caller.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use crossbeam_channel::Sender;

use crate::package::{PackageKind, Program, Registry, SearchDir};
use crate::watch::PackageWatcher;

/// The package search directories of a kind (and the extra wallpaper directories of the
/// configuration). Called on the scanner thread.
pub type SearchFn = Arc<dyn Fn(PackageKind, &[PathBuf]) -> Vec<SearchDir> + Send + Sync>;

/// The modification time of `path`, `None` if it cannot be read.
#[must_use]
pub fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// What is known about one file.
#[derive(Debug, Default)]
struct Seen {
    /// The result of the last check (`None`: not checked yet).
    observed: Option<Option<SystemTime>>,
    /// The version handed out: the modification time when a change was last observed (`None`
    /// until the file changes after the first check).
    version: Option<SystemTime>,
    /// A check is queued or running.
    pending: bool,
}

/// The versions of image and video files: a value that changes when the file is replaced.
///
/// With a helper thread ([`FileVersions::spawn`]) [`FileVersions::version`] never touches the
/// file: it answers from what the helper found out last and asks it to look again. The first
/// answer for a file is `None`; it stays so until the helper sees the file change (a new
/// modification time, or the file appearing or vanishing), so a file is not loaded twice when
/// its first check arrives. A change calls `changed`, after which the caller decides again.
#[derive(Debug)]
pub struct FileVersions {
    seen: Arc<Mutex<HashMap<PathBuf, Seen>>>,
    /// The helper's queue (`None`: the modification time is read by the caller).
    jobs: Option<Sender<PathBuf>>,
}

impl Default for FileVersions {
    fn default() -> Self {
        Self::direct()
    }
}

fn lock(seen: &Mutex<HashMap<PathBuf, Seen>>) -> MutexGuard<'_, HashMap<PathBuf, Seen>> {
    seen.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FileVersions {
    /// Versions read on the calling thread (the modification time itself).
    #[must_use]
    pub fn direct() -> Self {
        Self { seen: Arc::default(), jobs: None }
    }

    /// Versions found out by a helper thread that runs `check` (the modification time,
    /// [`modified_time`]; the tests give it one that blocks) and calls `changed` when a file
    /// changed.
    ///
    /// # Errors
    ///
    /// The helper thread cannot be started.
    pub fn spawn(
        check: impl Fn(&Path) -> Option<SystemTime> + Send + 'static,
        changed: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let seen: Arc<Mutex<HashMap<PathBuf, Seen>>> = Arc::default();
        let (tx, rx) = crossbeam_channel::unbounded::<PathBuf>();
        let state = Arc::clone(&seen);
        std::thread::Builder::new().name("fx-file-versions".into()).spawn(move || {
            for path in rx {
                let now = check(&path);
                let mut seen = lock(&state);
                let entry = seen.entry(path).or_default();
                entry.pending = false;
                let changed_now = entry.observed.is_some_and(|before| before != now);
                if changed_now {
                    entry.version = now;
                }
                entry.observed = Some(now);
                drop(seen);
                if changed_now {
                    changed();
                }
            }
        })?;
        Ok(Self { seen, jobs: Some(tx) })
    }

    /// The version of `path` (see [`FileVersions`]); with a helper it is asked to check the
    /// file again, and this returns at once.
    #[must_use]
    pub fn version(&self, path: &Path) -> Option<SystemTime> {
        let Some(jobs) = &self.jobs else { return modified_time(path) };
        let mut seen = lock(&self.seen);
        let entry = seen.entry(path.to_path_buf()).or_default();
        if !entry.pending && jobs.send(path.to_path_buf()).is_ok() {
            entry.pending = true;
        }
        entry.version
    }
}

/// The packages found in the search directories, with the program of every package.
#[derive(Debug, Clone)]
pub struct PackageScan {
    /// The wallpaper packages.
    pub wallpapers: Registry,
    /// The effect packages.
    pub effects: Registry,
    /// The program of every package, by kind and name (its sources are read here, not when it
    /// is first shown).
    pub programs: HashMap<(PackageKind, String), Arc<Program>>,
    /// The search directories (to watch for hot reload).
    pub watch: Vec<PathBuf>,
    /// The number of the request this scan answers ([`PackageScanner::request`]; 0 for a scan
    /// on the caller). A scan answers every request up to its number.
    pub generation: u64,
}

/// Scans the search directories of `search` (with the extra wallpaper `directories`) and reads
/// every package.
#[must_use]
pub fn scan_packages(search: &SearchFn, directories: &[PathBuf]) -> PackageScan {
    let wallpaper_dirs = search(PackageKind::Wallpaper, directories);
    let effect_dirs = search(PackageKind::Effect, &[]);
    let mut watch: Vec<PathBuf> = wallpaper_dirs.iter().chain(&effect_dirs).map(|d| d.path.clone()).collect();
    watch.sort();
    watch.dedup();
    let wallpapers = Registry::scan(PackageKind::Wallpaper, &wallpaper_dirs);
    let effects = Registry::scan(PackageKind::Effect, &effect_dirs);
    let programs = programs_of(&[&wallpapers, &effects]);
    PackageScan { wallpapers, effects, programs, watch, generation: 0 }
}

/// The program of every package of `registries`.
fn programs_of(registries: &[&Registry]) -> HashMap<(PackageKind, String), Arc<Program>> {
    registries
        .iter()
        .flat_map(|r| r.entries().map(move |e| ((r.kind(), e.package.name.clone()), Arc::new(e.package.program()))))
        .collect()
}

/// The programs of the built-in packages (they read no file), known before the first scan.
#[must_use]
pub fn builtin_programs() -> HashMap<(PackageKind, String), Arc<Program>> {
    let (wallpapers, effects) =
        (Registry::builtin_only(PackageKind::Wallpaper), Registry::builtin_only(PackageKind::Effect));
    programs_of(&[&wallpapers, &effects])
}

/// Scans the packages on a helper thread and watches their directories for hot reload.
#[derive(Debug)]
pub struct PackageScanner {
    jobs: Sender<(u64, Vec<PathBuf>)>,
    /// The number of the last request.
    requested: u64,
}

impl PackageScanner {
    /// Starts the helper: every [`PackageScanner::request`] scans with `search` and hands the
    /// result to `done`; a change in a package directory calls `changed` (which requests the
    /// next scan). Requests that queue up while a scan runs make one scan.
    ///
    /// # Errors
    ///
    /// The helper thread cannot be started.
    pub fn spawn(
        search: SearchFn,
        done: impl Fn(PackageScan) + Send + 'static,
        changed: impl Fn() + Send + Sync + Clone + 'static,
    ) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded::<(u64, Vec<PathBuf>)>();
        std::thread::Builder::new().name("fx-packages".into()).spawn(move || {
            let mut watcher: Option<(Vec<PathBuf>, PackageWatcher)> = None;
            while let Ok(mut job) = rx.recv() {
                if let Some(latest) = rx.try_iter().last() {
                    job = latest;
                }
                let (generation, directories) = job;
                let scan = PackageScan { generation, ..scan_packages(&search, &directories) };
                // A directory that appeared or vanished needs another watch.
                let rewatch = watcher.as_ref().is_none_or(|(dirs, w)| *dirs != scan.watch || w.layout_changed());
                if rewatch {
                    watcher = None;
                    match PackageWatcher::new(&scan.watch, changed.clone()) {
                        Ok(w) => {
                            tracing::debug!(dirs = ?scan.watch, "watching package directories for hot reload");
                            watcher = Some((scan.watch.clone(), w));
                        }
                        Err(e) => tracing::warn!("cannot watch package directories (hot reload disabled): {e}"),
                    }
                }
                done(scan);
            }
        })?;
        Ok(Self { jobs: tx, requested: 0 })
    }

    /// Asks for a scan with the extra wallpaper `directories` of the configuration; returns the
    /// number of the request ([`PackageScan::generation`]).
    pub fn request(&mut self, directories: Vec<PathBuf>) -> u64 {
        self.requested += 1;
        if self.jobs.send((self.requested, directories)).is_err() {
            tracing::debug!("the package scanner is gone");
        }
        self.requested
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::package::Origin;

    /// The controller asks for the version of a file on a network drive that is away: the
    /// answer comes at once while the check blocks on the helper; when the file changes, the
    /// helper says so, and a new version is handed out (not before: the first check of a file
    /// does not count as a change, so it is not loaded twice).
    #[test]
    fn versions_never_wait_for_the_file_system() {
        let time = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        let mtime = Arc::new(Mutex::new(Some(time(1))));
        let (block, release) = mpsc::channel::<()>();
        let release = Mutex::new(release);
        let current = Arc::clone(&mtime);
        let (changed, changes) = mpsc::channel::<()>();
        let changed = Mutex::new(changed);
        let versions = FileVersions::spawn(
            move |_| {
                // Blocks like an unreachable share until the test lets it go.
                let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(10));
                *current.lock().unwrap()
            },
            move || changed.lock().unwrap().send(()).unwrap(),
        )
        .unwrap();
        let path = Path::new(r"\\nas\away\lake.mp4");
        let t = Instant::now();
        assert_eq!(versions.version(path), None);
        assert_eq!(versions.version(path), None, "the check is queued once");
        assert!(t.elapsed() < Duration::from_millis(100), "version blocked for {:?}", t.elapsed());
        block.send(()).unwrap();
        // The first answer is no change.
        let wait_idle = || {
            let deadline = Instant::now() + Duration::from_secs(10);
            while lock(&versions.seen).get(path).is_some_and(|s| s.pending) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        wait_idle();
        assert!(changes.try_recv().is_err(), "the first check is no change");
        assert_eq!(versions.version(path), None);
        // The file is replaced.
        *mtime.lock().unwrap() = Some(time(2));
        block.send(()).unwrap();
        changes.recv_timeout(Duration::from_secs(10)).unwrap();
        wait_idle();
        assert_eq!(versions.version(path), Some(time(2)));
        // It vanishes: another change.
        *mtime.lock().unwrap() = None;
        block.send(()).unwrap();
        changes.recv_timeout(Duration::from_secs(10)).unwrap();
        wait_idle();
        assert_eq!(versions.version(path), None);
        block.send(()).unwrap();
    }

    /// Without a helper the version is the modification time, read on the caller.
    #[test]
    fn direct_versions_are_the_modification_time() {
        let file = std::env::temp_dir().join(format!("tessera-fx-{}-version.txt", std::process::id()));
        std::fs::write(&file, "x").unwrap();
        let versions = FileVersions::direct();
        assert_eq!(versions.version(&file), modified_time(&file));
        assert!(versions.version(&file).is_some());
        let _ = std::fs::remove_file(&file);
        assert_eq!(versions.version(&file), None);
    }

    /// A scan reads every package of the search directories with its program, and the scanner
    /// hands the result over without the caller waiting.
    #[test]
    fn the_scanner_scans_on_its_own_thread() {
        let dir = std::env::temp_dir().join(format!("tessera-fx-{}-scanner", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("wallpapers/mine")).unwrap();
        std::fs::write(dir.join("wallpapers/mine/wallpaper.toml"), "description = \"mine\"\n").unwrap();
        std::fs::write(
            dir.join("wallpapers/mine/shader.hlsl"),
            "float4 main(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target { return 1; }",
        )
        .unwrap();
        let root = dir.clone();
        let (gate, open) = mpsc::channel::<()>();
        let open = Mutex::new(open);
        let search: SearchFn = Arc::new(move |kind, _| {
            // A slow drive.
            let _ = open.lock().unwrap().recv_timeout(Duration::from_secs(10));
            vec![SearchDir { path: root.join(kind.dir_name()), origin: Origin::User }]
        });
        let (done, scans) = mpsc::channel::<PackageScan>();
        let done = Mutex::new(done);
        let mut scanner = PackageScanner::spawn(search, move |s| done.lock().unwrap().send(s).unwrap(), || {}).unwrap();
        let t = Instant::now();
        assert_eq!(scanner.request(Vec::new()), 1);
        assert!(t.elapsed() < Duration::from_millis(100), "request blocked for {:?}", t.elapsed());
        gate.send(()).unwrap();
        gate.send(()).unwrap();
        let scan = scans.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(scan.generation, 1);
        assert!(scan.wallpapers.get("mine").is_some());
        let program = scan.programs.get(&(PackageKind::Wallpaper, "mine".to_owned())).unwrap();
        assert!(program.source.is_ok(), "{:?}", program.source);
        assert!(scan.programs.contains_key(&(PackageKind::Wallpaper, "aurora".to_owned())), "built-ins too");
        assert_eq!(scan.watch, [dir.join("effects"), dir.join("wallpapers")]);
        drop(scanner);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
