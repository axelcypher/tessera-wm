//! `tessera-settings`: the graphical settings application of the Tessera window manager.
//!
//! See the library documentation of `tessera_settings` and `docs/settings.md`.

// No console window in release builds; `--help` and errors attach to the console of a parent
// terminal instead. Debug builds keep the console for logging.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    tessera_settings::run()
}
