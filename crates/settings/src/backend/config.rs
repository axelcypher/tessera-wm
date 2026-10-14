//! Adapter for `tessera_config`.
//!
//! **Every** use of the `tessera_config` API in this crate goes through this module, so that
//! changes of that API only need to be followed here. The rest of the crate works with plain
//! TOML values ([`toml::Table`]), [`KeyPath`]s and the types defined below.

use std::path::{Path, PathBuf};

use tessera_config as cfg;
use toml::{Table, Value};

use crate::keypath::KeyPath;
use crate::validation::{Problem, Severity};

/// The default location of the user configuration file.
#[must_use]
pub fn default_config_path() -> PathBuf {
    cfg::paths::config_file()
}

/// Directory containing the user configuration.
#[must_use]
pub fn config_dir() -> PathBuf {
    cfg::paths::config_dir()
}

/// Directory containing the log files.
#[must_use]
pub fn log_dir() -> PathBuf {
    cfg::paths::log_dir()
}

/// The commented default configuration (`tesserac init`).
#[must_use]
pub fn default_template() -> &'static str {
    cfg::DEFAULT_CONFIG_TEMPLATE
}

/// The JSON schema of `tessera.toml`.
#[must_use]
pub fn schema_json() -> serde_json::Value {
    serde_json::from_str(&cfg::Config::json_schema()).unwrap_or(serde_json::Value::Bool(true))
}

/// The built-in defaults as a value tree (field order = declaration order).
#[must_use]
pub fn builtin_defaults() -> Table {
    Table::try_from(cfg::Config::default()).unwrap_or_default()
}

/// Directories searched for wallpaper (`"wallpapers"`) or effect (`"effects"`) packages.
#[must_use]
pub fn package_dirs(kind: &str, extra: &[PathBuf]) -> Vec<PathBuf> {
    cfg::paths::package_dirs(kind, extra)
}

/// Decodes the bytes of a configuration file like the loader (UTF-8 with or without byte
/// order mark, UTF-16).
pub fn decode_text(bytes: &[u8]) -> Result<String, String> {
    cfg::decode_text(bytes)
}

/// The configuration layers below and above the user file.
#[derive(Debug, Clone, Default)]
pub struct Layers {
    /// Built-in defaults.
    pub builtin: Table,
    /// Built-in defaults with the machine defaults applied (what applies when the user file
    /// does not set a key).
    pub machine: Table,
    /// Built-in defaults, machine defaults and the machine policy.
    pub policy: Table,
    /// Keys set by the policy (read-only for the user).
    pub locked: Vec<KeyPath>,
    /// Arrays the policy appends entries to (`[policy] append`), with the appended entries. The
    /// user edits only their own entries; the policy's entries are added after them.
    pub appended: Vec<(KeyPath, Vec<Value>)>,
    /// Values where the machine defaults differ from the built-in defaults.
    pub machine_keys: Vec<KeyPath>,
    /// The machine defaults file, if it is applied.
    pub defaults_file: Option<PathBuf>,
    /// The policy file, if it is applied.
    pub policy_file: Option<PathBuf>,
    /// Notes about the machine files (e.g. a file that is ignored because it is not protected).
    pub notes: Vec<String>,
    /// Why the machine files could not be loaded (they are then ignored by the editor; the
    /// daemon refuses to start with them).
    pub error: Option<String>,
}

impl Layers {
    /// Only the built-in defaults (no machine files).
    #[must_use]
    pub fn builtin_only() -> Self {
        let builtin = builtin_defaults();
        Self { machine: builtin.clone(), policy: builtin.clone(), builtin, ..Self::default() }
    }

    /// The entries the policy appends to the array at `path`, if any.
    #[must_use]
    pub fn appended_to(&self, path: &KeyPath) -> Option<&[Value]> {
        self.appended.iter().find(|(p, _)| p == path).map(|(_, v)| v.as_slice())
    }
}

/// A user file path that does not exist, to load only the machine layers.
fn missing_user_file() -> PathBuf {
    let dir = std::env::temp_dir();
    let mut n = 0u32;
    loop {
        let p = dir.join(format!("tessera-settings-{}-{n}-absent.toml", std::process::id()));
        if !p.exists() || n > 1000 {
            return p;
        }
        n += 1;
    }
}

/// Loads the machine defaults and the policy that apply to `user_file`, with the same trust
/// checks as the daemon (unprotected machine files are ignored).
#[must_use]
pub fn machine_layers(user_file: &Path) -> Layers {
    let standard = cfg::Sources::standard(Some(user_file));
    layers_from(standard.machine_defaults, standard.policy, &cfg::LoadOptions::standard())
}

/// Loads explicit machine defaults and policy files (missing files are ignored).
#[must_use]
pub fn layers_from(defaults: Option<PathBuf>, policy: Option<PathBuf>, options: &cfg::LoadOptions) -> Layers {
    let defaults = defaults.filter(|p| p.is_file());
    let policy = policy.filter(|p| p.is_file());
    let mut layers = Layers::builtin_only();
    if defaults.is_none() && policy.is_none() {
        return layers;
    }
    let absent = missing_user_file();
    let base = cfg::load_from_with(
        &cfg::Sources { machine_defaults: defaults.clone(), user: absent.clone(), policy: None },
        options,
    );
    let with_policy = cfg::load_from_with(&cfg::Sources { machine_defaults: defaults, user: absent, policy }, options);
    match (base, with_policy) {
        (Ok(base), Ok(with_policy)) => {
            layers.machine = Table::try_from(&base.config).unwrap_or_else(|_| layers.builtin.clone());
            layers.policy = Table::try_from(&with_policy.config).unwrap_or_else(|_| layers.machine.clone());
            layers.locked = with_policy.locked_keys.iter().map(|k| KeyPath::parse(k)).collect();
            layers.machine_keys =
                crate::value::diff(&layers.builtin, &layers.machine).into_iter().map(|c| c.path).collect();
            layers.appended = appended_arrays(&layers);
            layers.defaults_file = base.files.first().cloned();
            layers.policy_file = with_policy.files.iter().find(|f| Some(*f) != base.files.first()).cloned();
            // Findings about the machine files themselves (their path is a file, not a key).
            for w in with_policy.warnings.iter().chain(&base.warnings) {
                let text = w.to_string();
                if (w.path.contains('/') || w.path.contains('\\')) && !layers.notes.contains(&text) {
                    layers.notes.push(text);
                }
            }
        }
        (Err(e), _) | (_, Err(e)) => layers.error = Some(e.to_string()),
    }
    layers
}

/// Arrays that differ between the machine layer and the policy layer without being locked were
/// appended to by the policy: the policy layer holds the machine's entries followed by the
/// policy's own entries.
fn appended_arrays(layers: &Layers) -> Vec<(KeyPath, Vec<Value>)> {
    crate::value::diff(&layers.machine, &layers.policy)
        .into_iter()
        .filter(|c| !layers.locked.iter().any(|k| c.path.starts_with(k)))
        .filter_map(|c| {
            let Some(Value::Array(all)) = c.value else { return None };
            let below = crate::value::get(&layers.machine, &c.path).and_then(Value::as_array).map_or(0, Vec::len);
            Some((c.path, all.get(below..).map(<[Value]>::to_vec).unwrap_or_default()))
        })
        .collect()
}

/// Deep-merges `overlay` into `base` with the precedence rules of the configuration loader
/// (tables are merged, everything else is replaced).
pub fn merge(base: &mut Table, overlay: Table) {
    cfg::merge_tables(base, overlay);
}

/// Checks the structure of the user file on its own (unknown keys, wrong types), as the
/// loader does before merging. Returns the error message.
#[must_use]
pub fn structure_error(user: &Table) -> Option<String> {
    user.clone().try_into::<cfg::Config>().err().map(|e| e.to_string().trim().to_owned())
}

/// Parses configuration text like the loader (syntax and structure) and returns its message
/// (with line numbers) on failure.
#[must_use]
pub fn text_error(text: &str, origin: &str) -> Option<String> {
    cfg::parse_str(text, origin).err().map(|e| e.to_string())
}

fn map_severity(s: cfg::Severity) -> Severity {
    if s == cfg::Severity::Error { Severity::Error } else { Severity::Warning }
}

/// Validates the effective configuration (after merging all layers).
#[must_use]
pub fn validate(effective: &Table) -> Vec<Problem> {
    match effective.clone().try_into::<cfg::Config>() {
        Ok(config) => cfg::validate(&config)
            .into_iter()
            .map(|d| Problem::new(map_severity(d.severity), KeyPath::parse(&d.path), d.message))
            .collect(),
        Err(e) => vec![Problem::new(Severity::Error, KeyPath::root(), e.to_string().trim().to_owned())],
    }
}

/// The authoritative check before writing: loads `text` as if it were the content of
/// `user_file`, together with the machine files, exactly like the daemon will. Returns the
/// error messages; problems that only exist because of the machine files do not block saving
/// (the user cannot fix them).
pub fn check_before_save(user_file: &Path, text: &str) -> Result<(), Vec<String>> {
    let standard = cfg::Sources::standard(Some(user_file));
    let messages = |e: cfg::ConfigError| match e {
        cfg::ConfigError::Invalid(diagnostics) => diagnostics.iter().map(ToString::to_string).collect(),
        other => vec![other.to_string()],
    };
    match cfg::load_from_str(&standard, text, &cfg::LoadOptions::standard()) {
        Ok(_) => Ok(()),
        Err(e) => {
            let alone = cfg::Sources { machine_defaults: None, user: standard.user.clone(), policy: None };
            match cfg::load_from_str(&alone, text, &cfg::LoadOptions::standard()) {
                // The file is fine on its own: the machine files are the problem.
                Ok(_) => {
                    tracing::warn!("the configuration only fails together with the machine files: {e}");
                    Ok(())
                }
                Err(_) => Err(messages(e)),
            }
        }
    }
}

/// Parses and canonicalises a key combination (`Alt + H` → `alt+h`).
pub fn parse_hotkey(text: &str) -> Result<String, String> {
    text.parse::<cfg::hotkey::Hotkey>().map(|h| h.to_string()).map_err(|e| e.reason)
}

/// All canonical key names accepted in hotkeys.
#[must_use]
pub fn key_names() -> Vec<&'static str> {
    cfg::hotkey::Key::all_names()
}

/// The effective log level and log retention of a configuration value tree.
#[must_use]
pub fn log_options(effective: &Table) -> (cfg::LogLevel, u32) {
    let level = effective
        .get("daemon")
        .and_then(|d| d.get("log_level"))
        .and_then(|v| v.clone().try_into::<cfg::LogLevel>().ok())
        .unwrap_or_default();
    let retention = effective
        .get("daemon")
        .and_then(|d| d.get("log_retention_days"))
        .and_then(Value::as_integer)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(7);
    (level, retention)
}

/// Starts logging to the Tessera log directory.
#[must_use]
pub fn init_logging(effective: &Table, stderr: bool) -> tessera_common::logging::LogGuard {
    let (level, retention_days) = log_options(effective);
    tessera_common::logging::init(&tessera_common::logging::LogOptions {
        app: "tessera-settings",
        level,
        retention_days,
        stderr,
    })
}

/// Keeps a file watch alive; dropping it stops watching.
pub struct FileWatch {
    _inner: Box<dyn std::any::Any + Send>,
}

impl std::fmt::Debug for FileWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FileWatch")
    }
}

/// Calls `on_change` (debounced, on a background thread) when `file` changes.
pub fn watch_file(file: &Path, on_change: impl Fn() + Send + 'static) -> Result<FileWatch, String> {
    cfg::watch::watch_files(&[file.to_path_buf()], on_change)
        .map(|w| FileWatch { _inner: Box::new(w) })
        .map_err(|e| e.to_string())
}

/// komorebi files to migrate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KomorebiFiles {
    /// `komorebi.json`.
    pub komorebi_json: Option<PathBuf>,
    /// `applications.json` (when not given, the files referenced by `komorebi.json` are used).
    pub applications_json: Option<PathBuf>,
    /// `whkdrc`.
    pub whkdrc: Option<PathBuf>,
    /// `komorebi.ahk`.
    pub ahk: Option<PathBuf>,
    /// `komorebi.bar.json`.
    pub bar_json: Option<PathBuf>,
}

/// Looks for komorebi files in the standard locations.
#[must_use]
pub fn discover_komorebi() -> KomorebiFiles {
    let d = cfg::migrate::discover();
    KomorebiFiles {
        komorebi_json: d.komorebi_json,
        applications_json: d.applications_json,
        whkdrc: d.whkdrc,
        ahk: d.ahk,
        bar_json: d.bar_json,
    }
}

/// Looks for the other komorebi files next to a `komorebi.json`.
#[must_use]
pub fn discover_near(komorebi_json: &Path) -> KomorebiFiles {
    let d = cfg::migrate::discover_near(komorebi_json);
    KomorebiFiles {
        komorebi_json: Some(komorebi_json.to_path_buf()),
        applications_json: d.applications_json,
        whkdrc: d.whkdrc,
        ahk: d.ahk,
        bar_json: d.bar_json,
    }
}

/// Result of a komorebi migration, before anything is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationPreview {
    /// The resulting `tessera.toml`.
    pub toml: String,
    /// The migration report (Markdown).
    pub report: String,
    /// Number of migrated, approximated and skipped items.
    pub counts: [usize; 3],
    /// Findings when the result is loaded together with the machine files.
    pub problems: Vec<String>,
    /// Hotkeys were migrated (whkd/AutoHotkey must be stopped).
    pub has_hotkeys: bool,
}

fn read_optional(path: Option<&Path>) -> Result<Option<String>, String> {
    match path {
        Some(p) => {
            let bytes = std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
            cfg::decode_text(&bytes).map(Some).map_err(|e| format!("{}: {e}", p.display()))
        }
        None => Ok(None),
    }
}

/// Converts the given komorebi files (blocking file IO). `target` is the configuration file the
/// result is meant for (to check it together with the machine files).
pub fn migrate_komorebi(files: &KomorebiFiles, target: &Path) -> Result<MigrationPreview, String> {
    use cfg::migrate::{MigrationInput, ReportLevel};
    let komorebi_json = read_optional(files.komorebi_json.as_deref())?;
    let base = files.komorebi_json.as_deref().and_then(Path::parent).unwrap_or(Path::new(".")).to_path_buf();
    let application_files: Vec<PathBuf> = match (&files.applications_json, &komorebi_json) {
        (Some(p), _) => vec![p.clone()],
        (None, Some(text)) => {
            cfg::migrate::applications_paths(text, &base).into_iter().filter(|p| p.is_file()).collect()
        }
        (None, None) => Vec::new(),
    };
    if komorebi_json.is_none() && files.whkdrc.is_none() && files.ahk.is_none() && application_files.is_empty() {
        return Err("no komorebi configuration was given".into());
    }
    let custom_layouts = match &komorebi_json {
        Some(text) => cfg::migrate::read_custom_layouts(text, &base),
        None => Default::default(),
    };
    let mut applications = Vec::new();
    for p in &application_files {
        applications.extend(read_optional(Some(p))?);
    }
    let mut applications = applications.into_iter();
    let whkdrc = read_optional(files.whkdrc.as_deref())?;
    let ahk = if whkdrc.is_some() { None } else { read_optional(files.ahk.as_deref())? };
    let input = MigrationInput {
        komorebi_json,
        applications_json: applications.next(),
        extra_applications_json: applications.collect(),
        whkdrc,
        ahk,
        bar_json: read_optional(files.bar_json.as_deref())?,
        yasb_config: None,
        yasb_styles: None,
        custom_layouts,
    };
    let (config, report) = cfg::migrate::migrate(&input);
    let body = config.to_minimal_toml().map_err(|e| format!("cannot serialize the result: {e}"))?;
    let toml = format!(
        "#:schema https://raw.githubusercontent.com/axelcypher/windowmanager/main/schema/tessera.schema.json\n\
         # Migrated from komorebi by the Tessera settings. Values not listed here use Tessera's defaults.\n\n{body}"
    );
    if let Some(e) = text_error(&toml, "migrated configuration") {
        return Err(format!("internal error: the migrated configuration does not load: {e}"));
    }
    let problems = match cfg::load_from_str(&cfg::Sources::standard(Some(target)), &toml, &cfg::LoadOptions::standard())
    {
        Ok(loaded) => loaded.warnings.iter().map(ToString::to_string).collect(),
        Err(cfg::ConfigError::Invalid(d)) => d.iter().map(ToString::to_string).collect(),
        Err(e) => vec![e.to_string()],
    };
    Ok(MigrationPreview {
        report: report.to_markdown(),
        counts: [
            report.count(ReportLevel::Migrated),
            report.count(ReportLevel::Approximated),
            report.count(ReportLevel::Skipped),
        ],
        problems,
        has_hotkeys: report.hotkey_bindings.is_some_and(|n| n > 0),
        toml,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_schema() {
        let d = builtin_defaults();
        assert!(d.contains_key("general"));
        // Declaration order is preserved (daemon is the first field of Config).
        assert_eq!(d.keys().next().map(String::as_str), Some("daemon"));
        assert!(schema_json().get("$defs").is_some());
        assert!(default_template().contains("[general]"));
    }

    #[test]
    fn validation_maps_paths() {
        let mut t = builtin_defaults();
        t["general"].as_table_mut().unwrap().insert("resize_delta".into(), Value::Integer(0));
        let problems = validate(&t);
        assert!(
            problems.iter().any(|p| p.path.to_string() == "general.resize_delta" && p.severity == Severity::Error),
            "{problems:?}"
        );
        assert!(structure_error(&toml::from_str("[general]\nnope = 1\n").unwrap()).is_some());
        assert!(structure_error(&toml::from_str("[general]\nresize_delta = 3\n").unwrap()).is_none());
        assert!(text_error("[general\n", "x").is_some());
    }

    #[test]
    fn pre_save_check() {
        let file = std::env::temp_dir().join(format!("tessera-settings-check-{}.toml", std::process::id()));
        assert!(check_before_save(&file, "[general]\nresize_delta = 30\n").is_ok());
        let errors = check_before_save(&file, "[general]\nresize_delta = 0\n").unwrap_err();
        assert!(errors.iter().any(|e| e.contains("resize_delta")), "{errors:?}");
        assert!(check_before_save(&file, "[general\n").is_err());
    }

    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("Shift + Alt + H").as_deref(), Ok("alt+shift+h"));
        assert!(parse_hotkey("hyper+x").is_err());
        assert!(key_names().contains(&"bracketleft"));
    }

    #[test]
    fn decoding() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFa = 1").unwrap(), "a = 1");
        assert_eq!(decode_text(&[0xFF, 0xFE, b'a', 0]).unwrap(), "a");
        assert!(decode_text(&[0xC3]).is_err());
    }

    #[test]
    fn machine_layers_without_files() {
        let l = layers_from(None, Some(PathBuf::from("/nonexistent/policy.toml")), &cfg::LoadOptions::unverified());
        assert_eq!(l.machine, l.builtin);
        assert!(l.locked.is_empty());
        assert!(l.policy_file.is_none());
    }

    #[test]
    fn machine_layers_with_files() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-layers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let defaults = dir.join("defaults.toml");
        let policy = dir.join("policy.toml");
        std::fs::write(&defaults, "[general]\nresize_delta = 10\n[[rules]]\nexe = \"a.exe\"\n").unwrap();
        std::fs::write(
            &policy,
            "[policy]\nappend = [\"rules\"]\n[layout]\ncontainer_padding = 0\n[[rules]]\nexe = \"b.exe\"\n",
        )
        .unwrap();
        let l = layers_from(Some(defaults.clone()), Some(policy.clone()), &cfg::LoadOptions::unverified());
        assert_eq!(l.error, None);
        assert_eq!(l.machine["general"]["resize_delta"].as_integer(), Some(10));
        assert_eq!(l.policy["layout"]["container_padding"].as_integer(), Some(0));
        assert_eq!(l.locked, vec![KeyPath::parse("layout.container_padding")], "leaf keys only");
        assert!(l.machine_keys.contains(&KeyPath::parse("general.resize_delta")));
        let appended = l.appended_to(&KeyPath::parse("rules")).unwrap();
        assert_eq!(appended.len(), 1, "only the policy's own entry");
        assert_eq!(appended[0]["exe"].as_str(), Some("b.exe"));
        assert_eq!(l.defaults_file.as_deref(), Some(defaults.as_path()));
        assert_eq!(l.policy_file.as_deref(), Some(policy.as_path()));
        // A key this version does not know is a note (a policy may be written for a newer
        // version); an invalid value is an error.
        std::fs::write(&policy, "[layout]\nbogus = 0\n").unwrap();
        let l = layers_from(None, Some(policy.clone()), &cfg::LoadOptions::unverified());
        assert_eq!(l.error, None);
        assert!(l.notes.iter().any(|n| n.contains("layout.bogus")), "{:?}", l.notes);
        std::fs::write(&policy, "[layout]\ncontainer_padding = \"x\"\n").unwrap();
        let l = layers_from(None, Some(policy), &cfg::LoadOptions::unverified());
        assert!(l.error.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_options_from_values() {
        let t: Table = toml::from_str("[daemon]\nlog_level = \"debug\"\nlog_retention_days = 3\n").unwrap();
        assert_eq!(log_options(&t), (cfg::LogLevel::Debug, 3));
        assert_eq!(log_options(&Table::new()), (cfg::LogLevel::Info, 7));
    }

    #[test]
    fn migration_from_files() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-migrate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let whkdrc = dir.join("whkdrc");
        std::fs::write(&whkdrc, ".shell pwsh\n\nalt + h : komorebic focus left\n").unwrap();
        let files = KomorebiFiles { whkdrc: Some(whkdrc), ..KomorebiFiles::default() };
        let preview = migrate_komorebi(&files, &dir.join("tessera.toml")).unwrap();
        assert!(preview.toml.contains("focus left"), "{}", preview.toml);
        assert!(preview.has_hotkeys);
        assert!(preview.report.contains("migration report"));
        assert!(migrate_komorebi(&KomorebiFiles::default(), &dir.join("tessera.toml")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
