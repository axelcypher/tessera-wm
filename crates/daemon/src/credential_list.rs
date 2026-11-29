//! Tessera's app list for Castellan (`%LOCALAPPDATA%\Latinum\credentials\tessera.json`): the
//! Credential Manager entries Tessera reads under the rule shared by the Latinum applications
//! (see [`tessera_config::credentials`]).
//!
//! The daemon writes it, because it is the one process of Tessera that always runs, reads the
//! update token itself and applies every configuration change (at the start and after each
//! reload); the FX service, which reads the tiles' entries, starts only with the wallpaper or
//! RGB. The list follows the applied configuration: one that is refused leaves it as it is.
//!
//! The manager only builds the bytes ([`CredentialList::publish`]); a thread of its own writes
//! them, so the manager never waits for the disk. Content is handed over unless it is both the
//! content last handed over and the content last written successfully, and the writer touches
//! the file only when its content differs ([`tessera_config::credentials::write_app_list`]:
//! atomic, one more attempt after 250 ms). Errors are only logged; Tessera runs on without the
//! list. A list that could not be written is tried once more after [`RETRY_LATER`] (unless a
//! newer one comes first), and again at the next publication, even with the same content; there
//! is no loop of attempts.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tessera_config::Config;
use tessera_config::credentials::{self, Written};

/// How long the writer waits before it tries a list that could not be written once more
/// (Castellan may hold the file open a little longer than the 250 ms of the second attempt).
pub const RETRY_LATER: Duration = Duration::from_secs(5);

/// Where the app list goes and in which language its purposes are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialListOptions {
    /// The file (`%LOCALAPPDATA%\Latinum\credentials\tessera.json`).
    pub path: PathBuf,
    /// Write the purposes in German (Windows shows German), else in English.
    pub german: bool,
}

/// The content the file holds as far as the writer knows: set after a successful write, cleared
/// after a failed one.
type WrittenContent = Arc<Mutex<Option<Vec<u8>>>>;

/// Builds the app list of each applied configuration and hands changed content to the writer
/// thread.
#[derive(Debug)]
pub struct CredentialList {
    options: CredentialListOptions,
    /// The content last handed to the writer.
    sent: Option<Vec<u8>>,
    /// The content last written successfully (shared with the writer).
    written: WrittenContent,
    /// The writer thread, started with the first list.
    tx: Option<Sender<Vec<u8>>>,
    /// The pause before the writer's later attempt ([`RETRY_LATER`]).
    retry_later: Duration,
}

impl CredentialList {
    /// A list for `options`; nothing is written before [`Self::publish`].
    #[must_use]
    pub fn new(options: CredentialListOptions) -> Self {
        Self::with_retry(options, RETRY_LATER)
    }

    /// [`Self::new`] with another pause before the later attempt.
    fn with_retry(options: CredentialListOptions, retry_later: Duration) -> Self {
        Self { options, sent: None, written: Arc::default(), tx: None, retry_later }
    }

    /// The bytes of the app list of `config` and the entries left out over its limits.
    #[must_use]
    pub fn build(config: &Config, german: bool) -> (Vec<u8>, Vec<String>) {
        let built = credentials::app_list(credentials::needed(config, german));
        (built.bytes, built.left_out)
    }

    /// Writes the app list of `config` unless the file already has it: the content was handed
    /// over last and written successfully. After a failed write the same content is handed over
    /// again.
    pub fn publish(&mut self, config: &Config) {
        let (bytes, left_out) = Self::build(config, self.options.german);
        if !left_out.is_empty() {
            tracing::warn!(
                left_out = ?left_out,
                "the app list for Castellan is too long; these entries are left out (fill them by hand under Settings › \
                 System › Credentials)"
            );
        }
        // Both: content handed over later than a successful write of the same bytes is still
        // queued, and it is what the file must end up with.
        let written = self.written.lock().unwrap_or_else(PoisonError::into_inner).as_ref() == Some(&bytes);
        if written && self.sent.as_ref() == Some(&bytes) {
            return;
        }
        self.sent = Some(bytes.clone());
        let bytes = match &self.tx {
            Some(tx) => match tx.send(bytes) {
                Ok(()) => return,
                Err(e) => e.into_inner(),
            },
            None => bytes,
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let path = self.options.path.clone();
        let shared = Arc::clone(&self.written);
        let retry_later = self.retry_later;
        let spawned = std::thread::Builder::new()
            .name("tessera-credentials".into())
            .spawn(move || run(&path, &rx, &shared, retry_later));
        match spawned {
            Ok(_) => {
                let _ = tx.send(bytes);
                self.tx = Some(tx);
            }
            Err(e) => {
                tracing::warn!("cannot start the writer of the app list; writing it here: {e}");
                write(&self.options.path, &bytes, &self.written);
            }
        }
    }
}

/// The writer thread: writes the newest list it was given (lists that queued up meanwhile are
/// skipped), until the [`CredentialList`] is dropped. A list that could not be written is tried
/// once more after `retry_later`, unless a newer one comes first.
fn run(path: &Path, rx: &Receiver<Vec<u8>>, written: &WrittenContent, retry_later: Duration) {
    let mut next = rx.recv().ok();
    while let Some(mut bytes) = next.take() {
        while let Ok(newer) = rx.try_recv() {
            bytes = newer;
        }
        if write(path, &bytes, written) {
            next = rx.recv().ok();
            continue;
        }
        match rx.recv_timeout(retry_later) {
            Ok(newer) => next = Some(newer),
            Err(RecvTimeoutError::Timeout) => {
                tracing::debug!(path = %path.display(), "trying the app list for Castellan once more");
                write(path, &bytes, written);
                next = rx.recv().ok();
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Writes `bytes` and records the outcome in `written`; whether it succeeded.
fn write(path: &Path, bytes: &[u8], written: &WrittenContent) -> bool {
    let result = credentials::write_app_list(path, bytes);
    let ok = result.is_ok();
    *written.lock().unwrap_or_else(PoisonError::into_inner) = ok.then(|| bytes.to_vec());
    match result {
        Ok(Written::Written) => tracing::info!(path = %path.display(), "app list for Castellan written"),
        Ok(Written::Unchanged) => tracing::debug!(path = %path.display(), "app list for Castellan is up to date"),
        Err(e) => tracing::warn!(path = %path.display(), error = %e, "cannot write the app list for Castellan"),
    }
    ok
}

#[cfg(test)]
#[path = "review_p9a19.rs"]
mod review_p9a19;

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn wait_for(path: &std::path::Path, expected: &[u8]) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if std::fs::read(path).is_ok_and(|b| b == expected) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Waits until the writer reports `expected` as written.
    fn wait_written(list: &CredentialList, expected: &[u8]) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if list.written.lock().unwrap().as_deref() == Some(expected) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// A folder for one test, with the list's path below `Latinum` and a blocker: a file named
    /// `Latinum`, so that no folder can be created there and every write fails.
    fn blocked(test: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("tessera-credential-list-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("Latinum");
        std::fs::write(&blocker, b"in the way").unwrap();
        let path = blocker.join("credentials").join("tessera.json");
        (dir, blocker, path)
    }

    /// Finding P9v18-N2: a list that could not be written is handed over again at the next
    /// publication, even with the same content (it was not taken as written).
    #[test]
    fn a_failed_write_is_tried_again_at_the_next_publication() {
        let (dir, blocker, path) = blocked("again");
        // No later attempt within the test: only the next publication can write it.
        let mut list = CredentialList::with_retry(
            CredentialListOptions { path: path.clone(), german: false },
            Duration::from_secs(600),
        );
        let config = Config::default();
        let (bytes, _) = CredentialList::build(&config, false);
        list.publish(&config);
        // Both attempts of `write_app_list` fail (the second after 250 ms).
        std::thread::sleep(Duration::from_millis(700));
        assert!(!path.exists());
        assert_eq!(*list.written.lock().unwrap(), None, "not taken as written");
        std::fs::remove_file(&blocker).unwrap();
        list.publish(&config);
        assert!(wait_for(&path, &bytes), "the same content is written at the next publication");
        assert!(wait_written(&list, &bytes));
        drop(list);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Finding P9v18-N2: without a new publication, the writer tries a failed list once more
    /// after its pause, and only once.
    #[test]
    fn a_failed_write_is_tried_once_more_later() {
        let (dir, blocker, path) = blocked("later");
        let mut list = CredentialList::with_retry(
            CredentialListOptions { path: path.clone(), german: false },
            Duration::from_secs(1),
        );
        let config = Config::default();
        let (bytes, _) = CredentialList::build(&config, false);
        list.publish(&config);
        std::thread::sleep(Duration::from_millis(600));
        assert!(!path.exists());
        std::fs::remove_file(&blocker).unwrap();
        assert!(wait_for(&path, &bytes), "written by the later attempt");
        assert!(wait_written(&list, &bytes));
        drop(list);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A list handed over after a successful write of the same content still wins over the one
    /// queued in between: switching back and forth ends with the last configuration.
    #[test]
    fn the_last_configuration_wins() {
        let dir = std::env::temp_dir().join(format!("tessera-credential-list-last-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("tessera.json");
        let mut list = CredentialList::new(CredentialListOptions { path: path.clone(), german: false });
        let a = Config::default();
        let b: Config = tessera_config::parse_str(
            "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://g.example.internal\"\n",
            "test",
        )
        .unwrap();
        let (bytes_a, _) = CredentialList::build(&a, false);
        list.publish(&a);
        assert!(wait_written(&list, &bytes_a));
        list.publish(&b);
        list.publish(&a);
        std::thread::sleep(Duration::from_millis(100));
        assert!(wait_for(&path, &bytes_a));
        assert!(wait_written(&list, &bytes_a));
        drop(list);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each applied configuration writes its list, in its folder (created), only when the
    /// content changes.
    #[test]
    fn the_list_follows_the_configuration() {
        let dir = std::env::temp_dir().join(format!("tessera-credential-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("Latinum").join("credentials").join("tessera.json");
        let mut list = CredentialList::new(CredentialListOptions { path: path.clone(), german: false });
        let empty = Config::default();
        list.publish(&empty);
        let (bytes, _) = CredentialList::build(&empty, false);
        assert!(wait_for(&path, &bytes));
        let parsed = credentials::parse_app_list(&bytes).unwrap();
        assert_eq!(parsed.credentials.len(), 1, "the update token alone");

        let mut tiles: Config = tessera_config::parse_str(
            "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://argocd.example.internal\"\n",
            "test",
        )
        .unwrap();
        list.publish(&tiles);
        let (bytes, _) = CredentialList::build(&tiles, false);
        assert!(wait_for(&path, &bytes));
        assert!(String::from_utf8_lossy(&bytes).contains("apps/server/argocd/api-tessera/TOKEN"));

        // The same content again, once written, is not handed over at all.
        assert!(wait_written(&list, &bytes));
        let before = list.sent.clone();
        list.publish(&tiles);
        assert_eq!(list.sent, before);
        assert_eq!(list.tx.as_ref().map(Sender::len), Some(0), "nothing queued");
        // Disabled: the entry leaves the list.
        tiles.wallpaper.widgets[0].enabled = false;
        list.publish(&tiles);
        let (bytes, _) = CredentialList::build(&tiles, false);
        assert!(wait_for(&path, &bytes));
        drop(list);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
