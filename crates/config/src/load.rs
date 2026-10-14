//! Loading the configuration from disk.
//!
//! Precedence (lowest to highest): built-in defaults, machine defaults
//! (`%ProgramData%\Tessera\defaults.toml`), the user file, machine policy
//! (`%ProgramData%\Tessera\policy.toml`). Every file is parsed on its own first so syntax and
//! schema errors are reported with exact line numbers; the files are then deep-merged.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::validate::{Diagnostic, Severity, validate};
use crate::{Config, paths};

/// Maximum accepted configuration file size (protects against accidental huge files).
const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;

/// Errors while loading the configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{path} is larger than 4 MiB")]
    TooLarge { path: PathBuf },
    #[error("{origin}: {message}")]
    Parse { origin: String, message: String },
    #[error("invalid configuration:\n{}", DiagnosticList(.0))]
    Invalid(Vec<Diagnostic>),
}

struct DiagnosticList<'a>(&'a [Diagnostic]);

impl fmt::Display for DiagnosticList<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for d in self.0 {
            writeln!(f, "  {d}")?;
        }
        Ok(())
    }
}

/// The files that make up the configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sources {
    pub machine_defaults: Option<PathBuf>,
    pub user: PathBuf,
    pub policy: Option<PathBuf>,
}

impl Sources {
    /// The standard locations, with an optional explicit user file.
    #[must_use]
    pub fn standard(user: Option<&Path>) -> Self {
        Self {
            machine_defaults: paths::machine_defaults_file(),
            user: user.map_or_else(paths::config_file, Path::to_path_buf),
            policy: paths::machine_policy_file(),
        }
    }
}

/// A successfully loaded configuration.
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    pub config: Config,
    /// The user configuration file (it may not exist).
    pub path: PathBuf,
    /// Whether the user file exists.
    pub user_file_exists: bool,
    /// Files that contributed, lowest precedence first.
    pub files: Vec<PathBuf>,
    /// Dotted keys set by the machine policy (read-only for users).
    pub locked_keys: Vec<String>,
    /// Non-fatal validation findings.
    pub warnings: Vec<Diagnostic>,
}

/// Loads the configuration from the standard locations.
pub fn load(user: Option<&Path>) -> Result<LoadedConfig, ConfigError> {
    load_from(&Sources::standard(user))
}

fn read_file(path: &Path) -> Result<Option<String>, ConfigError> {
    match fs::metadata(path) {
        Ok(meta) if meta.len() > MAX_FILE_SIZE => return Err(ConfigError::TooLarge { path: path.to_path_buf() }),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ConfigError::Io { path: path.to_path_buf(), source: e }),
    }
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s.trim_start_matches('\u{feff}').to_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(ConfigError::Io { path: path.to_path_buf(), source: e }),
    }
}

/// Parses one configuration file (structure only, no semantic validation).
pub fn parse_str(text: &str, origin: &str) -> Result<Config, ConfigError> {
    toml::from_str::<Config>(text).map_err(|e| ConfigError::Parse { origin: origin.to_owned(), message: e.to_string() })
}

fn parse_table(text: &str, origin: &str) -> Result<toml::Table, ConfigError> {
    // Validate the structure of this file alone first so that errors point at the right line.
    parse_str(text, origin)?;
    toml::from_str::<toml::Table>(text)
        .map_err(|e| ConfigError::Parse { origin: origin.to_owned(), message: e.to_string() })
}

/// Deep-merges `overlay` into `base`: tables are merged recursively, everything else
/// (including arrays) is replaced. Returns the dotted paths of all keys set by `overlay`.
pub fn merge_tables(base: &mut toml::Table, overlay: toml::Table) -> Vec<String> {
    fn go(base: &mut toml::Table, overlay: toml::Table, prefix: &str, keys: &mut Vec<String>) {
        for (k, v) in overlay {
            let path = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
            match (base.get_mut(&k), v) {
                (Some(toml::Value::Table(b)), toml::Value::Table(o)) => go(b, o, &path, keys),
                (_, v) => {
                    keys.push(path);
                    base.insert(k, v);
                }
            }
        }
    }
    let mut keys = Vec::new();
    go(base, overlay, "", &mut keys);
    keys
}

/// Loads and validates the configuration from explicit sources.
pub fn load_from(sources: &Sources) -> Result<LoadedConfig, ConfigError> {
    let mut merged = toml::Table::new();
    let mut files = Vec::new();

    if let Some(path) = &sources.machine_defaults
        && let Some(text) = read_file(path)?
    {
        merge_tables(&mut merged, parse_table(&text, &path.display().to_string())?);
        files.push(path.clone());
    }

    let user_text = read_file(&sources.user)?;
    let user_file_exists = user_text.is_some();
    if let Some(text) = user_text {
        merge_tables(&mut merged, parse_table(&text, &sources.user.display().to_string())?);
        files.push(sources.user.clone());
    }

    let mut locked_keys = Vec::new();
    if let Some(path) = &sources.policy
        && let Some(text) = read_file(path)?
    {
        locked_keys = merge_tables(&mut merged, parse_table(&text, &path.display().to_string())?);
        files.push(path.clone());
    }

    let config: Config = merged.try_into().map_err(|e: toml::de::Error| ConfigError::Parse {
        origin: "merged configuration".into(),
        message: e.to_string(),
    })?;
    let diagnostics = validate(&config);
    let (errors, warnings): (Vec<Diagnostic>, Vec<Diagnostic>) =
        diagnostics.into_iter().partition(|d| d.severity == Severity::Error);
    if !errors.is_empty() {
        return Err(ConfigError::Invalid(errors));
    }
    Ok(LoadedConfig { config, path: sources.user.clone(), user_file_exists, files, locked_keys, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tessera-config-test-{}-{name}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn missing_user_file_uses_defaults() {
        let dir = tmp("missing");
        let loaded = load_from(&Sources { machine_defaults: None, user: dir.join("nope.toml"), policy: None }).unwrap();
        assert!(!loaded.user_file_exists);
        assert_eq!(loaded.config, Config::default());
    }

    #[test]
    fn precedence_and_locked_keys() {
        let dir = tmp("precedence");
        let defaults = dir.join("defaults.toml");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        fs::write(&defaults, "[general]\nresize_delta = 10\nmouse_follows_focus = false\n").unwrap();
        fs::write(&user, "\u{feff}[general]\nresize_delta = 20\n[layout]\ncontainer_padding = 3\n").unwrap();
        fs::write(&policy, "[layout]\ncontainer_padding = 0\n").unwrap();
        let loaded = load_from(&Sources { machine_defaults: Some(defaults), user, policy: Some(policy) }).unwrap();
        assert_eq!(loaded.config.general.resize_delta, 20, "user beats machine defaults");
        assert!(!loaded.config.general.mouse_follows_focus, "machine defaults beat built-in defaults");
        assert_eq!(loaded.config.layout.container_padding, 0, "policy beats user");
        assert_eq!(loaded.locked_keys, vec!["layout.container_padding".to_owned()]);
        assert_eq!(loaded.files.len(), 3);
    }

    #[test]
    fn parse_errors_point_at_the_file() {
        let dir = tmp("parse");
        let user = dir.join("user.toml");
        fs::write(&user, "[general]\nresize_delta = \"big\"\n").unwrap();
        let err = load_from(&Sources { machine_defaults: None, user: user.clone(), policy: None }).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("user.toml"), "{text}");
        assert!(text.contains("line 2"), "{text}");
        fs::write(&user, "[general]\nunknown_key = 1\n").unwrap();
        let text =
            load_from(&Sources { machine_defaults: None, user: user.clone(), policy: None }).unwrap_err().to_string();
        assert!(text.contains("unknown field"), "{text}");
        fs::write(&user, "[[rules]]\naction = \"float\"\n").unwrap();
        let err = load_from(&Sources { machine_defaults: None, user, policy: None }).unwrap_err();
        assert!(matches!(err, ConfigError::Invalid(_)), "{err}");
    }

    #[test]
    fn merge_replaces_arrays_and_merges_tables() {
        let mut base: toml::Table = toml::from_str("a = [1, 2]\n[t]\nx = 1\ny = 2\n").unwrap();
        let overlay: toml::Table = toml::from_str("a = [3]\n[t]\ny = 5\n").unwrap();
        let keys = merge_tables(&mut base, overlay);
        assert_eq!(base["a"].as_array().unwrap().len(), 1);
        assert_eq!(base["t"]["x"].as_integer(), Some(1));
        assert_eq!(base["t"]["y"].as_integer(), Some(5));
        assert_eq!(keys, vec!["a".to_owned(), "t.y".to_owned()]);
    }
}
