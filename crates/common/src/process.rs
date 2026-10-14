//! Launching programs (the `exec` command) and Tessera companion processes.
//!
//! Console windows: Tessera runs without a console, so a console program started with `exec` gets
//! a new console window. That is wanted for interactive programs (`exec pwsh`), but not for shells
//! that only run a command and exit — hotkeys migrated from whkd use
//! `pwsh -NoProfile -WindowStyle Hidden -Command "..."`, which would otherwise flash a console
//! window on every key press. The rule ([`is_background_shell`]):
//!
//! * `pwsh` / `powershell` with `-Command`, `-File` or `-EncodedCommand` (any accepted
//!   abbreviation) and without `-NoExit`, and
//! * `cmd` with `/c` (and without `/k`)
//!
//! are started with `CREATE_NO_WINDOW`. Every other program keeps the default behaviour.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use tessera_core::command::tokenize;

#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;
#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How a started process relates to consoles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Console {
    /// Console programs get their own (visible) console window.
    Visible,
    /// Console programs get a console without a window.
    Hidden,
    /// No console at all (Tessera's own GUI companions).
    Detached,
}

fn detach(cmd: &mut Command, console: Console) {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A visible console is always a new one: never the terminal the daemon may run in with
        // `--foreground` (the flag is ignored for GUI programs).
        let flags = match console {
            Console::Visible => CREATE_NEW_CONSOLE | CREATE_NEW_PROCESS_GROUP,
            Console::Hidden => CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW,
            Console::Detached => DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        };
        cmd.creation_flags(flags);
    }
    #[cfg(not(windows))]
    let _ = console;
}

/// Whether `program args...` runs a shell non-interactively (see the module documentation).
/// Such processes are started without a console window.
#[must_use]
pub fn is_background_shell<S: AsRef<str>>(program: &str, args: &[S]) -> bool {
    // The file name without extension; both separators are accepted on every platform.
    let file = program.rsplit(['/', '\\']).next().unwrap_or(program).to_ascii_lowercase();
    let stem = file.strip_suffix(".exe").unwrap_or(&file);
    let switches: Vec<String> = args
        .iter()
        .map(|a| a.as_ref().to_ascii_lowercase())
        .filter_map(|a| a.strip_prefix('-').or_else(|| a.strip_prefix('/')).map(str::to_owned))
        .collect();
    let abbreviates = |s: &str, full: &str| !s.is_empty() && full.starts_with(s);
    match stem {
        "pwsh" | "powershell" => {
            let runs = switches.iter().any(|s| {
                abbreviates(s, "command") || abbreviates(s, "file") || abbreviates(s, "encodedcommand") || s == "ec"
            });
            let stays = switches.iter().any(|s| s == "noexit" || s == "noe");
            runs && !stays
        }
        "cmd" => switches.iter().any(|s| s == "c") && !switches.iter().any(|s| s == "k"),
        _ => false,
    }
}

/// Runs a command line (as written after `exec`) without waiting for it. The first token is the
/// program (searched on `PATH`), the rest are its arguments (Windows quoting rules).
///
/// Non-interactive shell invocations are started without a console window (see
/// [`is_background_shell`]).
pub fn exec(command_line: &str) -> io::Result<()> {
    let tokens = tokenize(command_line).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.message))?;
    let (program, args) =
        tokens.split_first().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command line"))?;
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(home) = tessera_config::paths::home_dir() {
        cmd.current_dir(home);
    }
    detach(&mut cmd, if is_background_shell(program, args) { Console::Hidden } else { Console::Visible });
    cmd.spawn().map(drop)
}

/// Path of a companion executable (`tessera-bar`, `tessera-fx`, ...) next to the current one.
#[must_use]
pub fn companion_path(name: &str) -> PathBuf {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .map_or_else(|| PathBuf::from(&file), |dir| dir.join(&file))
}

/// Starts a companion process without a console window.
pub fn spawn_companion(path: &Path, args: &[&str]) -> io::Result<Child> {
    let mut cmd = Command::new(path);
    cmd.args(args);
    detach(&mut cmd, Console::Detached);
    cmd.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_rejects_empty() {
        assert!(exec("").is_err());
        assert!(exec("\"unterminated").is_err());
    }

    #[test]
    fn background_shells_are_recognized() {
        let yes: &[(&str, &[&str])] = &[
            ("pwsh", &["-NoProfile", "-WindowStyle", "Hidden", "-Command", "Start-Process x"]),
            ("PowerShell.exe", &["-c", "echo"]),
            ("C:\\Program Files\\PowerShell\\7\\pwsh.exe", &["-File", "script.ps1"]),
            ("powershell", &["-EncodedCommand", "ZQBjAGgAbwA="]),
            ("pwsh", &["-ec", "ZQBjAGgAbwA="]),
            ("pwsh", &["-com", "Get-Date"]),
            ("cmd", &["/C", "echo hi"]),
            ("cmd.exe", &["/c", "start", "x"]),
        ];
        for (program, args) in yes {
            assert!(is_background_shell(program, args), "{program} {args:?}");
        }
        let no: &[(&str, &[&str])] = &[
            ("pwsh", &[]),
            ("pwsh", &["-NoProfile"]),
            ("pwsh", &["-NoExit", "-Command", "Get-Date"]),
            ("cmd", &[]),
            ("cmd", &["/k", "dir"]),
            ("wt.exe", &["-c"]),
            ("notepad.exe", &["/c"]),
        ];
        for (program, args) in no {
            assert!(!is_background_shell(program, args), "{program} {args:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn exec_starts_programs() {
        assert!(exec("true").is_ok());
        assert!(exec("this-program-does-not-exist-tessera").is_err());
    }

    #[test]
    fn companion_is_next_to_exe() {
        let p = companion_path("tessera-bar");
        assert!(p.file_name().unwrap().to_string_lossy().starts_with("tessera-bar"));
    }
}
