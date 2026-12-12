//! # tessera-common
//!
//! Process level helpers shared by all Tessera binaries: logging to rotating files, the
//! single-instance guard, launching programs and companions, autostart registration, the
//! desktop icon view, program icons, the app symbol, the end of a session (installers, Restart Manager)
//! and the version string.

#![warn(missing_docs)]

pub mod app_icon;
pub mod autostart;
pub mod desktop;
pub mod display;
pub mod end_session;
pub mod instance;
pub mod logging;
pub mod process;
pub mod symbol;

use std::sync::LazyLock;

/// The version shown to people (the tray, `--version`): the Cargo version and, for a numbered
/// build, its build number, e.g. `0.6.0 (build 25)`. Test builds of one release differ only in
/// the build number (`TESSERA_BUILD_NUMBER`, the fourth field of the file version and the MSI
/// version, see `tessera-build`); a local build has none and shows the Cargo version alone.
#[must_use]
pub fn display_version() -> &'static str {
    static TEXT: LazyLock<String> =
        LazyLock::new(|| compose(env!("CARGO_PKG_VERSION"), option_env!("TESSERA_BUILD_NUMBER"), None));
    TEXT.as_str()
}

/// The build number of this build (`TESSERA_BUILD_NUMBER` modulo 65536, as in the file
/// version); `None` for a local build.
#[must_use]
pub fn build_number() -> Option<u16> {
    parse_build(option_env!("TESSERA_BUILD_NUMBER"))
}

/// The version for logs and status: [`display_version`] and the git revision when built by CI
/// (`TESSERA_GIT_SHA`), e.g. `0.6.0 (build 25, 1a2b3c4d5e)`.
#[must_use]
pub fn version() -> String {
    compose(env!("CARGO_PKG_VERSION"), option_env!("TESSERA_BUILD_NUMBER"), option_env!("TESSERA_GIT_SHA"))
}

/// The build number as the file version has it: the number modulo 65536 (as `tessera-build`
/// wraps it); `None` when it is unset, not a number or 0 (a local build).
fn parse_build(raw: Option<&str>) -> Option<u16> {
    let n = raw?.trim().parse::<u64>().ok()?;
    u16::try_from(n % 65_536).ok().filter(|&b| b != 0)
}

/// `version`, then in brackets the build number and the first ten characters of the revision,
/// each only when present.
fn compose(version: &str, build: Option<&str>, sha: Option<&str>) -> String {
    let mut extra = Vec::new();
    if let Some(b) = parse_build(build) {
        extra.push(format!("build {b}"));
    }
    if let Some(sha) = sha.map(str::trim).filter(|s| !s.is_empty()) {
        extra.push(sha.chars().take(10).collect());
    }
    if extra.is_empty() { version.to_owned() } else { format!("{version} ({})", extra.join(", ")) }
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

#[cfg(test)]
mod tests {
    use super::{compose, parse_build};

    #[test]
    fn a_numbered_build_shows_its_build_number() {
        assert_eq!(compose("0.6.0", Some("25"), None), "0.6.0 (build 25)");
        assert_eq!(compose("0.7.0-rc.1", Some(" 3 "), None), "0.7.0-rc.1 (build 3)");
    }

    #[test]
    fn a_local_build_shows_the_cargo_version_alone() {
        for build in [None, Some(""), Some("0"), Some("x"), Some("-4"), Some("65536")] {
            assert_eq!(compose("0.6.0", build, None), "0.6.0", "{build:?}");
        }
    }

    #[test]
    fn the_build_number_wraps_like_the_file_version() {
        assert_eq!(parse_build(Some("65537")), Some(1));
        assert_eq!(parse_build(Some("65535")), Some(65_535));
    }

    #[test]
    fn the_revision_follows_the_build_number() {
        assert_eq!(compose("0.6.0", Some("25"), Some("1a2b3c4d5e6f")), "0.6.0 (build 25, 1a2b3c4d5e)");
        assert_eq!(compose("0.6.0", None, Some("1a2b3c")), "0.6.0 (1a2b3c)");
        assert_eq!(compose("0.6.0", None, Some(" ")), "0.6.0");
    }

    #[test]
    fn this_build_shows_the_cargo_version_first() {
        assert!(super::display_version().starts_with(env!("CARGO_PKG_VERSION")));
        assert!(super::version().starts_with(super::display_version()));
        assert_eq!(super::build_number(), parse_build(option_env!("TESSERA_BUILD_NUMBER")));
    }
}

#[cfg(test)]
mod review_p7a6;
