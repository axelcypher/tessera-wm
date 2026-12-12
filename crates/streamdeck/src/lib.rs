//! # tessera-streamdeck
//!
//! A Stream Deck plugin that shows Tessera's homelab status tiles (the kinds `kubernetes`,
//! `glances`, `crontab-ui`, `backup-ui`, `gatus`, `argocd` and `komodo`) on Stream Deck keys, one
//! tile per key, on its own: it reads nothing of Tessera and does not need it to run.
//!
//! Each key is set up in the Stream Deck application (kind, address, name, column, an own link,
//! the references of its credentials), see [`setup`]. The plugin is a program of its own
//! (`tessera-streamdeck.exe`) that the Stream Deck application starts; it fetches the tiles with
//! the code of Tessera's wallpaper (`tessera-homelab`: the same requests, the same standard
//! entries of the Windows Credential Manager, the same figures, thresholds and language) and
//! draws each key as an SVG ([`key`]).
//!
//! * [`args`]: the command line the Stream Deck application starts the plugin with.
//! * [`protocol`]: the events of the Stream Deck WebSocket API that the plugin understands, the
//!   settings of a key and the messages it sends.
//! * [`setup`]: the tile the settings of a key describe, with Tessera's defaults.
//! * [`known`]: the tiles seen on keys, kept in the plugin's global settings, so that the app list
//!   also names the keys of pages that are not open.
//! * [`applist`]: the app list for Castellan, which fills the credentials the tiles read.
//! * [`plugin`]: the state of the keys and what to do on an event or a new result, without any
//!   I/O.
//! * [`run`]: the connection to the Stream Deck application and the loop that ties the source,
//!   the app list and the plugin together.
//!
//! The plugin only reads: a short press opens the tile's page in the browser, a long press asks
//! the system again. It never changes anything in the homelab. Secrets stay in the Windows
//! Credential Manager: the settings of a key hold only references (`credman:`, `env:`, `vault:`),
//! and no value ever reaches a key, a log, a message to the Stream Deck application or its
//! settings.

pub mod applist;
pub mod args;
pub mod key;
pub mod known;
pub mod plugin;
pub mod protocol;
pub mod run;
pub mod setup;
