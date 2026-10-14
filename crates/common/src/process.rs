//! Launching programs (the `exec` command) and Tessera companion processes.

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

fn detach(cmd: &mut Command, console: bool) {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Console programs launched with `exec` get their own console window (never the
        // terminal the daemon may run in with `--foreground`); the flag is ignored for GUI
        // programs. Tessera companions run without any console window.
        let flags = if console {
            CREATE_NEW_CONSOLE | CREATE_NEW_PROCESS_GROUP
        } else {
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
        };
        cmd.creation_flags(flags);
    }
    #[cfg(not(windows))]
    let _ = console;
}

/// Runs a command line (as written after `exec`) without waiting for it. The first token is the
/// program (searched on `PATH`), the rest are its arguments (Windows quoting rules).
pub fn exec(command_line: &str) -> io::Result<()> {
    let tokens = tokenize(command_line).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.message))?;
    let (program, args) =
        tokens.split_first().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command line"))?;
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(home) = tessera_config::paths::home_dir() {
        cmd.current_dir(home);
    }
    detach(&mut cmd, true);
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
    detach(&mut cmd, false);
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
    fn companion_is_next_to_exe() {
        let p = companion_path("tessera-bar");
        assert!(p.file_name().unwrap().to_string_lossy().starts_with("tessera-bar"));
    }
}
