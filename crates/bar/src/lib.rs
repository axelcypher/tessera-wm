//! # tessera-bar
//!
//! The built-in status bar of Tessera (in the spirit of yasb / komorebi-bar): one bar window per
//! selected monitor, showing workspaces, the layout, the focused window title, a clock and system
//! information. User documentation: `docs/bar.md`.
//!
//! ## Architecture
//!
//! The crate is split into a platform independent core, which holds every decision that can be
//! made without Windows and is unit tested on every platform, and a thin Windows layer
//! (`platform`, compiled on Windows only) that talks to Win32, Direct2D and the data sources.
//!
//! | Module | Responsibility |
//! |--------|----------------|
//! | [`cli`] | command line parsing |
//! | [`format`](mod@format) | `{placeholder}` format strings, precision, sizes and rates, validated strftime clock formats |
//! | [`text`] | grapheme-ish truncation with an ellipsis, sanitising of untrusted text |
//! | [`metrics`] | CPU and network delta maths (wrap and reset safe), battery state, uptime, Wi-Fi, Bluetooth and GPU readings |
//! | [`sources`] | which data sources a configuration needs, the value store, update → widget kind |
//! | [`workspaces`] | workspace buttons, layout label, title window, the commands of clicks and scrolling |
//! | [`widget`] | the widget model: views, change detection, thresholds, tooltips, actions |
//! | [`model`] | the widgets of one bar, selective refresh, clock resolution |
//! | [`layout`] | bar window geometry (position, height, margins, DPI, AppBar bands), cell layout, hit testing |
//! | [`scene`] | the drawing operations of a frame (colours, pills, highlights, text boxes, icons) |
//! | [`taskbar`] | the taskbar's windows: stable order, buttons per program, scopes, clicks |
//! | [`input`] | click matching and wheel accumulation |
//! | [`monitors`] | display ↔ window manager monitor matching and bar selection |
//! | [`mailbox`] | the hand-over from the worker threads to the UI thread (coalescing) |
//! | [`schedule`] | deadlines of the polled sources, clock ticks, pausing, de-duplication |
//! | [`shell`] | AppBar re-query, topmost and fullscreen decisions, pausing while nobody can see the bar |
//! | [`connection`] | daemon connection status and its (de-duplicated) log lines |
//! | [`media`] | media requests, coalescing of session events, session identity |
//! | [`lyrics`] | synchronized lyrics (the `tessera-lyrics` crate, shared with the wallpaper widget): LRC parsing and word timing, LRCLIB requests, the cache, the playback clock |
//! | [`cmdline`] | quoting and program resolution of custom commands |
//! | [`popup`] | the calendar and slider popups: their drawing operations and clickable areas |
//! | [`power`] | the entries of the power menu and how the machine sleeps |
//! | [`stats`] | self-measurement of the bar's memory and CPU use (`--stats`) |
//! | [`weather`] | Open-Meteo requests and answers, WMO weather codes, request rate limiting and backoff |
//!
//! Data flows in one direction: sources and the window manager produce values, widgets turn
//! values into views (text spans with a colour role), the layout turns views into boxes, the
//! scene turns boxes into drawing operations, and the Windows layer executes them. A widget view
//! is compared with the previous one after every refresh; a bar is only redrawn when one of its
//! views changed, and only text layouts of changed cells are rebuilt.
//!
//! ## Threads (Windows)
//!
//! * **UI thread** — owns every window, the Direct2D/DirectComposition resources and all widget
//!   state. It runs the message loop, renders, hit-tests clicks and applies updates. It never
//!   blocks on I/O; everything that can block runs on one of the threads below.
//! * **IPC thread** — connects to the daemon, fetches the full state (`Request::State`), then
//!   subscribes on the same connection; reconnects with exponential backoff (0.5 s → 5 s).
//! * **Command thread** — sends the commands of clicks to the daemon, so that a busy daemon never
//!   stalls the UI; every request is bounded by a timeout; `exec` runs locally when the daemon is
//!   unreachable.
//! * **Sampler thread** — runs every polling source at its own interval and the clock ticks
//!   (aligned to the second, or to the minute when the visible format has no seconds). It waits
//!   on its control channel until the next deadline and never busy-waits; it pauses while the
//!   session is locked or the display is off. Disk queries and custom commands run on
//!   short-lived worker threads (at most one in flight per source; custom commands are killed
//!   with their process tree after 10 s).
//! * **Poller threads** (one per placed `wifi`, `bluetooth`, `brightness`, `gpu` and per
//!   `weather` place) — sources with expensive or slow state (the WLAN handle, a performance
//!   counter query, WMI and WinRT objects, HTTPS requests) each run on a thread of their own with
//!   the same scheduler as the sampler, so a slow reading delays only its own widget. A poller
//!   starts with the first widget of its kind and stops with the last one.
//! * **Audio thread** (only with a `volume` or `microphone` widget) — Core Audio endpoint volume with change
//!   callbacks and default-device tracking.
//! * **Lyrics thread** (only with a `lyrics` widget) — reads the WinRT media session a few times per
//!   second, carries the position forward between readings and sleeps until the next word; lyrics
//!   requests to LRCLIB run on short-lived worker threads.
//! * **Media thread** (only with a `media` widget) — the WinRT media session, event driven, with
//!   timeouts on every asynchronous call.
//! * **Taskbar icon thread** (only with a `taskbar` widget) — reads the program icons of the
//!   taskbar buttons (class icon or executable icon). The window list itself is read on the UI
//!   thread after WinEvents, with calls that send the windows no message.
//! * **Config watcher**, **parent watcher** (`--parent-pid`) and the console control handler.
//!
//! Every producer hands its data to one mailbox, which keeps only the newest value per kind
//! (newest snapshot, newest reading per source, newest configuration) and wakes the UI thread
//! with a single `PostMessageW` until the UI thread has drained it, so bursts coalesce into one
//! refresh.
//!
//! ## Failure handling
//!
//! * The reserved screen space (AppBar registration) is released on every exit path: normal
//!   exit, `WM_ENDSESSION`, console close, any panic on any thread (panic hook) and structured
//!   exceptions no handler caught (unhandled-exception filter).
//! * The shell's notifications reach the bar even when it runs elevated (UIPI message filter);
//!   without Explorer the bar stays topmost instead of reserving its band.
//! * A panic ends the process with exit code 1 so that the supervising daemon restarts the bar
//!   in a clean state; an invalid configuration change keeps the previous configuration.
//! * A lost graphics device (driver update, GPU reset) is recreated; text layouts survive.

#![warn(missing_docs)]

pub mod cli;
pub mod cmdline;
pub mod connection;
pub mod format;
pub mod input;
pub mod layout;
pub use tessera_lyrics as lyrics;
pub mod mailbox;
pub mod media;
pub mod metrics;
pub mod model;
pub mod monitors;
pub mod popup;
pub mod power;
pub mod scene;
pub mod schedule;
pub mod shell;
pub mod sources;
pub mod stats;
pub mod taskbar;
pub mod text;
pub mod weather;
pub mod widget;
pub mod workspaces;

#[cfg(windows)]
pub mod platform;

#[cfg(test)]
mod doc_examples;
