//! The area "Credentials" (System › Credentials): the Windows Credential Manager entries of
//! Tessera's app list for Castellan (see [`tessera_config::credentials`]), whether each one is
//! present, and a value stored by hand for one of them.
//!
//! The list is the one the daemon writes for the saved configuration
//! ([`tessera_config::credentials::app_list`]); the purposes are in English, like the rest of the
//! settings. A value is stored only under a name of that list ([`store`] checks it, whatever the
//! user interface offered): a generic credential with the user `latinum` and the value in
//! UTF-16LE, the shared rule of the Latinum applications. Values are never read back or shown;
//! the page only asks whether an entry exists.
//!
//! The store is a trait, so that the logic is tested with a fake one; the real one is
//! [`crate::platform::SystemCredentials`] (Windows only).

use std::fmt;
use std::path::Path;

use tessera_config::Config;
use tessera_config::credentials::{self as rule, AppListEntry};

/// The Windows Credential Manager, or a fake one in tests.
pub trait CredentialStore {
    /// Whether the generic credential `target` exists (its value is not read into the caller).
    ///
    /// # Errors
    /// The store cannot be asked.
    fn exists(&self, target: &str) -> Result<bool, String>;

    /// Writes the generic credential `target` with the user [`rule::CREDMAN_USER`] and `value` as
    /// UTF-16LE ([`SecretValue::utf16le`]), replacing an existing one.
    ///
    /// # Errors
    /// The store refused it.
    fn write(&self, target: &str, value: &SecretValue) -> Result<(), String>;
}

/// A value typed for an entry. It never appears in debug output or logs, and its memory is
/// overwritten when it is dropped.
#[derive(Clone, Default)]
pub struct SecretValue(String);

impl SecretValue {
    /// A value typed by the user.
    #[must_use]
    pub const fn new(text: String) -> Self {
        Self(text)
    }

    /// The text field edits this.
    pub const fn text_mut(&mut self) -> &mut String {
        &mut self.0
    }

    /// Whether nothing but white space was typed.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.0.trim().is_empty()
    }

    /// The value as the Credential Manager stores it: UTF-16LE, without a line ending at the end
    /// (a pasted value often brings one).
    #[must_use]
    pub fn utf16le(&self) -> Vec<u8> {
        self.0.trim_end_matches(['\r', '\n']).encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// Overwrites the text and empties it.
    pub fn wipe(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&bytes);
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(…)")
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// Whether an entry is in the Credential Manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryState {
    /// It exists (its value is not looked at).
    Present,
    /// It does not exist.
    Missing,
    /// The Credential Manager cannot be asked: why.
    Unknown(String),
}

/// One row of the area: an entry of the app list and its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The entry's name in the Credential Manager (`apps/server/argocd/api-tessera/TOKEN`).
    pub target: String,
    /// Its field in Vault (`apps/server/argocd/api-tessera#TOKEN`).
    pub source: String,
    /// What Tessera uses it for (`Argo CD: token`).
    pub purpose: String,
    pub state: EntryState,
}

/// The app list of `config`, as the daemon writes it (purposes in English).
#[must_use]
pub fn app_list(config: &Config) -> Vec<AppListEntry> {
    rule::app_list(rule::needed(config, false)).list.credentials
}

/// The app list of the saved configuration `config_path` (with the machine files, as the daemon
/// loads it; a file that does not load gives the list of what the daemon falls back to).
#[must_use]
pub fn app_list_of_file(config_path: &Path) -> Vec<AppListEntry> {
    let (loaded, error) = tessera_config::load_with_fallback(Some(config_path));
    if let Some(e) = error {
        tracing::debug!("the configuration does not load completely; the credentials follow the fallback: {e}");
    }
    app_list(&loaded.config)
}

/// The rows of `list` with the state of each entry in `store`.
#[must_use]
pub fn rows(store: &dyn CredentialStore, list: &[AppListEntry]) -> Vec<Row> {
    list.iter()
        .map(|e| Row {
            target: e.target.clone(),
            source: format!("{}/{}#{}", e.mount, e.path, e.field),
            purpose: e.purpose.clone(),
            state: match store.exists(&e.target) {
                Ok(true) => EntryState::Present,
                Ok(false) => EntryState::Missing,
                Err(error) => EntryState::Unknown(error),
            },
        })
        .collect()
}

/// Why a value was not stored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// The name is not on Tessera's app list.
    #[error("{0} is not an entry Tessera reads; only the entries of its list can be stored here")]
    NotListed(String),
    /// Nothing was typed.
    #[error("the value is empty")]
    Empty,
    /// The Credential Manager refused it.
    #[error("the Credential Manager did not store {target}: {reason}")]
    Store {
        /// The entry.
        target: String,
        /// Why.
        reason: String,
    },
}

/// Stores `value` under `target`, but only if `target` is a name of `list` (exactly as listed).
///
/// # Errors
/// See [`StoreError`]; nothing is written then.
pub fn store(
    store: &dyn CredentialStore,
    list: &[AppListEntry],
    target: &str,
    value: &SecretValue,
) -> Result<(), StoreError> {
    if !list.iter().any(|e| e.target == target) {
        return Err(StoreError::NotListed(target.to_owned()));
    }
    if value.is_blank() {
        return Err(StoreError::Empty);
    }
    store.write(target, value).map_err(|reason| StoreError::Store { target: target.to_owned(), reason })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    /// A Credential Manager in memory: entries and the values written (as UTF-16LE).
    #[derive(Default)]
    struct FakeStore {
        entries: RefCell<BTreeMap<String, Vec<u8>>>,
        broken: bool,
    }

    impl CredentialStore for FakeStore {
        fn exists(&self, target: &str) -> Result<bool, String> {
            if self.broken {
                return Err("access denied".into());
            }
            Ok(self.entries.borrow().contains_key(target))
        }
        fn write(&self, target: &str, value: &SecretValue) -> Result<(), String> {
            if self.broken {
                return Err("access denied".into());
            }
            self.entries.borrow_mut().insert(target.to_owned(), value.utf16le());
            Ok(())
        }
    }

    fn tiles() -> Config {
        tessera_config::parse_str(
            "[wallpaper]\nenabled = true\n\
             [[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://argocd.example.internal\"\n\
             [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://gatus.example.internal\"\n\
             [[wallpaper.widgets]]\nkind = \"glances\"\nurl = \"https://glances.example.internal\"\n",
            "test",
        )
        .unwrap()
    }

    #[test]
    fn the_rows_are_the_app_list_with_their_state() {
        let store = FakeStore::default();
        store.entries.borrow_mut().insert("apps/server/argocd/api-tessera/TOKEN".into(), Vec::new());
        let found = rows(&store, &app_list(&tiles()));
        let targets: Vec<&str> = found.iter().map(|r| r.target.as_str()).collect();
        assert_eq!(
            targets,
            ["apps/server/argocd/api-tessera/TOKEN", "apps/server/gatus/api-tessera/TOKEN", "latinum/github/releases"],
            "glances has no credential; the update token is always there"
        );
        assert_eq!(found[0].state, EntryState::Present);
        assert_eq!(found[0].source, "apps/server/argocd/api-tessera#TOKEN");
        assert_eq!(found[0].purpose, "Argo CD: token");
        assert_eq!(found[1].state, EntryState::Missing);
        assert_eq!(found[2].source, "apps/extern/github/latinum-releases-read#TOKEN");

        let broken = FakeStore { broken: true, ..FakeStore::default() };
        assert!(rows(&broken, &app_list(&tiles())).iter().all(|r| matches!(r.state, EntryState::Unknown(_))));
    }

    /// Only names of the app list are written, exactly as listed, and never an empty value.
    #[test]
    fn only_listed_names_are_stored() {
        let store = FakeStore::default();
        let list = app_list(&tiles());
        let value = SecretValue::new("s3cret\r\n".into());
        assert_eq!(store_ok(&store, &list, "apps/server/gatus/api-tessera/TOKEN", &value), Ok(()));
        let written = store.entries.borrow().get("apps/server/gatus/api-tessera/TOKEN").cloned().unwrap();
        let expected: Vec<u8> = "s3cret".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(written, expected, "UTF-16LE without the line ending");

        for name in
            ["apps/server/komodo/api-tessera/API_KEY", "APPS/server/gatus/api-tessera/TOKEN", "scry/vault/secretid", ""]
        {
            assert_eq!(store_ok(&store, &list, name, &value), Err(StoreError::NotListed(name.to_owned())), "{name}");
        }
        assert_eq!(
            store_ok(&store, &list, "latinum/github/releases", &SecretValue::new(" \n".into())),
            Err(StoreError::Empty)
        );
        assert_eq!(store.entries.borrow().len(), 1, "nothing else was written");

        let broken = FakeStore { broken: true, ..FakeStore::default() };
        assert!(matches!(store_ok(&broken, &list, "latinum/github/releases", &value), Err(StoreError::Store { .. })));
    }

    fn store_ok(s: &FakeStore, list: &[AppListEntry], target: &str, value: &SecretValue) -> Result<(), StoreError> {
        store(s, list, target, value)
    }

    /// A tile that is switched off, or a wallpaper that is off, takes its entry off the list:
    /// it can no longer be stored.
    #[test]
    fn disabled_tiles_leave_the_list() {
        let mut config = tiles();
        config.wallpaper.widgets[0].enabled = false;
        let list = app_list(&config);
        assert!(!list.iter().any(|e| e.target.contains("argocd")));
        let store = FakeStore::default();
        let value = SecretValue::new("x".into());
        assert!(matches!(
            store_ok(&store, &list, "apps/server/argocd/api-tessera/TOKEN", &value),
            Err(StoreError::NotListed(_))
        ));
        config.wallpaper.enabled = false;
        assert_eq!(app_list(&config).len(), 1, "the update token alone");
    }

    #[test]
    fn values_stay_hidden() {
        let mut value = SecretValue::new("hunter2".into());
        assert_eq!(format!("{value:?}"), "SecretValue(…)");
        assert!(!format!("{:?}", Some(value.clone())).contains("hunter2"));
        value.text_mut().push('!');
        value.wipe();
        assert!(value.is_blank());
        assert!(value.utf16le().is_empty());
    }

    /// The list of a saved file is the one of its configuration.
    #[test]
    fn the_list_of_a_file_follows_the_file() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-credentials-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tessera.toml");
        std::fs::write(
            &path,
            "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"komodo\"\nurl = \"https://komodo.example.internal\"\n",
        )
        .unwrap();
        let targets: Vec<String> = app_list_of_file(&path).into_iter().map(|e| e.target).collect();
        assert_eq!(
            targets,
            [
                "apps/server/komodo/api-tessera/API_KEY",
                "apps/server/komodo/api-tessera/API_SECRET",
                "latinum/github/releases"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
