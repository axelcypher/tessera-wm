//! The plugin's app list for Castellan: `%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json`
//! ([`APP`]), with the entries of the Windows Credential Manager that the tiles set up on keys
//! read (their standard entries and `vault:` references; never the update token, the plugin does
//! not update itself). Castellan fills those entries from Vault. The list holds names and Vault
//! paths, never values; it is written only when its content changes.

use std::path::PathBuf;

use tessera_config::credentials::{self, Written};
use tessera_config::paths;
use tessera_config::widget::WallpaperWidget;

/// The plugin's name in its app list for Castellan (and of the file, `tessera-streamdeck.json`).
pub const APP: &str = "tessera-streamdeck";
/// The plugin's display name in its app list.
pub const DISPLAY_NAME: &str = "Tessera Stream Deck";

/// Where the entries of the tiles go.
pub trait AppList {
    /// Keeps the list in step with `tiles` (purposes in German or English).
    fn publish(&self, tiles: &[WallpaperWidget], german: bool);
}

/// The app list file.
#[derive(Debug, Clone)]
pub struct CastellanList {
    /// The file (`None`: nothing is written).
    path: Option<PathBuf>,
}

impl CastellanList {
    /// The list beside the other Latinum lists
    /// (`%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json`).
    #[must_use]
    pub fn standard() -> Self {
        Self { path: paths::credential_list_file().map(|p| p.with_file_name(format!("{APP}.json"))) }
    }

    /// Another file (tests).
    #[must_use]
    pub const fn at(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }
}

impl AppList for CastellanList {
    fn publish(&self, tiles: &[WallpaperWidget], german: bool) {
        let Some(path) = &self.path else { return };
        let built = credentials::app_list_of(APP, DISPLAY_NAME, credentials::tile_needed(tiles, german));
        if !built.left_out.is_empty() {
            tracing::warn!(left_out = ?built.left_out, "the app list for Castellan is full");
        }
        match credentials::write_app_list(path, &built.bytes) {
            Ok(Written::Written) => {
                tracing::info!(entries = built.list.credentials.len(), "app list for Castellan written");
            }
            Ok(Written::Unchanged) => {}
            Err(e) => tracing::warn!(path = %path.display(), "cannot write the app list for Castellan: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::protocol::Settings;
    use crate::setup;

    #[test]
    fn the_list_names_the_entries_of_the_tiles_and_is_written_on_change_only() {
        let dir = std::env::temp_dir().join(format!("tessera-streamdeck-applist-{}", std::process::id()));
        let path = dir.join("credentials").join("tessera-streamdeck.json");
        let list = CastellanList::at(path.clone());
        let gatus =
            setup::tile(&Settings::of(&json!({"kind": "gatus", "url": "https://gatus.example.internal"}))).unwrap();
        list.publish(std::slice::from_ref(&gatus), true);
        let written = credentials::parse_app_list(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written.app, "tessera-streamdeck");
        let targets: Vec<&str> = written.credentials.iter().map(|e| e.target.as_str()).collect();
        assert_eq!(targets, ["apps/server/gatus/api-tessera/TOKEN"], "the tile's standard entry, no update token");
        assert_eq!(written.credentials[0].purpose, "Gatus: Token");
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        list.publish(&[gatus], true);
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified, "unchanged: not written");
        list.publish(&[], true);
        assert!(credentials::parse_app_list(&std::fs::read(&path).unwrap()).unwrap().credentials.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
