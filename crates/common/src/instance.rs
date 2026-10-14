//! Single instance guard based on an exclusive lock of a per-user lock file.
//!
//! The lock is released by the operating system when the process exits, even after a crash, so
//! there are no stale locks.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::PathBuf;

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
    let dir = tessera_config::paths::data_dir().join("locks");
    let path = dir.join(format!("{app}.lock"));
    let io_err = |source| InstanceError::Io { path: path.clone(), source };
    std::fs::create_dir_all(&dir).map_err(io_err)?;
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(io_err)?;
    match file.try_lock() {
        Ok(()) => Ok(InstanceGuard { _file: file, path }),
        Err(std::fs::TryLockError::WouldBlock) => Err(InstanceError::AlreadyRunning(app.to_owned())),
        Err(std::fs::TryLockError::Error(e)) => Err(io_err(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_fails() {
        let app = format!("tessera-test-{}", std::process::id());
        let first = acquire(&app).unwrap();
        assert!(matches!(acquire(&app), Err(InstanceError::AlreadyRunning(_))));
        drop(first);
        assert!(acquire(&app).is_ok());
    }
}
