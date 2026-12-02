//! `tessera-streamdeck`: the Stream Deck plugin of Tessera (see the library). The Stream Deck
//! application starts it with `-port`, `-pluginUUID`, `-registerEvent` and `-info`; it has no
//! window and no console. `tessera-streamdeck --version` prints the version.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(windows)]
#[allow(clippy::print_stdout, reason = "--version prints to the console")]
fn main() -> ExitCode {
    use std::sync::Arc;

    use tessera_common::logging::{LogOptions, init};
    use tessera_config::LogLevel;
    use tessera_homelab::{SystemSecrets, WinHttp, system_lang};
    use tessera_streamdeck::applist::CastellanList;
    use tessera_streamdeck::args::Launch;
    use tessera_streamdeck::run::run;

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: plain call; fails harmlessly without a parent console or when already attached.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
        println!("tessera-streamdeck {}", tessera_common::version());
        return ExitCode::SUCCESS;
    }
    let _log = init(&LogOptions { app: "tessera-streamdeck", level: LogLevel::Info, retention_days: 7, stderr: false });
    // A panic goes into the log too (the plugin has no console).
    tessera_common::install_panic_hook(|| {});
    let launch = match Launch::parse(args) {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("not started by the Stream Deck application: {e}");
            return ExitCode::FAILURE;
        }
    };
    let fetch = match WinHttp::open() {
        Ok(f) => Arc::new(f),
        Err(e) => {
            tracing::error!("cannot initialise WinHTTP: {e}");
            return ExitCode::FAILURE;
        }
    };
    tracing::info!(version = tessera_common::version(), "started");
    match run(&launch, fetch, Arc::new(SystemSecrets), &CastellanList::standard(), system_lang()) {
        Ok(()) => {
            tracing::info!("ended");
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("tessera-streamdeck runs on Windows only (the Stream Deck application starts it).");
    ExitCode::FAILURE
}
