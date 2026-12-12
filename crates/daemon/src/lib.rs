//! # tessera-daemon
//!
//! The Tessera window manager process (`tessera.exe`).
//!
//! ## Threads
//!
//! * **Platform thread** (the main thread, Windows only): owns a hidden window and runs the
//!   message loop. It receives WinEvent notifications (window shown, hidden, destroyed,
//!   minimized, focused, moved, renamed), hotkeys, tray icon clicks, raw mouse input for focus
//!   follows mouse and system broadcasts (display changes, session lock, resume). It also owns
//!   the overlay border window. Its callbacks do no real work: they forward a [`msg::Msg`] to the
//!   manager.
//! * **Manager thread** ([`manager`]): owns the [`tessera_core::WindowManager`] state machine and
//!   applies its effects through the [`platform::Platform`] implementation. All window
//!   management decisions happen here, one message at a time.
//! * **IPC thread** ([`ipc`]): a single threaded tokio runtime serving the named pipe used by
//!   `tesserac`, the bar and the settings application. Requests are forwarded to the manager.
//! * **Mover thread** (Windows only): window animations and delayed position fix-ups after moves
//!   between monitors with different DPI ([`motion`]).
//! * **Style worker** (Windows only): changes that make Windows send messages to other
//!   applications' windows (transparency, title bars, placement, the desktop icons); a window
//!   whose application does not respond only holds up its own changes ([`style_queue`]).
//! * **Writer thread** ([`store::Writer`]): writes the state files.
//! * **Community rules thread** ([`community`]): downloads komorebi's community application
//!   rules periodically (HTTPS) and hands new versions to the manager.
//! * **Update thread** ([`updater`]): looks for a new version of Tessera periodically (HTTPS),
//!   and downloads, verifies and installs it once the user confirmed.
//! * **Credential list thread** ([`credential_list`]): writes Tessera's app list for Castellan
//!   (the Credential Manager entries Tessera reads) after each applied configuration change.
//!
//! Everything except the platform glue in `win` is portable and covered by tests that run the
//! manager against a simulated desktop.

#![warn(missing_docs)]

pub mod community;
pub mod credential_list;
pub mod descriptions;
pub mod desktop_icons;
pub mod hotkeys;
pub mod icon;
pub mod ipc;
pub mod manager;
pub mod motion;
pub mod msg;
pub mod platform;
pub mod recovery;
pub mod stackbar;
pub mod store;
pub mod style_queue;
pub mod supervisor;
pub mod timers;
pub mod updater;
#[cfg(windows)]
pub mod win;
