//! Persistence of the session (window arrangement), the crash recovery list and quick-save
//! layout states.
//!
//! Files are written atomically (temporary file, rename) so that a crash while saving never
//! leaves a truncated file behind. Files that must also survive a power loss are flushed to the
//! disk before the rename ([`Durability::Durable`]).
//!
//! The manager thread never waits for the disk: state files are written by a [`Writer`] thread
//! (only explicit user requests such as `quick-save` write synchronously, to report errors). A
//! write that fails (on Windows e.g. a sharing violation while a virus scanner or the indexer has
//! the file open, a full disk) is retried until it succeeds or a newer version replaces it: the
//! manager only writes a file when its contents change, so a lost write would never be
//! repeated.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Upper bound for files read back (a corrupted or foreign file must not exhaust memory).
const MAX_FILE_SIZE: u64 = 32 * 1024 * 1024;
/// Interval in which failed writes are retried (a flush retries them at once).
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// Whether a file is flushed to the disk before it replaces the previous version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durability {
    /// Survives a power loss (`FlushFileBuffers` before the rename).
    Durable,
    /// Survives a crash of the process (the operating system still writes it), not necessarily
    /// a power loss. For files that are only meaningful while the current boot lasts.
    Process,
}

/// Serializes `value` as JSON and atomically replaces `path` (durably).
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let data = serde_json::to_vec(value).map_err(io::Error::other)?;
    write_atomic(path, &data, Durability::Durable)
}

/// Atomically replaces `path` with `data`.
pub fn write_atomic(path: &Path, data: &[u8], durability: Durability) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_path(path);
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(data)?;
        if durability == Durability::Durable {
            file.sync_all()?;
        }
    }
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Removes temporary files of [`write_atomic`] for `path` that a process left behind when it
/// ended while writing (`<name>.<pid>-<n>.tmp`). Call it before this process writes `path`.
/// Returns how many were removed.
pub fn remove_stale_temp_files(path: &Path) -> usize {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else { return 0 };
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    let prefix = format!("{name}.");
    let mut removed = 0;
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        let stale = file.strip_prefix(&prefix).and_then(|rest| rest.strip_suffix(".tmp")).is_some_and(|middle| {
            middle.split_once('-').is_some_and(|(pid, n)| {
                !pid.is_empty()
                    && !n.is_empty()
                    && pid.bytes().all(|b| b.is_ascii_digit())
                    && n.bytes().all(|b| b.is_ascii_digit())
            })
        });
        if stale && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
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

enum Job {
    Write { path: PathBuf, data: Vec<u8>, durability: Durability },
    Flush(Sender<()>),
}

/// Writes files on a background thread. Values are serialized by the caller (cheap); writes of
/// the same file that queue up while the disk is busy are coalesced to the latest version.
///
/// If the thread cannot be started, files are written synchronously instead.
#[derive(Debug, Clone)]
pub struct Writer {
    tx: Option<Sender<Job>>,
}

impl Writer {
    /// Starts the writer thread.
    #[must_use]
    pub fn spawn() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        match std::thread::Builder::new().name("tessera-writer".into()).spawn(move || run(&rx)) {
            Ok(_) => Self { tx: Some(tx) },
            Err(e) => {
                tracing::warn!(error = %e, "cannot start the writer thread; writing files synchronously");
                Self { tx: None }
            }
        }
    }

    /// Queues `value` to be written to `path` as JSON. Errors are logged.
    pub fn save<T: Serialize>(&self, path: &Path, value: &T, durability: Durability) {
        let data = match serde_json::to_vec(value) {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "cannot serialize state");
                return;
            }
        };
        let job = Job::Write { path: path.to_path_buf(), data, durability };
        let job = match &self.tx {
            Some(tx) => match tx.send(job) {
                Ok(()) => return,
                Err(e) => e.into_inner(),
            },
            None => job,
        };
        if let Job::Write { path, data, durability } = job {
            write_logged(&path, &data, durability);
        }
    }

    /// Waits until everything queued so far is written, or failed again after a retry (or
    /// `timeout` passed). Returns `false` on timeout.
    pub fn flush(&self, timeout: Duration) -> bool {
        let Some(tx) = &self.tx else { return true };
        let (done_tx, done_rx) = crossbeam_channel::bounded(1);
        if tx.send(Job::Flush(done_tx)).is_err() {
            return true;
        }
        done_rx.recv_timeout(timeout).is_ok()
    }
}

fn write_logged(path: &Path, data: &[u8], durability: Durability) {
    if let Err(e) = write_atomic(path, data, durability) {
        tracing::warn!(path = %path.display(), error = %e, "cannot write state file");
    }
}

/// A write that failed: the data, its durability and when it was tried last.
type Failed = (Vec<u8>, Durability, Instant);

fn run(rx: &Receiver<Job>) {
    // The latest version of each file whose write failed, retried until it succeeds or a newer
    // version replaces it.
    let mut failed: BTreeMap<PathBuf, Failed> = BTreeMap::new();
    loop {
        let first = if failed.is_empty() {
            match rx.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        } else {
            match rx.recv_timeout(RETRY_INTERVAL) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        // Coalesce: only the latest version of each file is written.
        let mut pending: BTreeMap<PathBuf, (Vec<u8>, Durability)> = BTreeMap::new();
        let mut waiters = Vec::new();
        let mut next = first;
        while let Some(job) = next {
            match job {
                Job::Write { path, data, durability } => {
                    let earlier = pending.get(&path).map(|(_, d)| *d).or_else(|| failed.get(&path).map(|(_, d, _)| *d));
                    let durability =
                        if earlier == Some(Durability::Durable) { Durability::Durable } else { durability };
                    pending.insert(path, (data, durability));
                }
                Job::Flush(done) => waiters.push(done),
            }
            next = rx.try_recv().ok();
        }
        let now = Instant::now();
        let retry_all = !waiters.is_empty();
        let due: Vec<PathBuf> = failed
            .iter()
            .filter(|(path, (_, _, at))| {
                !pending.contains_key(*path) && (retry_all || now.duration_since(*at) >= RETRY_INTERVAL)
            })
            .map(|(path, _)| path.clone())
            .collect();
        for path in due {
            if let Some((data, durability, _)) = failed.remove(&path) {
                pending.insert(path, (data, durability));
            }
        }
        for (path, (data, durability)) in pending {
            let retried = failed.remove(&path).is_some();
            match write_atomic(&path, &data, durability) {
                Ok(()) if retried => {
                    tracing::info!(path = %path.display(), "state file written after an earlier failure")
                }
                Ok(()) => {}
                Err(e) => {
                    if retried {
                        tracing::debug!(path = %path.display(), error = %e, "state file still cannot be written");
                    } else {
                        tracing::warn!(path = %path.display(), error = %e, "cannot write state file; retrying");
                    }
                    failed.insert(path, (data, durability, now));
                }
            }
        }
        for w in waiters {
            let _ = w.send(());
        }
    }
}

/// A temporary file next to `path`, unique within the process (the writer thread and a
/// synchronous save may write the same file at the same time).
fn temp_path(path: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = path.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
    name.push(format!(".{}-{n}.tmp", std::process::id()));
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
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "no temporary files are left");
        fs::remove_dir_all(d).unwrap();
    }

    /// P8-N3: temporary files a process left behind are removed; other files stay.
    #[test]
    fn stale_temporary_files_are_removed() {
        let d = dir("stale");
        fs::create_dir_all(&d).unwrap();
        let path = d.join("community-rules.json");
        for name in ["community-rules.json.123-0.tmp", "community-rules.json.9-17.tmp"] {
            fs::write(d.join(name), b"x").unwrap();
        }
        let keep = [
            "community-rules.json",
            "community-rules.json.x-1.tmp",
            "other.json.1-1.tmp",
            "community-rules.json.1-.tmp",
        ];
        for name in keep {
            fs::write(d.join(name), b"x").unwrap();
        }
        assert_eq!(remove_stale_temp_files(&path), 2);
        let mut left: Vec<String> =
            fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort_unstable();
        let mut keep = keep.map(str::to_owned).to_vec();
        keep.sort_unstable();
        assert_eq!(left, keep);
        assert_eq!(remove_stale_temp_files(&d.join("missing").join("x.json")), 0);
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

    #[test]
    fn writer_writes_the_latest_version_and_flushes() {
        let d = dir("writer");
        let path = d.join("state.json");
        let w = Writer::spawn();
        for i in 0..100u32 {
            w.save(&path, &i, Durability::Process);
        }
        assert!(w.flush(Duration::from_secs(10)));
        assert_eq!(load_json::<u32>(&path).unwrap(), Some(99));
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "no temporary files are left");

        // A write that fails is retried (here by the flush) once the obstacle is gone.
        fs::remove_file(&path).unwrap();
        fs::create_dir_all(path.join("blocker")).unwrap();
        w.save(&path, &100u32, Durability::Process);
        assert!(w.flush(Duration::from_secs(10)), "a failed write does not block a flush");
        assert!(path.is_dir());
        fs::remove_dir_all(&path).unwrap();
        assert!(w.flush(Duration::from_secs(10)));
        assert_eq!(load_json::<u32>(&path).unwrap(), Some(100));

        let inline = Writer { tx: None };
        inline.save(&path, &7u32, Durability::Durable);
        assert!(inline.flush(Duration::from_millis(1)));
        assert_eq!(load_json::<u32>(&path).unwrap(), Some(7));
        fs::remove_dir_all(d).unwrap();
    }
}
