//! Operating system specific helpers. Everything Windows specific of the settings application
//! lives in the `windows` submodule; other platforms (development builds) get simple fallbacks.

#[cfg(windows)]
mod windows;

use std::io;
use std::path::Path;

/// Runs `f` (which prints command line output: `--help`, `--version`, errors) with the console
/// of the parent process attached, and detaches it again afterwards. Release builds use the GUI
/// subsystem, so the output would otherwise go nowhere; staying attached would end the settings
/// window without asking when the user presses Ctrl+C in that console or closes it.
pub fn with_parent_console<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        windows::with_parent_console(f)
    }
    #[cfg(not(windows))]
    {
        f()
    }
}

/// Whether the process has a console of its own for log output (debug builds on Windows; on
/// other platforms the terminal it was started from).
#[must_use]
pub fn has_console() -> bool {
    #[cfg(windows)]
    {
        windows::has_console()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// The number of names (hard links) of an existing file; `None` if it cannot be determined.
#[must_use]
pub fn link_count(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        windows::link_count(path)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|m| m.nlink())
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = path;
        None
    }
}

/// Brings the window of an already running settings instance to the front. Returns whether
/// such a window was found.
#[must_use]
pub fn activate_existing_window(title: &str) -> bool {
    #[cfg(windows)]
    {
        windows::activate_window(title, "tessera-settings.exe")
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        false
    }
}

/// Shows an error message to the user even without a console (a message box on Windows; stderr
/// elsewhere).
pub fn show_error(title: &str, text: &str) {
    #[cfg(windows)]
    {
        windows::message_box(title, text);
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{title}: {text}");
    }
}

/// Opens a folder or file with the system file manager / default application.
pub fn open_path(path: &Path) -> io::Result<()> {
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(path).spawn().map(drop)
}
