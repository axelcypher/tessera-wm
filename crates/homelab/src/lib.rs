//! # tessera-homelab
//!
//! The homelab *status tiles* of Tessera's wallpaper (`[[wallpaper.widgets]]` of the kinds
//! `kubernetes`, `glances`, `crontab-ui`, `backup-ui`, `gatus`, `argocd` and `komodo`): one tile
//! per widget, each placed freely, after the info bar of the homelab's homepage.
//!
//! * [`fetch`]: what a widget asks its system ([`TileQuery`]), the requests with their
//!   credentials, and [`fetch_tile`], which turns the answers into [`TileData`] ([`data`]).
//! * [`source`]: the thread that fetches every planned query at its `refresh` interval while the
//!   tiles are visible ([`TileThread`]).
//! * [`view`]: the lines a tile shows (values, labels, bars and their tones) in German or
//!   English; [`layout`]: the shapes in pixels, drawn by `tessera-fx` (Direct2D) and by the
//!   preview of the settings application (egui); [`tile`]: both for a widget and its latest
//!   result, and example figures for the preview.
//! * On Windows, `win` has the transport (WinHTTP with the system's proxy and certificate
//!   store), the secret store (Windows Credential Manager and environment variables) and the
//!   display language ([`system_lang`]).
//!
//! Secrets never reach the configuration (only references or the standard entries,
//! [`tessera_config::secret`], [`tessera_config::credentials`]), a log, an error message or the
//! status. They are read from the Windows Credential Manager and the environment, never from
//! Vault.

pub mod data;
pub mod fetch;
pub mod layout;
pub mod source;
pub mod tile;
pub mod view;
#[cfg(windows)]
mod win;

#[cfg(test)]
mod app_list_match;
#[cfg(test)]
mod review_p9a18;
#[cfg(test)]
mod review_p9a19;
#[cfg(test)]
mod review_p9a21;

pub use data::TileData;
pub use fetch::{
    Fetch, SecretError, Secrets, Target, TileError, TileQuery, Unusable, credential_state, credential_value,
    decode_credential, fetch_tile,
};
pub use source::{TileResult, TileSink, TileThread};
pub use tile::{sample, tile_body, tile_layout, tile_layout_in};
pub use view::{Lang, TileView};
#[cfg(windows)]
pub use win::{SystemSecrets, WinHttp};

use tessera_config::widget::TileLanguage;

/// The language Windows shows (German or English).
#[must_use]
pub fn system_lang() -> Lang {
    #[cfg(windows)]
    {
        win::display_lang()
    }
    #[cfg(not(windows))]
    {
        let lang = std::env::var("LANG").unwrap_or_default();
        if lang.starts_with("de") { Lang::De } else { Lang::En }
    }
}

/// The language of a widget's labels: its `language`, `auto` following Windows.
#[must_use]
pub fn lang_of(language: TileLanguage) -> Lang {
    match language {
        TileLanguage::De => Lang::De,
        TileLanguage::En => Lang::En,
        TileLanguage::Auto => system_lang(),
    }
}
