//! `tessera`: the Tessera tiling window manager.
//!
//! Normally started by `tesserac start`, the autostart entry or the installer. See the crate
//! documentation of `tessera_daemon` for the architecture.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

/// Command line of the daemon.
#[derive(Debug, Parser)]
#[command(name = "tessera", version = tessera_common_version(), about = "Tessera tiling window manager")]
struct Args {
    /// Configuration file to use instead of ~/.config/tessera/tessera.toml.
    #[arg(long, short)]
    config: Option<PathBuf>,
    /// Do not restore the window arrangement of the previous run.
    #[arg(long)]
    clean: bool,
    /// Do not start the bar and the wallpaper/RGB service.
    #[arg(long)]
    no_companions: bool,
    /// Stay attached to the terminal and log to it (Ctrl+C stops Tessera). Without it Tessera
    /// runs independently of the terminal it was started from.
    #[arg(long)]
    foreground: bool,
}

fn tessera_common_version() -> &'static str {
    tessera_common::display_version()
}

fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(e) => {
            // `--help`, `--version` and usage errors are the only output for a terminal. The
            // daemon itself never stays attached to the terminal that started it: closing that
            // terminal would end Tessera.
            #[cfg(windows)]
            tessera_daemon::win::attach_console();
            let _ = e.print();
            return if e.use_stderr() { ExitCode::from(2) } else { ExitCode::SUCCESS };
        }
    };
    #[cfg(windows)]
    if args.foreground {
        tessera_daemon::win::attach_console();
    }
    run(args)
}

#[cfg(windows)]
fn run(args: Args) -> ExitCode {
    tessera_daemon::win::run(tessera_daemon::win::StartOptions {
        config: args.config,
        clean: args.clean,
        companions: !args.no_companions,
        foreground: args.foreground,
    })
}

#[cfg(not(windows))]
fn run(args: Args) -> ExitCode {
    let _ = (args.config, args.clean, args.no_companions, args.foreground);
    eprintln!("tessera only runs on Windows; `tesserac check`, `migrate` and `schema` work on every platform");
    ExitCode::FAILURE
}
