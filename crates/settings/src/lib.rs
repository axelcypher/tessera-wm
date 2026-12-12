//! # tessera-settings
//!
//! The graphical settings application of the Tessera window manager (`tessera-settings.exe`,
//! opened from the tray menu). It edits `tessera.toml` in a structured way and saves it without
//! losing the user's comments or formatting. User documentation: `docs/settings.md`.
//!
//! ## Architecture
//!
//! The logic lives in plain modules that are unit tested on every platform; the egui code in
//! [`ui`] only renders them.
//!
//! | Module | Responsibility |
//! |---|---|
//! | [`keypath`] | Paths like `monitors[0].workspaces[2].layout` (the format of diagnostics and policy locks). |
//! | [`value`] | Access, diff and conversion of TOML value trees. |
//! | [`schema`] | Field descriptors from the JSON schema; structural check with exact paths. |
//! | [`choices`] | The values a field offers (option sources: packages, monitors, workspaces, RGB controllers) and the fields of a table that apply to it (an RGB device's backend). |
//! | [`document`] | The model: user layer, machine defaults, policy locks, effective values, validation, undo. |
//! | [`patch`] | Applies the edits to the original `toml_edit` document (format preserving, verified). |
//! | [`line_endings`] | Keeps the line endings of the file (outside of string values). |
//! | [`storage`] | Fingerprints, atomic save with backups, symbolic/hard links, conflict detection. |
//! | [`raw_text`] | The text of the TOML editor and how saving treats text that was not applied. |
//! | [`rules`] | Rules from open windows, matcher model, rule preview against open windows. |
//! | [`app_rules`] | The rules page's apps: grouping of entries, behaviour read/write, which keys apply, "Combine into one app". |
//! | [`hotkeys`] | Key capture → key combination, bindings (also per application), command search. |
//! | [`packages`] | Wallpaper/effect packages and their parameters. |
//! | [`device_layout`] | The RGB device layout: devices on a canvas of the monitors (desktop pixels), zoom, hit tests, snapping, live colours. |
//! | [`worker`] | Background thread for IPC and file IO; wakes the UI only when a result arrives. |
//! | [`backend`] | The **only** modules that call `tessera_config` and `tessera_ipc`. |
//! | [`platform`] | Windows specific helpers (console, single instance activation, opening folders). |
//! | [`autostart`] | The "Start Tessera when I sign in" switch (the login entry shared with `tesserac autostart`). |
//! | [`session_end`] | Closing when an installer (Restart Manager) needs the files, unless something is unsaved; restart afterwards. |
//! | [`credentials`] | The area "Credentials": the Credential Manager entries of Tessera's app list, their state, a value stored by hand (only for listed names). |
//!
//! ## Saving
//!
//! The editor keeps the *user layer*: exactly the keys written in the file. Saving first takes
//! unapplied text of the TOML editor along ([`raw_text::plan_save`]), then diffs the values the
//! file had when it was loaded against the edited values and applies only those changes to the
//! original document ([`patch`]); the line endings are restored and the result is re-parsed and
//! compared with the intended values before anything is written. The daemon's own loader then
//! checks the new text together with the machine files; only then the file is written
//! ([`storage`]: atomically through a temporary file, following symbolic links, in place for
//! hard links) after the previous version was kept as `tessera.toml.bak` (five generations). A
//! file that changed on disk since it was loaded is never overwritten silently, and content the
//! file already has is not written at all.

pub mod app_rules;
pub mod autostart;
pub mod backend;
pub mod choices;
pub mod cli;
pub mod community;
pub mod credentials;
pub mod device_layout;
pub mod document;
pub mod hotkeys;
pub mod icon;
pub mod keypath;
pub mod line_endings;
pub mod packages;
pub mod patch;
pub mod platform;
pub mod raw_text;
pub mod rules;
pub mod schema;
pub mod session_end;
pub mod storage;
pub mod strings;
pub mod ui;
pub mod validation;
pub mod value;
pub mod widget_area;
pub mod worker;

use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;

use crate::backend::config as adapter;
use crate::document::Document;
use crate::schema::Schema;
use crate::storage::{DiskState, Fingerprint};

/// Name of the single instance lock.
const INSTANCE: &str = "tessera-settings";

/// Runs the application (the `main` of `tessera-settings`).
#[must_use]
pub fn run() -> ExitCode {
    let args = match cli::Args::try_parse() {
        Ok(a) => a,
        Err(e) => {
            // Help, version and errors are printed to the console of the parent (if any).
            return platform::with_parent_console(|| {
                let _ = e.print();
                if e.use_stderr() { ExitCode::from(2) } else { ExitCode::SUCCESS }
            });
        }
    };
    let _instance = match tessera_common::instance::acquire(INSTANCE) {
        Ok(guard) => Some(guard),
        Err(tessera_common::instance::InstanceError::AlreadyRunning(_)) => {
            // Bring the open window to the front instead of starting a second editor.
            if !platform::activate_existing_window(strings::APP_TITLE) {
                platform::with_parent_console(|| write_stderr("tessera-settings is already running"));
            }
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            platform::with_parent_console(|| {
                write_stderr(&format!("warning: {e}; continuing without the single instance check"));
            });
            None
        }
    };

    let path = args.config.clone().unwrap_or_else(adapter::default_config_path);
    let layers = Arc::new(adapter::machine_layers(&path));
    let schema = Arc::new(Schema::new(adapter::schema_json()));
    let (disk, load_error) = match storage::read(&path) {
        Ok(d) => (d, None),
        Err(e) => (
            DiskState { path: path.clone(), text: String::new(), bom: false, fingerprint: Fingerprint::missing() },
            Some(e.to_string()),
        ),
    };
    let document = Document::open(disk, schema, layers);
    // Debug builds also log to their own console; the window never stays attached to the
    // console it was started from (see `platform::with_parent_console`).
    let _log = adapter::init_logging(document.effective(), cfg!(debug_assertions) && platform::has_console());
    // Panics are written to the log file (release builds have no console).
    tessera_common::install_panic_hook(|| {});
    tracing::info!(version = %tessera_common::version(), file = %path.display(), "tessera-settings starting");
    if let Some(e) = &load_error {
        tracing::error!("cannot read the configuration: {e}");
    }
    // An installer that closes the window to replace the files opens it again afterwards (after
    // the start of logging, which records a failure).
    tessera_common::end_session::register_restart(&session_end::restart_arguments(args.config.as_deref()));
    let startup = ui::Startup { path, config_arg: args.config, document, load_error, page: args.page };
    match ui::run(startup) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("the window could not be opened: {e}");
            platform::show_error(
                strings::APP_TITLE,
                &format!(
                    "The settings window could not be opened:\n{e}\n\nAn OpenGL 2.0 capable graphics driver is \
                     required. You can edit tessera.toml with a text editor meanwhile (see docs/settings.md)."
                ),
            );
            ExitCode::FAILURE
        }
    }
}

fn write_stderr(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{text}");
}
