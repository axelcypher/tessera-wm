//! The end of a session and installers that need Tessera's files.
//!
//! Windows asks the top-level windows of a program to end with `WM_QUERYENDSESSION` and then
//! `WM_ENDSESSION`, in two situations that need different handling:
//!
//! * **The session ends** (sign-out, shutdown, restart): the process is terminated as soon as
//!   `WM_ENDSESSION` returns, so everything that must be undone (hidden windows, LEDs) has to be
//!   undone *before* returning.
//! * **An installer needs the program's files** (Windows Installer upgrading Tessera, through
//!   the Restart Manager): `lParam` has `ENDSESSION_CLOSEAPP`. The process is *not* terminated;
//!   the program is expected to exit by itself, the regular way, and the installer waits for it.
//!   A program registered with [`register_restart`] is started again once the installation is
//!   done.
//!
//! [`EndSession`] tells these apart from the message parameters; it has no Windows dependency,
//! so the decisions built on it are tested on every platform.

/// `lParam` flag: an installer (the Restart Manager) asks the program to close.
pub const ENDSESSION_CLOSEAPP: u32 = 0x0000_0001;
/// `lParam` flag: the shutdown is forced (critical); the program cannot refuse.
pub const ENDSESSION_CRITICAL: u32 = 0x4000_0000;
/// `lParam` flag: the user signs out (otherwise Windows shuts down or restarts).
pub const ENDSESSION_LOGOFF: u32 = 0x8000_0000;

/// What a `WM_QUERYENDSESSION` or `WM_ENDSESSION` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndSession {
    /// `WM_ENDSESSION` with `wParam` `FALSE`: the end that was asked about does not happen
    /// (another program refused it). Nothing to do.
    Cancelled,
    /// An installer needs the program's files ([`ENDSESSION_CLOSEAPP`]). The process is not
    /// terminated: exit the regular way (restoring everything), without waiting in the window
    /// procedure.
    CloseApp,
    /// The session ends (sign-out, shutdown, restart). The process is terminated when
    /// `WM_ENDSESSION` returns: undo what must be undone before returning.
    SessionEnd,
}

/// The flags of an `lParam` of the end session messages (the upper half of a 64-bit `LPARAM` is
/// unused).
fn flags(lparam: isize) -> u32 {
    // The flags are defined in the lower 32 bits; truncating is intended.
    lparam as u32
}

impl EndSession {
    /// The meaning of `WM_QUERYENDSESSION` with this `lParam` (the question is never cancelled).
    #[must_use]
    pub fn query(lparam: isize) -> Self {
        if flags(lparam) & ENDSESSION_CLOSEAPP != 0 { Self::CloseApp } else { Self::SessionEnd }
    }

    /// The meaning of `WM_ENDSESSION` with these parameters.
    #[must_use]
    pub fn end(wparam: usize, lparam: isize) -> Self {
        if wparam == 0 { Self::Cancelled } else { Self::query(lparam) }
    }

    /// Whether Windows terminates the process as soon as `WM_ENDSESSION` returns.
    #[must_use]
    pub fn terminates_process(self) -> bool {
        self == Self::SessionEnd
    }

    /// Whether the program has to stop at all.
    #[must_use]
    pub fn stops(self) -> bool {
        self != Self::Cancelled
    }

    /// A short reason for logs and stop requests.
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::Cancelled => "end of session cancelled",
            Self::CloseApp => "closed by an installer (Restart Manager)",
            Self::SessionEnd => "session end",
        }
    }
}

/// The command line (without the program) Windows uses to start the program again: every
/// argument quoted the way programs split their command line.
#[must_use]
pub fn restart_command_line(args: &[String]) -> String {
    args.iter().map(|a| crate::process::quote_argument(a)).collect::<Vec<_>>().join(" ")
}

/// The longest command line `RegisterApplicationRestart` accepts, in UTF-16 units including the
/// terminating NUL (`RESTART_MAX_CMD_LINE`).
pub const RESTART_MAX_CMD_LINE: usize = 1024;

/// Whether a restart command line fits into [`RESTART_MAX_CMD_LINE`].
#[must_use]
pub fn restart_line_fits(line: &str) -> bool {
    line.encode_utf16().count() < RESTART_MAX_CMD_LINE
}

/// Registers the program with the Restart Manager, so that an installer that closed it to
/// replace its files (an upgrade with the MSI) starts it again with `args` when it is done.
/// Crashes, hangs and reboots for updates do not restart it. A command line that does not fit
/// into [`RESTART_MAX_CMD_LINE`] (a very long `--config` path) is not registered; that and any
/// other failure is logged as a warning, so call it after logging has started. Does nothing on
/// other platforms.
pub fn register_restart(args: &[String]) {
    let line = restart_command_line(args);
    if restart_line_fits(&line) {
        #[cfg(windows)]
        register_restart_line(line);
    } else {
        tracing::warn!(
            length = line.encode_utf16().count(),
            max = RESTART_MAX_CMD_LINE - 1,
            "the command line is too long to register for a restart by installers; an installer that closes the \
             program will not start it again"
        );
    }
}

#[cfg(windows)]
fn register_restart_line(line: String) {
    use windows::Win32::System::Recovery::{
        RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT, RegisterApplicationRestart,
    };
    use windows::core::HSTRING;

    let line = HSTRING::from(line);
    // SAFETY: the string is NUL terminated and outlives the call, which copies it.
    let result = unsafe { RegisterApplicationRestart(&line, RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT) };
    if let Err(e) = result {
        tracing::warn!(error = %e, "cannot register for a restart by installers");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLOSEAPP: isize = ENDSESSION_CLOSEAPP as isize;
    const LOGOFF: isize = ENDSESSION_LOGOFF as isize;
    const CRITICAL: isize = ENDSESSION_CRITICAL as isize;

    #[test]
    fn an_installer_is_told_apart_from_the_end_of_the_session() {
        assert_eq!(EndSession::query(CLOSEAPP), EndSession::CloseApp);
        assert_eq!(EndSession::query(0), EndSession::SessionEnd, "shutdown or restart");
        assert_eq!(EndSession::query(LOGOFF), EndSession::SessionEnd);
        assert_eq!(EndSession::query(CRITICAL | LOGOFF), EndSession::SessionEnd);
        // The Restart Manager may combine its flag with others.
        assert_eq!(EndSession::query(CLOSEAPP | CRITICAL), EndSession::CloseApp);
        assert_eq!(EndSession::end(1, CLOSEAPP), EndSession::CloseApp);
        assert_eq!(EndSession::end(1, LOGOFF), EndSession::SessionEnd);
    }

    #[test]
    fn a_cancelled_end_changes_nothing() {
        for lparam in [0, CLOSEAPP, LOGOFF] {
            let end = EndSession::end(0, lparam);
            assert_eq!(end, EndSession::Cancelled);
            assert!(!end.stops());
            assert!(!end.terminates_process());
        }
    }

    #[test]
    fn only_the_end_of_the_session_terminates_the_process() {
        assert!(EndSession::SessionEnd.terminates_process());
        assert!(!EndSession::CloseApp.terminates_process(), "the program must exit by itself");
        assert!(EndSession::CloseApp.stops() && EndSession::SessionEnd.stops());
    }

    #[test]
    fn the_upper_half_of_a_64_bit_lparam_is_ignored() {
        // Sign-extended (as a 32-bit LPARAM would be) or with garbage above the flags.
        let sign_extended = i64::from(ENDSESSION_LOGOFF as i32) as isize;
        assert_eq!(EndSession::query(sign_extended), EndSession::SessionEnd);
        #[cfg(target_pointer_width = "64")]
        assert_eq!(EndSession::query(0x1_0000_0000 | CLOSEAPP), EndSession::CloseApp);
    }

    /// P7v3-N5: `RegisterApplicationRestart` refuses lines of `RESTART_MAX_CMD_LINE` units and
    /// more (including the NUL), counted in UTF-16 units.
    #[test]
    fn restart_lines_are_checked_against_the_limit() {
        assert!(restart_line_fits(""));
        assert!(restart_line_fits(&"a".repeat(RESTART_MAX_CMD_LINE - 1)));
        assert!(!restart_line_fits(&"a".repeat(RESTART_MAX_CMD_LINE)));
        assert!(restart_line_fits(&"ü".repeat(RESTART_MAX_CMD_LINE - 1)), "one unit each");
        assert!(!restart_line_fits(&"\u{1F600}".repeat(RESTART_MAX_CMD_LINE / 2)), "two units each");
        let long = vec!["--config".to_owned(), format!(r"C:\{}\tessera.toml", "d".repeat(1100))];
        assert!(!restart_line_fits(&restart_command_line(&long)));
        // Not registered, only logged.
        register_restart(&long);
    }

    #[test]
    fn restart_arguments_are_quoted() {
        assert_eq!(restart_command_line(&[]), "");
        let args = ["--config".to_owned(), r"C:\Users\me\my dotfiles\tessera.toml".to_owned()];
        assert_eq!(restart_command_line(&args), r#"--config "C:\Users\me\my dotfiles\tessera.toml""#);
    }

    #[test]
    fn every_case_has_a_reason() {
        for end in [EndSession::Cancelled, EndSession::CloseApp, EndSession::SessionEnd] {
            assert!(!end.reason().is_empty());
        }
        assert!(EndSession::CloseApp.reason().contains("installer"));
    }
}
