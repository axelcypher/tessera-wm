//! `tessera-fx`: animated shader wallpapers and RGB effects for Tessera.
//!
//! See the `tessera_fx` crate documentation for the architecture and `docs/wallpapers.md` for
//! users and package authors.

// No console window when started by the daemon (release builds); debug builds keep it for
// logging to stderr.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(windows)]
#[allow(clippy::print_stdout, reason = "--help and --version print to the console")]
fn main() -> ExitCode {
    use tessera_fx::cli::{self, Command};

    match cli::parse(std::env::args_os().skip(1)) {
        Ok(Command::Run(args)) => tessera_fx::win::run(&args),
        Ok(Command::CompileShader { target }) => tessera_fx::win::compile_child(&target),
        Ok(Command::Help) => {
            tessera_fx::win::attach_console();
            println!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            tessera_fx::win::attach_console();
            println!("tessera-fx {}", tessera_common::version());
            ExitCode::SUCCESS
        }
        Err(e) => {
            tessera_fx::win::attach_console();
            eprintln!("tessera-fx: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("tessera-fx only runs on Windows");
    ExitCode::from(1)
}
