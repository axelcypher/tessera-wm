//! Operating system specific helpers. Everything Windows specific of the settings application
//! lives in the `windows` submodule; other platforms (development builds) get simple fallbacks.

#[cfg(windows)]
mod windows;

use std::io;
use std::path::Path;

/// Attaches to the console of the parent process (release builds use the GUI subsystem, so
/// `--help` would otherwise print nowhere). Returns whether output goes to a console.
#[must_use]
pub fn attach_parent_console() -> bool {
    #[cfg(windows)]
    {
        windows::attach_parent_console()
    }
    #[cfg(not(windows))]
    {
        true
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
