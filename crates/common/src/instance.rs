//! Single instance guard based on an exclusive lock of a per-user lock file.
//!
//! The lock is released by the operating system when the process exits, even after a crash, so
//! there are no stale locks.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// Holds the instance lock while alive.
#[derive(Debug)]
pub struct InstanceGuard {
    _file: File,
    /// Path of the lock file.
    pub path: PathBuf,
}

/// Errors acquiring the instance lock.
#[derive(Debug, thiserror::Error)]
pub enum InstanceError {
    /// Another process holds the lock.
    #[error("another instance of {0} is already running")]
    AlreadyRunning(String),
    /// The lock file could not be created.
    #[error("cannot create lock file {path}: {source}")]
    Io {
        /// Lock file path.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: io::Error,
    },
}

/// Acquires the single instance lock for `app` (per user).
pub fn acquire(app: &str) -> Result<InstanceGuard, InstanceError> {
    acquire_in(&tessera_config::paths::data_dir().join("locks"), app)
}

/// Acquires the lock for `app` with a lock file in `dir`.
fn acquire_in(dir: &Path, app: &str) -> Result<InstanceGuard, InstanceError> {
    let path = dir.join(format!("{app}.lock"));
    let io_err = |source| InstanceError::Io { path: path.clone(), source };
    std::fs::create_dir_all(dir).map_err(io_err)?;
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(io_err)?;
    match file.try_lock() {
        Ok(()) => Ok(InstanceGuard { _file: file, path }),
        Err(std::fs::TryLockError::WouldBlock) => Err(InstanceError::AlreadyRunning(app.to_owned())),
        Err(std::fs::TryLockError::Error(e)) => Err(io_err(e)),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn second_acquire_fails() {
        // A private directory, removed afterwards: the test neither depends on nor litters the
        // real data directory.
        let dir = std::env::temp_dir().join(format!("tessera-instance-test-{}", std::process::id()));
        let first = acquire_in(&dir, "app").unwrap();
        assert!(matches!(acquire_in(&dir, "app"), Err(InstanceError::AlreadyRunning(_))));
        assert!(acquire_in(&dir, "other").is_ok(), "locks are per program");
        drop(first);
        // A process forked by another test (`exec_starts_programs`) shares the open lock file
        // until it executes its program; the lock is free again right after that.
        let deadline = Instant::now() + Duration::from_secs(5);
        let again = loop {
            match acquire_in(&dir, "app") {
                Err(InstanceError::AlreadyRunning(_)) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                other => break other,
            }
        };
        assert!(again.is_ok(), "{again:?}");
        drop(again);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
