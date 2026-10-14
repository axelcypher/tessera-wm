//! Well-known file locations.
//!
//! | What | Default (Windows) | Override |
//! |------|-------------------|----------|
//! | User configuration | `%USERPROFILE%\.config\tessera\tessera.toml` | `TESSERA_CONFIG_HOME` |
//! | Logs, session, state | `%LOCALAPPDATA%\Tessera` | `TESSERA_DATA_HOME` |
//! | Machine defaults / policy | `%ProgramData%\Tessera\{defaults,policy}.toml` | `TESSERA_MACHINE_HOME` |

use std::env;
use std::path::PathBuf;

/// Name of the configuration file.
pub const CONFIG_FILE_NAME: &str = "tessera.toml";

fn env_path(var: &str) -> Option<PathBuf> {
    env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The user's home directory.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    env_path("USERPROFILE").or_else(|| env_path("HOME"))
}

/// Directory containing the user configuration (and user wallpapers/effects).
#[must_use]
pub fn config_dir() -> PathBuf {
    env_path("TESSERA_CONFIG_HOME")
        .or_else(|| home_dir().map(|h| h.join(".config").join("tessera")))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The user configuration file.
#[must_use]
pub fn config_file() -> PathBuf {
    config_dir().join(CONFIG_FILE_NAME)
}

/// Directory for logs, session state and caches.
#[must_use]
pub fn data_dir() -> PathBuf {
    if let Some(p) = env_path("TESSERA_DATA_HOME") {
        return p;
    }
    if cfg!(windows)
        && let Some(p) = env_path("LOCALAPPDATA")
    {
        return p.join("Tessera");
    }
    env_path("XDG_DATA_HOME")
        .map(|p| p.join("tessera"))
        .or_else(|| home_dir().map(|h| h.join(".local").join("share").join("tessera")))
        .unwrap_or_else(|| PathBuf::from(".tessera"))
}

/// Directory containing rolling log files.
#[must_use]
pub fn log_dir() -> PathBuf {
    data_dir().join("logs")
}

/// File used to persist the window arrangement across restarts.
#[must_use]
pub fn session_file() -> PathBuf {
    data_dir().join("session.json")
}

/// File used by `quick-save` / `quick-load`.
#[must_use]
pub fn quicksave_file() -> PathBuf {
    data_dir().join("quicksave.json")
}

/// Machine wide directory managed by administrators.
#[must_use]
pub fn machine_dir() -> Option<PathBuf> {
    if let Some(p) = env_path("TESSERA_MACHINE_HOME") {
        return Some(p);
    }
    if cfg!(windows) { env_path("ProgramData").map(|p| p.join("Tessera")) } else { Some(PathBuf::from("/etc/tessera")) }
}

/// Machine defaults (applied below the user configuration).
#[must_use]
pub fn machine_defaults_file() -> Option<PathBuf> {
    machine_dir().map(|d| d.join("defaults.toml"))
}

/// Machine policy (applied above the user configuration; keys set here cannot be changed by
/// users).
#[must_use]
pub fn machine_policy_file() -> Option<PathBuf> {
    machine_dir().map(|d| d.join("policy.toml"))
}

/// Directories searched for wallpaper and effect packages, highest priority first.
#[must_use]
pub fn package_dirs(kind: &str, extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = extra.to_vec();
    dirs.push(config_dir().join(kind));
    if let Some(m) = machine_dir() {
        dirs.push(m.join(kind));
    }
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.join(kind));
    }
    dirs
}
