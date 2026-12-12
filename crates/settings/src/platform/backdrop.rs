//! The glass of the settings window (Latinum Glas): on Windows 11 from build 22621 the window
//! gets the DWM system backdrop "acrylic" (`DWMWA_SYSTEMBACKDROP_TYPE` = 3, the backdrop of
//! transient windows) and the page paints the veil (`#161616` at 72 %) over it instead of the
//! opaque `#161616`. When anything is missing (an older Windows, a failed call, the light theme,
//! the opt-out [`OPT_OUT_VAR`]) the window stays opaque.
//!
//! The decision ([`decide`]) is plain code, compiled and tested on every platform; the calls to
//! Windows are in `platform::windows` (`windows_build`, `apply_acrylic`).

// Only the Windows window uses the decision; elsewhere it is compiled for the tests.
#![cfg_attr(not(windows), allow(dead_code))]

/// The first Windows build with `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11 22H2).
pub(crate) const MIN_BUILD: u32 = 22621;

/// An environment variable that keeps the window opaque when it is set to anything but `0` or an
/// empty value: the way out when the glass misbehaves on a machine (the client chose no setting
/// in the configuration file for it).
pub(crate) const OPT_OUT_VAR: &str = "TESSERA_SETTINGS_NO_GLASS";

/// Why the window has no glass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Opaque {
    /// Not Windows, or the build number could not be read.
    UnknownBuild,
    /// A Windows build before [`MIN_BUILD`].
    OldBuild(u32),
    /// [`OPT_OUT_VAR`] is set.
    OptedOut,
    /// Windows refused the backdrop (the error of the call).
    Refused(String),
}

/// Whether the window gets glass: on `build` from [`MIN_BUILD`] without the opt-out, and only
/// when `apply` (the calls that give the window the backdrop) succeeds. `apply` is not called
/// otherwise.
pub(crate) fn decide(
    build: Option<u32>,
    opted_out: bool,
    apply: impl FnOnce() -> Result<(), String>,
) -> Result<(), Opaque> {
    if opted_out {
        return Err(Opaque::OptedOut);
    }
    match build {
        None => Err(Opaque::UnknownBuild),
        Some(b) if b < MIN_BUILD => Err(Opaque::OldBuild(b)),
        Some(_) => apply().map_err(Opaque::Refused),
    }
}

/// Whether the opt-out variable has the value `value` that keeps the window opaque.
pub(crate) fn opts_out(value: Option<&str>) -> bool {
    value.is_some_and(|v| !v.trim().is_empty() && v.trim() != "0")
}

/// Gives the window `hwnd` the acrylic backdrop when [`decide`] allows it; returns whether it has
/// glass now (logged either way).
#[cfg(windows)]
pub(crate) fn enable(hwnd: isize) -> bool {
    let opted_out = opts_out(std::env::var(OPT_OUT_VAR).ok().as_deref());
    match decide(super::windows::windows_build(), opted_out, || super::windows::apply_acrylic(hwnd)) {
        Ok(()) => {
            tracing::debug!("the settings window has the acrylic backdrop");
            true
        }
        Err(why) => {
            tracing::info!(?why, "the settings window stays opaque");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_needs_build_22621_and_a_successful_call() {
        let ok = || Ok(());
        assert_eq!(decide(Some(22621), false, ok), Ok(()));
        assert_eq!(decide(Some(26100), false, ok), Ok(()));
        assert_eq!(decide(Some(22000), false, ok), Err(Opaque::OldBuild(22000)), "Windows 11 21H2");
        assert_eq!(decide(Some(19045), false, ok), Err(Opaque::OldBuild(19045)), "Windows 10");
        assert_eq!(decide(None, false, ok), Err(Opaque::UnknownBuild));
        assert_eq!(decide(Some(26100), true, ok), Err(Opaque::OptedOut));
        let refused = decide(Some(26100), false, || Err("0x80070057".to_owned()));
        assert_eq!(refused, Err(Opaque::Refused("0x80070057".to_owned())));
    }

    #[test]
    fn the_call_is_made_only_when_glass_is_possible() {
        let mut calls = 0;
        for (build, opted_out) in [(Some(19045), false), (None, false), (Some(26100), true)] {
            let _ = decide(build, opted_out, || {
                calls += 1;
                Ok(())
            });
        }
        assert_eq!(calls, 0);
    }

    #[test]
    fn the_opt_out_variable() {
        assert!(!opts_out(None));
        assert!(!opts_out(Some("")));
        assert!(!opts_out(Some("0")));
        assert!(opts_out(Some("1")));
        assert!(opts_out(Some("yes")));
    }
}
