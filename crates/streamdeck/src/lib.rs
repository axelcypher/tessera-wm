//! # tessera-streamdeck
//!
//! The Stream Deck plugin of Tessera: the homelab status tiles of the wallpaper
//! (`[[wallpaper.widgets]]` of the kinds `kubernetes`, `glances`, `crontab-ui`, `backup-ui`,
//! `gatus`, `argocd` and `komodo`) on Stream Deck keys, one tile per key.
//!
//! The plugin is a program of its own (`tessera-streamdeck.exe`) that the Stream Deck application
//! starts; it does not need Tessera to run. It reads the tiles from Tessera's configuration
//! ([`tiles`]), fetches them itself with the code of the wallpaper (`tessera-homelab`: the same
//! requests, the same standard entries of the Windows Credential Manager, the same figures,
//! thresholds and language) and draws each key as an SVG ([`key`]).
//!
//! * [`args`]: the command line the Stream Deck application starts the plugin with.
//! * [`protocol`]: the events of the Stream Deck WebSocket API that the plugin understands and
//!   the messages it sends.
//! * [`plugin`]: the state of the keys and what to do on an event, a new result or a new
//!   configuration, without any I/O.
//! * [`run`]: the connection to the Stream Deck application and the loop that ties the source,
//!   the configuration and the plugin together.
//!
//! The plugin only reads: a short press opens the tile's page in the browser, a long press asks
//! the system again. It never changes anything in the homelab. Secrets stay in the Windows
//! Credential Manager: they never reach a key, a log, a message to the Stream Deck application or
//! its settings.

pub mod args;
pub mod key;
pub mod plugin;
pub mod protocol;
pub mod run;
pub mod tiles;
