//! # tessera-common
//!
//! Process level helpers shared by all Tessera binaries: logging to rotating files, the
//! single-instance guard, launching programs and companions, autostart registration, the
//! desktop icon view, program icons, the end of a session (installers, Restart Manager) and the version string.

#![warn(missing_docs)]

pub mod app_icon;
pub mod autostart;
pub mod desktop;
pub mod display;
pub mod end_session;
pub mod instance;
pub mod logging;
pub mod process;

/// Version string including the git revision when built by CI (`TESSERA_GIT_SHA`).
#[must_use]
pub fn version() -> String {
    match option_env!("TESSERA_GIT_SHA") {
        Some(sha) if !sha.is_empty() => format!("{} ({})", env!("CARGO_PKG_VERSION"), &sha[..sha.len().min(10)]),
        _ => env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// Installs a panic hook that logs the panic (with location) before the default hook runs and
/// then calls `on_panic` (e.g. to restore hidden windows).
pub fn install_panic_hook(on_panic: impl Fn() + Send + Sync + 'static) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".into());
        let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
        tracing::error!(%location, %thread, "panic: {payload}");
        on_panic();
        default(info);
    }));
}
