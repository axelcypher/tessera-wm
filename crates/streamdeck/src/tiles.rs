//! The tiles the keys can show: the status tiles of Tessera's configuration
//! (`[[wallpaper.widgets]]`), read from the same files as Tessera (`tessera.toml` and the machine
//! files), and noticed again when one of them changes.
//!
//! Every status tile with a usable `url` is offered, also one with `enabled = false` or on another
//! monitor: those settings are about the wallpaper. Keys name their tile by [`tile_name`]; of two
//! tiles with the same name the first one counts.
//!
//! Tessera's own app list for Castellan names only the entries of the tiles on a switched-on
//! wallpaper. So that Castellan also fills those of tiles that are only on keys, the plugin keeps
//! its own list, `%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json` ([`APP`]), with the
//! entries of every tile it offers ([`TileSource::publish`]).
//!
//! [`tile_name`]: tessera_config::widget::WallpaperWidget::tile_name

use std::path::PathBuf;
use std::time::SystemTime;

use tessera_config::credentials::{self, Written};
use tessera_config::widget::WallpaperWidget;
use tessera_config::{LoadOptions, Sources, load_from_with_fallback, paths};
use tessera_homelab::TileQuery;

/// The plugin's name in its app list for Castellan (and of the file, `tessera-streamdeck.json`).
pub const APP: &str = "tessera-streamdeck";
/// The plugin's display name in its app list.
pub const DISPLAY_NAME: &str = "Tessera Stream Deck";

/// The tiles of a configuration and why it could not be read completely.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Loaded {
    /// The status tiles with a usable `url`, in the order of the configuration.
    pub tiles: Vec<WallpaperWidget>,
    /// Why the configuration could not be applied (then `tiles` come from what could be read, or
    /// are empty).
    pub error: Option<String>,
}

/// Where the tiles come from.
pub trait TileSource {
    /// Reads the tiles.
    fn load(&self) -> Loaded;

    /// A value that changes when the files change (modification times and sizes).
    fn stamp(&self) -> Vec<Option<(SystemTime, u64)>>;

    /// Keeps the app list for Castellan in step with `loaded` (purposes in German or English).
    /// A configuration that could not be read completely leaves the list as it is.
    fn publish(&self, loaded: &Loaded, german: bool);
}

/// The status tiles among `widgets` that can be fetched.
#[must_use]
pub fn status_tiles(widgets: &[WallpaperWidget]) -> Vec<WallpaperWidget> {
    widgets.iter().filter(|w| w.is_tile() && TileQuery::of(w).is_some()).cloned().collect()
}

/// Tessera's configuration files at their standard places.
#[derive(Debug, Clone)]
pub struct TesseraConfig {
    sources: Sources,
    /// The plugin's app list (`None`: none is written).
    app_list: Option<PathBuf>,
}

impl TesseraConfig {
    /// The files Tessera reads (`%APPDATA%\Tessera\tessera.toml` and the machine files), and the
    /// app list beside Tessera's (`%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json`).
    #[must_use]
    pub fn standard() -> Self {
        let app_list = paths::credential_list_file().map(|p| p.with_file_name(format!("{APP}.json")));
        Self { sources: Sources::standard(None), app_list }
    }

    /// Other files (tests); `app_list` is where the app list goes.
    #[must_use]
    pub fn with(sources: Sources, app_list: Option<PathBuf>) -> Self {
        Self { sources, app_list }
    }

    /// The files, whether they exist or not.
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.sources.paths()
    }
}

impl TileSource for TesseraConfig {
    fn load(&self) -> Loaded {
        let (loaded, error) = load_from_with_fallback(&self.sources, &LoadOptions::standard());
        Loaded { tiles: status_tiles(&loaded.config.wallpaper.widgets), error }
    }

    fn stamp(&self) -> Vec<Option<(SystemTime, u64)>> {
        self.sources
            .paths()
            .iter()
            .map(|p| std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len()))))
            .collect()
    }

    fn publish(&self, loaded: &Loaded, german: bool) {
        let Some(path) = &self.app_list else { return };
        if loaded.error.is_some() {
            return;
        }
        let built = credentials::app_list_of(APP, DISPLAY_NAME, credentials::tile_needed(&loaded.tiles, german));
        if !built.left_out.is_empty() {
            tracing::warn!(left_out = ?built.left_out, "the app list for Castellan is full");
        }
        match credentials::write_app_list(path, &built.bytes) {
            Ok(Written::Written) => {
                tracing::info!(entries = built.list.credentials.len(), "app list for Castellan written")
            }
            Ok(Written::Unchanged) => {}
            Err(e) => tracing::warn!(path = %path.display(), "cannot write the app list for Castellan: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use tessera_config::widget::WidgetKind;

    use super::*;

    #[test]
    fn only_status_tiles_with_a_usable_address_are_offered() {
        let tile = |kind, url: &str, enabled| WallpaperWidget { kind, url: url.into(), enabled, ..Default::default() };
        let widgets = vec![
            tile(WidgetKind::Gatus, "https://gatus.example.internal", true),
            tile(WidgetKind::Komodo, "https://komodo.example.internal", false),
            tile(WidgetKind::Lyrics, "", true),
            tile(WidgetKind::ArgoCd, "not an address", true),
            tile(WidgetKind::BackupUi, "https://user:pw@backup.example.internal", true),
        ];
        let kinds: Vec<_> = status_tiles(&widgets).iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [WidgetKind::Gatus, WidgetKind::Komodo]);
    }

    #[test]
    fn the_tiles_are_read_from_the_configuration_and_changes_are_noticed() {
        let dir = std::env::temp_dir().join(format!("tessera-streamdeck-tiles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let user = dir.join("tessera.toml");
        std::fs::write(
            &user,
            "[[wallpaper.widgets]]\nkind = \"gatus\"\nname = \"Gatus\"\nurl = \"https://gatus.example.internal\"\n",
        )
        .unwrap();
        let list = dir.join("credentials").join("tessera-streamdeck.json");
        let config = TesseraConfig::with(
            Sources { machine_defaults: None, user: user.clone(), policy: None },
            Some(list.clone()),
        );
        let loaded = config.load();
        assert_eq!(loaded.error, None);
        assert_eq!(loaded.tiles.len(), 1);
        assert_eq!(loaded.tiles[0].tile_name(), "Gatus");
        config.publish(&loaded, true);
        let written = credentials::parse_app_list(&std::fs::read(&list).unwrap()).unwrap();
        assert_eq!(written.app, "tessera-streamdeck");
        let targets: Vec<&str> = written.credentials.iter().map(|e| e.target.as_str()).collect();
        assert_eq!(targets, ["apps/server/gatus/api-tessera/TOKEN"], "the tile's standard entry, no update token");
        assert_eq!(written.credentials[0].purpose, "Gatus: Token");
        let before = config.stamp();
        std::fs::write(
            &user,
            "[[wallpaper.widgets]]\nkind = \"komodo\"\nurl = \"https://komodo.example.internal\"\n# x\n",
        )
        .unwrap();
        assert_ne!(config.stamp(), before, "the size changed");
        assert_eq!(config.load().tiles[0].kind, WidgetKind::Komodo);
        std::fs::write(&user, "[[wallpaper.widgets]]\nkind = 5\n").unwrap();
        let broken = config.load();
        assert!(broken.error.is_some(), "a broken file is reported");
        let before = std::fs::read(&list).unwrap();
        config.publish(&broken, true);
        assert_eq!(std::fs::read(&list).unwrap(), before, "a broken file leaves the list as it is");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
