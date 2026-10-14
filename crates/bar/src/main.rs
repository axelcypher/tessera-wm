//! `tessera-bar`: the status bar of the Tessera window manager.
//!
//! Normally started (and supervised) by the `tessera` daemon with `--parent-pid`. See the
//! library documentation of `tessera_bar` for the architecture and `docs/bar.md` for the user
//! documentation.

// No console window when started by the daemon or from Explorer; `--help` and errors attach to
// the console of a parent terminal instead.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    tessera_bar::platform::main()
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    match tessera_bar::cli::parse(std::env::args_os().skip(1)) {
        Ok(tessera_bar::cli::Invocation::Help) => {
            eprint!("{}", tessera_bar::cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(tessera_bar::cli::Invocation::Version) => {
            eprintln!("tessera-bar {}", tessera_common::version());
            return ExitCode::SUCCESS;
        }
        Ok(tessera_bar::cli::Invocation::Run(_)) => {}
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    }
    eprintln!("tessera-bar only runs on Windows");
    ExitCode::FAILURE
}
