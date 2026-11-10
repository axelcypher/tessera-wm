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

/// The icons of the running executables named `names` (file names, compared ignoring case) at
/// `size` pixels, keyed by the lower-case name: the executable's full path comes from the
/// running process, its icon from the file (slow on a network drive: call it on a background
/// thread). A name without a running process or icon is missing. Empty on other platforms.
#[must_use]
pub fn running_app_icons(names: &[String], size: i32) -> Vec<(String, Option<tessera_common::app_icon::IconImage>)> {
    #[cfg(windows)]
    {
        let paths = windows::executable_paths(names);
        names
            .iter()
            .map(|n| {
                let key = n.to_lowercase();
                let icon = paths
                    .get(&key)
                    .filter(|p| !tessera_common::app_icon::is_shared_host(p))
                    .and_then(|p| tessera_common::app_icon::executable_icon(p, size));
                (key, icon)
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        let _ = size;
        names.iter().map(|n| (n.to_lowercase(), None)).collect()
    }
}

/// The drives of this PC (`C:\`, `D:\`, …), from the drive letters Windows has in use; the
/// drives are not accessed, so a disconnected network drive does not block. Empty elsewhere.
#[must_use]
pub fn drives() -> Vec<String> {
    #[cfg(windows)]
    let mask = windows::logical_drives();
    #[cfg(not(windows))]
    let mask = 0u32;
    drive_names(mask)
}

/// The drive names of a bit mask of drive letters (bit 0: `A:`).
fn drive_names(mask: u32) -> Vec<String> {
    (b'A'..=b'Z')
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, l)| format!("{}:\\", char::from(l)))
        .collect()
}

/// Lets the user choose an existing file in the system's "Open" dialog, on a background thread
/// (the window keeps drawing). The answer arrives on the returned channel: the file, `None`
/// when cancelled, or why the dialog cannot be shown (always on other platforms).
#[must_use]
pub fn pick_file(
    title: &str,
    label: &str,
    extensions: &'static [&'static str],
) -> std::sync::mpsc::Receiver<Result<Option<std::path::PathBuf>, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (title, label) = (title.to_owned(), label.to_owned());
    let spawned = std::thread::Builder::new().name("file-dialog".into()).spawn(move || {
        #[cfg(windows)]
        let result = windows::open_file_dialog(&title, &label, extensions);
        #[cfg(not(windows))]
        let result = {
            let _ = (title, label, extensions);
            Err("choosing a file needs Windows; type the path instead".to_owned())
        };
        let _ = tx.send(result);
    });
    if let Err(e) = spawned {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(Err(format!("cannot show the file dialog: {e}")));
        return rx;
    }
    rx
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

#[cfg(test)]
mod tests {
    #[test]
    fn drive_names_of_a_mask() {
        assert_eq!(super::drive_names(0b1100), ["C:\\", "D:\\"]);
        assert_eq!(super::drive_names(1 << 25), ["Z:\\"]);
        assert!(super::drive_names(0).is_empty());
    }
}
