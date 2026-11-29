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
//! them, so the manager never waits for the disk. Only content that differs from what was last
//! handed over is sent, and the writer touches the file only when its content differs
//! ([`tessera_config::credentials::write_app_list`]: atomic, one more attempt). Errors are only
//! logged; Tessera runs on without the list.

use std::path::PathBuf;

use crossbeam_channel::{Receiver, Sender};
use tessera_config::Config;
use tessera_config::credentials::{self, Written};

/// Where the app list goes and in which language its purposes are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialListOptions {
    /// The file (`%LOCALAPPDATA%\Latinum\credentials\tessera.json`).
    pub path: PathBuf,
    /// Write the purposes in German (Windows shows German), else in English.
    pub german: bool,
}

/// Builds the app list of each applied configuration and hands changed content to the writer
/// thread.
#[derive(Debug)]
pub struct CredentialList {
    options: CredentialListOptions,
    /// The content last handed to the writer.
    last: Option<Vec<u8>>,
    /// The writer thread, started with the first list.
    tx: Option<Sender<Vec<u8>>>,
}

impl CredentialList {
    /// A list for `options`; nothing is written before [`Self::publish`].
    #[must_use]
    pub const fn new(options: CredentialListOptions) -> Self {
        Self { options, last: None, tx: None }
    }

    /// The bytes of the app list of `config` and the entries left out over its limits.
    #[must_use]
    pub fn build(config: &Config, german: bool) -> (Vec<u8>, Vec<String>) {
        let built = credentials::app_list(credentials::needed(config, german));
        (built.bytes, built.left_out)
    }

    /// Writes the app list of `config` unless it has the content last written.
    pub fn publish(&mut self, config: &Config) {
        let (bytes, left_out) = Self::build(config, self.options.german);
        if !left_out.is_empty() {
            tracing::warn!(
                left_out = ?left_out,
                "the app list for Castellan is too long; these entries are left out (fill them by hand under Settings › \
                 System › Credentials)"
            );
        }
        if self.last.as_ref() == Some(&bytes) {
            return;
        }
        self.last = Some(bytes.clone());
        let bytes = match &self.tx {
            Some(tx) => match tx.send(bytes) {
                Ok(()) => return,
                Err(e) => e.into_inner(),
            },
            None => bytes,
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let path = self.options.path.clone();
        let spawned = std::thread::Builder::new().name("tessera-credentials".into()).spawn(move || run(&path, &rx));
        match spawned {
            Ok(_) => {
                let _ = tx.send(bytes);
                self.tx = Some(tx);
            }
            Err(e) => {
                tracing::warn!("cannot start the writer of the app list; writing it here: {e}");
                write(&self.options.path, &bytes);
            }
        }
    }
}

/// The writer thread: writes the newest list it was given (lists that queued up meanwhile are
/// skipped), until the [`CredentialList`] is dropped.
fn run(path: &std::path::Path, rx: &Receiver<Vec<u8>>) {
    while let Ok(mut bytes) = rx.recv() {
        while let Ok(newer) = rx.try_recv() {
            bytes = newer;
        }
        write(path, &bytes);
    }
}

fn write(path: &std::path::Path, bytes: &[u8]) {
    match credentials::write_app_list(path, bytes) {
        Ok(Written::Written) => tracing::info!(path = %path.display(), "app list for Castellan written"),
        Ok(Written::Unchanged) => tracing::debug!(path = %path.display(), "app list for Castellan is up to date"),
        Err(e) => tracing::warn!(path = %path.display(), error = %e, "cannot write the app list for Castellan"),
    }
}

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

        // The same content again is not handed over at all.
        let before = list.last.clone();
        list.publish(&tiles);
        assert_eq!(list.last, before);
        // Disabled: the entry leaves the list.
        tiles.wallpaper.widgets[0].enabled = false;
        list.publish(&tiles);
        let (bytes, _) = CredentialList::build(&tiles, false);
        assert!(wait_for(&path, &bytes));
        drop(list);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
