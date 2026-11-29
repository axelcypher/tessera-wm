//! Well-known file locations.
//!
//! | What | Default (Windows) | Override |
//! |------|-------------------|----------|
//! | User configuration | `%USERPROFILE%\.config\tessera\tessera.toml` | `TESSERA_CONFIG_HOME` |
//! | Logs, session, state, community rules cache | `%LOCALAPPDATA%\Tessera` | `TESSERA_DATA_HOME` |
//! | App list of the credentials (for Castellan) | `%LOCALAPPDATA%\Latinum\credentials\tessera.json` | none |
//! | Machine defaults / policy | `C:\ProgramData\Tessera\{defaults,policy}.toml` | none in release builds |
//!
//! The machine directory is resolved with `SHGetKnownFolderPath(FOLDERID_ProgramData)` and never
//! from environment variables: a user must not be able to point Tessera at another directory and
//! thereby disable the machine policy. `TESSERA_MACHINE_HOME` is honoured by **debug builds
//! only** (development and tests); see [`machine_home_override`]. On other platforms (development
//! only) the machine directory is `/etc/tessera`.

use std::env;
use std::path::PathBuf;

/// Name of the configuration file.
pub const CONFIG_FILE_NAME: &str = "tessera.toml";

/// Name of the environment variable that relocates the machine directory in debug builds.
pub const MACHINE_HOME_VAR: &str = "TESSERA_MACHINE_HOME";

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

/// The cache of the community application rules (the last good download).
#[must_use]
pub fn community_rules_cache() -> PathBuf {
    data_dir().join("community-rules.json")
}

/// What the updater remembers between starts (last check, the release found).
#[must_use]
pub fn update_state_file() -> PathBuf {
    data_dir().join("update.json")
}

/// Folder the updater downloads installers to.
#[must_use]
pub fn update_download_dir() -> PathBuf {
    data_dir().join("updates")
}

/// File used by `quick-save` / `quick-load`.
#[must_use]
pub fn quicksave_file() -> PathBuf {
    data_dir().join("quicksave.json")
}

/// The crash recovery list of the daemon: what it changed on foreign windows and the desktop
/// icons, undone by the next start.
#[must_use]
pub fn recovery_file() -> PathBuf {
    data_dir().join("recovery.json")
}

/// Tessera's app list for Castellan: `%LOCALAPPDATA%\Latinum\credentials\tessera.json`, the
/// entries of the Credential Manager Tessera reads (see [`crate::credentials`]). The folder is
/// shared by the Latinum applications and per user, like the Credential Manager. `None` where
/// there is no such folder (other platforms, a missing `LOCALAPPDATA`): nothing is written.
#[must_use]
pub fn credential_list_file() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    env_path("LOCALAPPDATA").map(|p| p.join("Latinum").join("credentials").join(crate::credentials::APP_LIST_FILE))
}

/// The development override of the machine directory (`TESSERA_MACHINE_HOME`).
///
/// Only debug builds honour it, and machine files found through it are applied without the
/// ownership check (see [`crate::trust`]). Release builds always return `None`.
#[must_use]
pub fn machine_home_override() -> Option<PathBuf> {
    if cfg!(debug_assertions) { env_path(MACHINE_HOME_VAR) } else { None }
}

/// Machine wide directory managed by administrators (`C:\ProgramData\Tessera` on Windows).
#[must_use]
pub fn machine_dir() -> Option<PathBuf> {
    machine_home_override().or_else(imp::machine_dir_default)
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

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;

    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_ProgramData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    /// `FOLDERID_ProgramData\Tessera`, resolved through the shell (not the environment).
    pub(super) fn machine_dir_default() -> Option<PathBuf> {
        // SAFETY: the GUID is a valid static; no token is passed (current user).
        let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramData, KF_FLAG_DEFAULT, None) }.ok()?;
        // SAFETY: on success `raw` is a NUL terminated string allocated with CoTaskMemAlloc.
        let text = unsafe { raw.to_string() }.ok();
        // SAFETY: the string is freed exactly once, as documented for SHGetKnownFolderPath.
        unsafe { CoTaskMemFree(Some(raw.0.cast_const().cast())) };
        text.filter(|t| !t.is_empty()).map(|t| PathBuf::from(t).join("Tessera"))
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;

    pub(super) fn machine_dir_default() -> Option<PathBuf> {
        Some(PathBuf::from("/etc/tessera"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_files_live_in_the_machine_dir() {
        let dir = machine_dir().unwrap();
        assert_eq!(machine_policy_file().unwrap(), dir.join("policy.toml"));
        assert_eq!(machine_defaults_file().unwrap(), dir.join("defaults.toml"));
    }

    #[test]
    fn release_builds_ignore_the_machine_home_variable() {
        if cfg!(debug_assertions) {
            return;
        }
        assert_eq!(machine_home_override(), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn machine_dir_is_fixed() {
        if machine_home_override().is_none() {
            assert_eq!(machine_dir(), Some(PathBuf::from("/etc/tessera")));
        }
    }
}
