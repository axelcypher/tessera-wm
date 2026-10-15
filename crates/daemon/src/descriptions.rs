//! File descriptions of executables (`Google Chrome` for `chrome.exe`), read on a background
//! thread.
//!
//! Application specific hotkeys can match the file description in an executable's version
//! resource (whkd's application names). Reading it touches the disk, which can take long (a
//! network drive, a disk that has to spin up), so it never happens on the manager thread: the
//! description of the focused application is read in the background as soon as its window gets
//! the focus ([`Descriptions::prefetch`]), and a hotkey waits for it only briefly
//! ([`Descriptions::get`]).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use crossbeam_channel::Sender;

/// Reads the description of an executable.
type Lookup = dyn Fn(&str) -> Option<String> + Send + Sync;

/// Upper bound of cached descriptions (the cache starts over when it is full).
const MAX_CACHED: usize = 256;

#[derive(Debug, Default)]
struct State {
    known: HashMap<String, Option<String>>,
    reading: HashSet<String>,
}

/// The cache and its reader thread.
pub struct Descriptions {
    shared: Arc<(Mutex<State>, Condvar)>,
    /// Paths to read; `None` if the thread could not be started (descriptions are read where
    /// they are asked for then).
    tx: Option<Sender<String>>,
    lookup: Arc<Lookup>,
}

impl std::fmt::Debug for Descriptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Descriptions").field("background", &self.tx.is_some()).finish_non_exhaustive()
    }
}

impl Descriptions {
    /// Starts the reader thread; `lookup` reads the description of an executable.
    pub fn spawn(lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self {
        let shared: Arc<(Mutex<State>, Condvar)> = Arc::default();
        let lookup: Arc<Lookup> = Arc::new(lookup);
        let (tx, rx) = crossbeam_channel::unbounded::<String>();
        let thread_shared = Arc::clone(&shared);
        let thread_lookup = Arc::clone(&lookup);
        let spawned = std::thread::Builder::new().name("tessera-descriptions".into()).spawn(move || {
            while let Ok(path) = rx.recv() {
                let description = thread_lookup(&path);
                let (lock, ready) = &*thread_shared;
                let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
                if state.known.len() >= MAX_CACHED {
                    state.known.clear();
                }
                state.reading.remove(&path);
                state.known.insert(path, description);
                ready.notify_all();
            }
        });
        let tx = match spawned {
            Ok(_) => Some(tx),
            Err(e) => {
                tracing::warn!(error = %e, "cannot start the description reader; reading descriptions when needed");
                None
            }
        };
        Self { shared, tx, lookup }
    }

    /// Starts reading the description of `path` unless it is known or being read.
    pub fn prefetch(&self, path: &str) {
        if path.is_empty() {
            return;
        }
        let Some(tx) = &self.tx else { return };
        let mut state = self.shared.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.known.contains_key(path) || !state.reading.insert(path.to_owned()) {
            return;
        }
        if tx.send(path.to_owned()).is_err() {
            state.reading.remove(path);
        }
    }

    /// The description of `path`, waiting at most `wait` for it to be read. `None` if the
    /// executable has none, or if it could not be read in time.
    pub fn get(&self, path: &str, wait: Duration) -> Option<String> {
        if path.is_empty() {
            return None;
        }
        if self.tx.is_none() {
            return (self.lookup)(path);
        }
        self.prefetch(path);
        let (lock, ready) = &*self.shared;
        let state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let (state, timeout) = ready
            .wait_timeout_while(state, wait, |s| !s.known.contains_key(path))
            .unwrap_or_else(PoisonError::into_inner);
        if timeout.timed_out() {
            tracing::debug!(path, "the file description was not read in time");
        }
        state.known.get(path).cloned().flatten()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn descriptions_are_read_once_in_the_background_and_waited_for_briefly() {
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&reads);
        let d = Descriptions::spawn(move |path| {
            counted.fetch_add(1, Ordering::SeqCst);
            if path.contains("slow") {
                std::thread::sleep(Duration::from_millis(300));
            }
            path.strip_suffix(".exe").map(str::to_uppercase)
        });
        d.prefetch("C:\\a.exe");
        assert_eq!(d.get("C:\\a.exe", Duration::from_secs(5)).as_deref(), Some("C:\\A"));
        assert_eq!(d.get("C:\\a.exe", Duration::ZERO).as_deref(), Some("C:\\A"), "cached");
        assert_eq!(d.get("", Duration::from_secs(5)), None);
        assert_eq!(d.get("C:\\slow.exe", Duration::from_millis(10)), None, "not waited for long");
        assert_eq!(d.get("C:\\slow.exe", Duration::from_secs(5)).as_deref(), Some("C:\\SLOW"));
        assert_eq!(reads.load(Ordering::SeqCst), 2);
    }
}
