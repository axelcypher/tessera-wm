//! The boundary to the other Tessera crates that are still evolving.
//!
//! * [`config`] is the only module that calls `tessera_config` (paths, layers, validation,
//!   schema, hotkey parsing, komorebi migration, file watching, logging setup).
//! * [`ipc`] is the only module that calls `tessera_ipc` (daemon status, state snapshot,
//!   commands, FX package lists).
//! * [`usb`] is the only module that calls `tessera_rgb` (the recognised USB devices, only
//!   listed, never opened).
//!
//! Everything else in the crate works with TOML value trees and the small types defined in
//! these modules, so API changes of the configuration or IPC crates only touch these files.

pub mod config;
pub mod ipc;
pub mod usb;
