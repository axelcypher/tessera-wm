//! Adapter for `tessera_config`.
//!
//! **Every** use of the `tessera_config` API in this crate goes through this module, so that
//! changes of that API only need to be followed here. The rest of the crate works with plain
//! TOML values ([`toml::Table`]), [`KeyPath`]s and the types defined below.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tessera_config as cfg;
use toml::{Table, Value};

use crate::keypath::{KeyPath, Seg};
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

/// The JSON schema of `tessera.toml`, as the settings show it: every description in the neutral
/// wording of [`crate::strings::neutral_help`] (the labels' tooltips, the descriptions of choices,
/// the help lines and the search all take their texts from here).
#[must_use]
pub fn schema_json() -> serde_json::Value {
    let mut schema = serde_json::from_str(&cfg::Config::json_schema()).unwrap_or(serde_json::Value::Bool(true));
    neutral_descriptions(&mut schema);
    schema
}

/// Rewords every `description` of `schema` with [`crate::strings::neutral_help`].
fn neutral_descriptions(schema: &mut serde_json::Value) {
    match schema {
        serde_json::Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                match value {
                    serde_json::Value::String(text) if key == "description" => {
                        if let std::borrow::Cow::Owned(neutral) = crate::strings::neutral_help(text) {
                            *text = neutral;
                        }
                    }
                    _ => neutral_descriptions(value),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(neutral_descriptions),
        _ => {}
    }
}

/// `text` without the names of the programs the import supports (see
/// [`cfg::migrate::neutral_text`]).
#[must_use]
pub fn neutral_text(text: &str) -> String {
    cfg::migrate::neutral_text(text)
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
    /// The policy as the loader merges it on top of the user file: the values of its locked keys
    /// and its empty tables (which create their key, e.g. an empty `[wallpaper.params.aurora]`);
    /// without the arrays it appends to and the keys the loader ignores. Hotkeys in canonical
    /// spelling.
    pub policy_values: Table,
    /// Keys set by the policy (read-only for the user). Leaf keys, exactly like the loader's
    /// `locked_keys`, but as unambiguous segments (`apps."WindowsTerminal.exe"`).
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
    let with_policy = cfg::load_from_with(
        &cfg::Sources { machine_defaults: defaults, user: absent, policy: policy.clone() },
        options,
    );
    match (base, with_policy) {
        (Ok(base), Ok(with_policy)) => {
            layers.machine = Table::try_from(&base.config).unwrap_or_else(|_| layers.builtin.clone());
            layers.policy = Table::try_from(&with_policy.config).unwrap_or_else(|_| layers.machine.clone());
            // The policy file as the loader merged it (only if the loader applied it, i.e. it
            // passed the trust check): it resolves the dotted lock keys and supplies the values.
            let raw_policy = policy
                .as_deref()
                .filter(|p| with_policy.files.iter().any(|f| f.as_path() == *p))
                .and_then(policy_table);
            let trees: Vec<&Table> = raw_policy.iter().chain([&layers.policy]).collect();
            layers.locked = locked_paths(&with_policy.locked_keys, &trees);
            layers.policy_values = Table::new();
            for key in &layers.locked {
                if let Some(v) = trees.iter().find_map(|t| crate::value::get(t, key)) {
                    let _ = crate::value::set(&mut layers.policy_values, key, v.clone());
                }
            }
            // Empty tables set no locked value but create their key in the loader's merge. Keys
            // the loader ignored (unknown to this version) are not in its result.
            for path in raw_policy.as_ref().map(empty_tables).unwrap_or_default() {
                if crate::value::get(&layers.policy, &path).is_some()
                    && crate::value::get(&layers.policy_values, &path).is_none()
                {
                    let _ = crate::value::set(&mut layers.policy_values, &path, Value::Table(Table::new()));
                }
            }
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

/// The empty tables of a layer (a hotkey binding is a value, not a table, see
/// [`is_binding_table`]).
fn empty_tables(table: &Table) -> Vec<KeyPath> {
    fn walk(t: &Table, prefix: &KeyPath, out: &mut Vec<KeyPath>) {
        if is_binding_table(prefix) {
            return;
        }
        for (k, v) in t {
            let path = prefix.key(k.clone());
            match v {
                Value::Table(inner) if inner.is_empty() => out.push(path),
                Value::Table(inner) => walk(inner, &path, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(table, &KeyPath::root(), &mut out);
    out
}

/// The policy file as the loader merges it: its table without the `[policy]` section, with the
/// hotkeys in canonical spelling. `None` if it cannot be read (again).
fn policy_table(path: &Path) -> Option<Table> {
    let bytes = std::fs::read(path).ok()?;
    let text = cfg::decode_text(&bytes).ok()?;
    let mut table: Table = toml::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    table.remove("policy");
    canonicalize_hotkeys(&mut table);
    Some(table)
}

/// The paths of the keys the loader reports as locked.
///
/// The loader joins the segments of a locked key with dots without quoting them (a custom layout
/// or a bar widget named `a.b` gives `layouts.a.b.columns`), so a key containing a dot cannot be
/// split again by its text alone. The keys are therefore looked up in the trees of policy values
/// (the first tree that contains a key wins); keys found nowhere are split at every dot.
fn locked_paths(keys: &[String], trees: &[&Table]) -> Vec<KeyPath> {
    fn walk(t: &Table, prefix: &KeyPath, joined: &str, wanted: &HashSet<&str>, out: &mut Vec<(String, KeyPath)>) {
        for (k, v) in t {
            let path = prefix.key(k.clone());
            let text = if joined.is_empty() { k.clone() } else { format!("{joined}.{k}") };
            for candidate in [text.clone(), path.to_string()] {
                if wanted.contains(candidate.as_str()) {
                    out.push((candidate, path.clone()));
                }
            }
            if let Value::Table(inner) = v {
                walk(inner, &path, &text, wanted, out);
            }
        }
    }
    let mut remaining: HashSet<&str> = keys.iter().map(String::as_str).collect();
    let mut paths: Vec<KeyPath> = Vec::new();
    for tree in trees {
        if remaining.is_empty() {
            break;
        }
        let mut found = Vec::new();
        walk(tree, &KeyPath::root(), "", &remaining, &mut found);
        for (key, path) in found {
            remaining.remove(key.as_str());
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    // Keys that are in no tree (e.g. a value the configuration types do not serialize).
    for key in keys.iter().filter(|k| remaining.contains(k.as_str())) {
        let path = KeyPath::parse(key);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// The canonical spelling of a key combination (`Alt + H` → `alt+h`), as the loader compares
/// hotkeys; `None` if `text` is not a valid key combination.
#[must_use]
pub fn canonical_hotkey(text: &str) -> Option<String> {
    parse_hotkey(text).ok()
}

/// Whether the table at `path` holds hotkey bindings (`hotkeys.bindings` or
/// `hotkeys.modes.<mode>.bindings`): the loader compares their keys by key combination.
#[must_use]
pub fn is_binding_table(path: &KeyPath) -> bool {
    let key = |s: &Seg, name: &str| matches!(s, Seg::Key(k) if k == name);
    match path.segments() {
        [h, b] => key(h, "hotkeys") && key(b, "bindings"),
        [h, m, Seg::Key(_), b] => key(h, "hotkeys") && key(m, "modes") && key(b, "bindings"),
        _ => false,
    }
}

/// The keys of a binding table as the loader merges them: `(written, merged)` pairs in the
/// order of the table. The loader rewrites every key into its canonical spelling unless that
/// spelling is already present (then both stay, and the validation reports the duplicate).
#[must_use]
pub fn binding_keys(bindings: &Table) -> Vec<(String, String)> {
    let mut present: HashSet<String> = bindings.keys().cloned().collect();
    let mut out = Vec::with_capacity(bindings.len());
    for key in bindings.keys() {
        let merged = match canonical_hotkey(key) {
            Some(canonical) if canonical != *key && !present.contains(&canonical) => {
                present.remove(key);
                present.insert(canonical.clone());
                canonical
            }
            _ => key.clone(),
        };
        out.push((key.clone(), merged));
    }
    out
}

/// Rewrites the keys of the binding tables of one configuration layer into their canonical
/// spelling, like the loader does for every layer before merging (see [`binding_keys`]). The
/// bindings keep their order.
pub fn canonicalize_hotkeys(table: &mut Table) {
    fn rewrite(bindings: &mut Table) {
        for (written, merged) in binding_keys(bindings) {
            if written != merged {
                let entries = std::mem::take(bindings);
                bindings
                    .extend(entries.into_iter().map(|(k, v)| if k == written { (merged.clone(), v) } else { (k, v) }));
            }
        }
    }
    let Some(Value::Table(hotkeys)) = table.get_mut("hotkeys") else { return };
    if let Some(Value::Table(bindings)) = hotkeys.get_mut("bindings") {
        rewrite(bindings);
    }
    if let Some(Value::Table(modes)) = hotkeys.get_mut("modes") {
        for (_, mode) in modes.iter_mut() {
            if let Value::Table(mode) = mode
                && let Some(Value::Table(bindings)) = mode.get_mut("bindings")
            {
                rewrite(bindings);
            }
        }
    }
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
/// `user_file`, together with the machine files, exactly like the daemon will.
///
/// * The daemon loads it: `Ok` without notes.
/// * The machine files fail on their own (Tessera refuses to start whatever the user file
///   contains, and only an administrator can fix them) and `text` loads on its own: `Ok` with
///   the reasons as notes, so that the user can still save their own changes and is told why
///   Tessera will not load them yet.
/// * Otherwise: `Err` with the error messages; nothing must be written.
pub fn check_before_save(user_file: &Path, text: &str) -> Result<Vec<String>, Vec<String>> {
    check_with_sources(&cfg::Sources::standard(Some(user_file)), text, &cfg::LoadOptions::standard())
}

fn check_with_sources(
    sources: &cfg::Sources,
    text: &str,
    options: &cfg::LoadOptions,
) -> Result<Vec<String>, Vec<String>> {
    let messages = |e: cfg::ConfigError| match e {
        cfg::ConfigError::Invalid(diagnostics) => diagnostics.iter().map(ToString::to_string).collect(),
        other => vec![other.to_string()],
    };
    let Err(combined) = cfg::load_from_str(sources, text, options) else { return Ok(Vec::new()) };
    if cfg::load_from_str(sources, "", options).is_ok() {
        // The machine files load without the user file: the combination is the user's to fix.
        return Err(messages(combined));
    }
    let alone = cfg::Sources { machine_defaults: None, user: sources.user.clone(), policy: None };
    match cfg::load_from_str(&alone, text, options) {
        Ok(_) => {
            tracing::warn!("the machine configuration files do not load: {combined}");
            Ok(messages(combined))
        }
        Err(own) => Err(messages(own)),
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

/// komorebi and yasb files to migrate.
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
    /// yasb's `config.yaml`: its bar is migrated instead of `komorebi.bar.json`.
    pub yasb_config: Option<PathBuf>,
    /// yasb's `styles.css` (when not given: `styles.css` next to `config.yaml`, if it exists).
    pub yasb_styles: Option<PathBuf>,
}

/// Looks for komorebi files in the standard locations (yasb's files are only used when given,
/// like `tesserac migrate --yasb`).
#[must_use]
pub fn discover_komorebi() -> KomorebiFiles {
    let d = cfg::migrate::discover();
    KomorebiFiles {
        komorebi_json: d.komorebi_json,
        applications_json: d.applications_json,
        whkdrc: d.whkdrc,
        ahk: d.ahk,
        bar_json: d.bar_json,
        yasb_config: None,
        yasb_styles: None,
    }
}

/// "Look in the usual places" of the import: the komorebi files in their standard locations and
/// a yasb bar in `YASB_CONFIG_HOME` or `%USERPROFILE%\.config\yasb`. A yasb bar found there is
/// used instead of `komorebi.bar.json` (komorebi's quickstart writes that file whether the bar is
/// used or not); its `styles.css` is taken from next to it.
#[must_use]
pub fn discover_usual() -> KomorebiFiles {
    let mut files = discover_komorebi();
    let yasb_home = std::env::var_os("YASB_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| cfg::paths::home_dir().map(|h| h.join(".config").join("yasb")));
    if let Some(config) = yasb_home.map(|d| d.join("config.yaml")).filter(|p| p.is_file()) {
        files.bar_json = None;
        files.yasb_styles = Some(config.with_file_name("styles.css")).filter(|p| p.is_file());
        files.yasb_config = Some(config);
    }
    files
}

/// The kind of a file of the import (see [`cfg::migrate::detect`]).
pub use cfg::migrate::FileKind;

/// Reads the file at `path` and tells which kind of file to import it is (`None`: none of them).
pub fn detect_file(path: &Path) -> Result<Option<FileKind>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read the file: {e}"))?;
    let text = cfg::decode_text(&bytes).map_err(|e| format!("Cannot read the file: {e}"))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(cfg::migrate::detect(&name, &text))
}

/// Puts the file at `path` of `kind` into its place in `files` (a hotkey file replaces a hotkey
/// script and the other way round, and the same for the two kinds of bar).
pub fn place_file(files: &mut KomorebiFiles, kind: FileKind, path: PathBuf) {
    match kind {
        FileKind::KomorebiJson => files.komorebi_json = Some(path),
        FileKind::ApplicationsJson => files.applications_json = Some(path),
        FileKind::Whkdrc => {
            files.ahk = None;
            files.whkdrc = Some(path);
        }
        FileKind::Ahk => {
            files.whkdrc = None;
            files.ahk = Some(path);
        }
        FileKind::BarJson => {
            files.yasb_config = None;
            files.bar_json = Some(path);
        }
        FileKind::YasbConfig => {
            files.bar_json = None;
            files.yasb_config = Some(path);
        }
        FileKind::YasbStyles => files.yasb_styles = Some(path),
    }
}

/// yasb's stylesheet for `files`: the given one, else `styles.css` next to `config.yaml` (if
/// it exists), like `tesserac migrate --yasb`.
#[must_use]
pub fn yasb_styles_path(files: &KomorebiFiles) -> Option<PathBuf> {
    files.yasb_styles.clone().or_else(|| {
        let next_to = files.yasb_config.as_ref()?.with_file_name("styles.css");
        next_to.is_file().then_some(next_to)
    })
}

/// One setting the import approximated or skipped: the kind of settings it belongs to
/// ("Hotkeys", "Bar", ...) and what happened, without the names of other programs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewItem {
    pub setting: String,
    pub message: String,
}

/// Result of a komorebi migration, before anything is written. Every text is in the neutral
/// wording ([`cfg::migrate::Wording::Neutral`]): the settings never name the other programs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationPreview {
    /// The resulting `tessera.toml`.
    pub toml: String,
    /// The report (Markdown).
    pub report: String,
    /// Number of imported, approximated and skipped items.
    pub counts: [usize; 3],
    /// The approximated settings.
    pub approximated: Vec<PreviewItem>,
    /// The skipped settings.
    pub skipped: Vec<PreviewItem>,
    /// Findings when the result is loaded together with the machine files.
    pub problems: Vec<String>,
    /// Hotkeys were imported (the program that handled them so far must be stopped).
    pub has_hotkeys: bool,
}

/// Reads a file of the import; `kind` names it in the error (paths are not shown: they usually
/// contain the names of the other programs).
fn read_optional(path: Option<&Path>, kind: &str) -> Result<Option<String>, String> {
    match path {
        Some(p) => {
            let bytes = std::fs::read(p).map_err(|e| format!("Cannot read the {kind}: {e}"))?;
            cfg::decode_text(&bytes).map(Some).map_err(|e| format!("Cannot read the {kind}: {e}"))
        }
        None => Ok(None),
    }
}

/// The error of an import without files.
pub const NO_FILES: &str = "No files to import were given.";

/// Converts the given komorebi and yasb files (blocking file IO). `target` is the configuration
/// file the result is meant for (to check it together with the machine files).
pub fn migrate_komorebi(files: &KomorebiFiles, target: &Path) -> Result<MigrationPreview, String> {
    use cfg::migrate::{MigrationInput, ReportLevel, Wording};
    let komorebi_json = read_optional(files.komorebi_json.as_deref(), "window settings")?;
    let base = files.komorebi_json.as_deref().and_then(Path::parent).unwrap_or(Path::new(".")).to_path_buf();
    let application_files: Vec<PathBuf> = match (&files.applications_json, &komorebi_json) {
        (Some(p), _) => vec![p.clone()],
        (None, Some(text)) => {
            cfg::migrate::applications_paths(text, &base).into_iter().filter(|p| p.is_file()).collect()
        }
        (None, None) => Vec::new(),
    };
    if komorebi_json.is_none()
        && files.whkdrc.is_none()
        && files.ahk.is_none()
        && application_files.is_empty()
        && files.yasb_config.is_none()
    {
        return Err(NO_FILES.into());
    }
    let custom_layouts = match &komorebi_json {
        Some(text) => cfg::migrate::read_custom_layouts(text, &base),
        None => Default::default(),
    };
    let mut applications = Vec::new();
    for p in &application_files {
        applications.extend(read_optional(Some(p), "app rules")?);
    }
    let mut applications = applications.into_iter();
    let whkdrc = read_optional(files.whkdrc.as_deref(), "hotkeys")?;
    let ahk = if whkdrc.is_some() { None } else { read_optional(files.ahk.as_deref(), "hotkeys")? };
    let input = MigrationInput {
        komorebi_json,
        applications_json: applications.next(),
        extra_applications_json: applications.collect(),
        whkdrc,
        ahk,
        bar_json: read_optional(files.bar_json.as_deref(), "bar settings")?,
        yasb_config: read_optional(files.yasb_config.as_deref(), "bar settings")?,
        yasb_styles: read_optional(yasb_styles_path(files).as_deref(), "bar styles")?,
        custom_layouts,
    };
    let origin = cfg::migrate::origin_phrase(&input, Wording::Neutral);
    let (config, report) = cfg::migrate::migrate_with(&input, Wording::Neutral);
    let body = config.to_minimal_toml().map_err(|e| format!("Cannot convert the settings: {e}"))?;
    let toml = format!(
        "#:schema https://raw.githubusercontent.com/axelcypher/windowmanager/HEAD/schema/tessera.schema.json\n\
         # {origin} by the Tessera settings. Values not listed here use Tessera's defaults.\n\n{body}"
    );
    if let Some(e) = text_error(&toml, "imported configuration") {
        return Err(cfg::migrate::neutral_text(&format!("Internal error: the imported settings do not load: {e}")));
    }
    let problems = match cfg::load_from_str(&cfg::Sources::standard(Some(target)), &toml, &cfg::LoadOptions::standard())
    {
        Ok(loaded) => loaded.warnings.iter().map(ToString::to_string).collect(),
        Err(cfg::ConfigError::Invalid(d)) => d.iter().map(ToString::to_string).collect(),
        Err(e) => vec![e.to_string()],
    };
    let items = |level: ReportLevel| -> Vec<PreviewItem> {
        report
            .entries
            .iter()
            .filter(|e| e.level == level)
            .map(|e| PreviewItem { setting: e.source.to_owned(), message: e.message.clone() })
            .collect()
    };
    Ok(MigrationPreview {
        report: report.to_markdown(),
        counts: [
            report.count(ReportLevel::Migrated),
            report.count(ReportLevel::Approximated),
            report.count(ReportLevel::Skipped),
        ],
        approximated: items(ReportLevel::Approximated),
        skipped: items(ReportLevel::Skipped),
        problems: problems.iter().map(|p: &String| cfg::migrate::neutral_text(p)).collect(),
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
        assert_eq!(check_before_save(&file, "[general]\nresize_delta = 30\n"), Ok(Vec::new()));
        let errors = check_before_save(&file, "[general]\nresize_delta = 0\n").unwrap_err();
        assert!(errors.iter().any(|e| e.contains("resize_delta")), "{errors:?}");
        assert!(check_before_save(&file, "[general\n").is_err());
    }

    /// The exception of the pre-save check: only machine files that fail on their own let a
    /// file through (with a note); a file that fails together with valid machine files is
    /// refused.
    #[test]
    fn pre_save_check_with_machine_files() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-check-machine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let defaults = dir.join("defaults.toml");
        let sources = cfg::Sources { machine_defaults: Some(defaults.clone()), user: dir.join("u.toml"), policy: None };
        let options = cfg::LoadOptions::unverified();
        // Valid machine defaults that bind alt+h and alt+r: a user binding of the same
        // combination is not a duplicate, but a semantic error of the combination (a mode
        // entered with a globally bound combination) is the user's to fix.
        std::fs::write(&defaults, "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\"alt+r\" = \"retile\"\n").unwrap();
        assert_eq!(check_with_sources(&sources, "[hotkeys.bindings]\n\"Alt + H\" = \"close\"\n", &options), Ok(vec![]));
        let mode = "[hotkeys.modes.resize]\nenter = \"alt+r\"\n";
        let alone = cfg::Sources { machine_defaults: None, ..sources.clone() };
        assert_eq!(check_with_sources(&alone, mode, &options), Ok(vec![]), "valid on its own");
        let errors = check_with_sources(&sources, mode, &options).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("global binding")), "{errors:?}");
        // Machine defaults that fail on their own: the user's own valid file can be saved, with
        // a note; an invalid user file is still refused.
        std::fs::write(&defaults, "[general]\nresize_delta = 0\n").unwrap();
        let notes = check_with_sources(&sources, "[general]\nfocus_follows_mouse = true\n", &options).unwrap();
        assert!(notes.iter().any(|n| n.contains("resize_delta")), "{notes:?}");
        assert!(check_with_sources(&sources, "[general]\nbogus = 1\n", &options).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hotkey_canonicalization_like_the_loader() {
        let t: Table = toml::from_str(
            "[hotkeys.bindings]\n\"Alt + H\" = \"focus left\"\n\"x\" = \"close\"\n\"Win+Enter\" = \"retile\"\n\"alt+l\" = \"focus right\"\n\"Alt+L\" = \"close\"\n[hotkeys.modes.resize.bindings]\n\"Shift + H\" = \"retile\"\n",
        )
        .unwrap();
        let bindings = t["hotkeys"]["bindings"].as_table().unwrap();
        let keys = binding_keys(bindings);
        assert_eq!(
            keys,
            [
                ("Alt + H".to_owned(), "alt+h".to_owned()),
                ("x".to_owned(), "x".to_owned()),
                ("Win+Enter".to_owned(), "win+enter".to_owned()),
                ("alt+l".to_owned(), "alt+l".to_owned()),
                ("Alt+L".to_owned(), "Alt+L".to_owned()),
            ],
            "a key whose canonical spelling is present stays (the duplicate is reported)"
        );
        let mut c = t.clone();
        canonicalize_hotkeys(&mut c);
        let order: Vec<&String> = c["hotkeys"]["bindings"].as_table().unwrap().keys().collect();
        assert_eq!(order, ["alt+h", "x", "win+enter", "alt+l", "Alt+L"], "the order is kept");
        assert!(c["hotkeys"]["modes"]["resize"]["bindings"].get("shift+h").is_some());
        // Exactly what the loader merges.
        let dir = std::env::temp_dir().join(format!("tessera-settings-canon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sources = cfg::Sources { machine_defaults: None, user: dir.join("u.toml"), policy: None };
        let text = "[hotkeys.bindings]\n\"Alt + H\" = \"focus left\"\n\"Win+Enter\" = \"retile\"\n";
        let loaded = cfg::load_from_str(&sources, text, &cfg::LoadOptions::unverified()).unwrap();
        let mut mine: Table = toml::from_str(text).unwrap();
        canonicalize_hotkeys(&mut mine);
        let theirs = Table::try_from(&loaded.config).unwrap();
        for key in mine["hotkeys"]["bindings"].as_table().unwrap().keys() {
            assert!(theirs["hotkeys"]["bindings"].get(key).is_some(), "{key}");
        }
        assert!(is_binding_table(&KeyPath::parse("hotkeys.bindings")));
        assert!(is_binding_table(&KeyPath::parse("hotkeys.modes.resize.bindings")));
        assert!(!is_binding_table(&KeyPath::parse("hotkeys.modes")));
        assert!(!is_binding_table(&KeyPath::parse("bar.widgets")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn locked_keys_with_dots_are_resolved() {
        let policy: Table = toml::from_str(
            "[hotkeys.bindings.\"alt+h\"]\ndefault = \"focus left\"\napps = { \"WindowsTerminal.exe\" = \"pass\" }\n",
        )
        .unwrap();
        let keys = vec![
            "hotkeys.bindings.alt+h.default".to_owned(),
            "hotkeys.bindings.alt+h.apps.WindowsTerminal.exe".to_owned(),
            "general.not_serialized".to_owned(),
        ];
        let paths: Vec<String> = locked_paths(&keys, &[&policy]).iter().map(ToString::to_string).collect();
        assert_eq!(
            paths,
            [
                "hotkeys.bindings.\"alt+h\".default",
                "hotkeys.bindings.\"alt+h\".apps.\"WindowsTerminal.exe\"",
                "general.not_serialized"
            ]
        );
        // Quoted keys (should the loader quote them one day) are found as well.
        let quoted = vec!["hotkeys.bindings.\"alt+h\".apps.\"WindowsTerminal.exe\"".to_owned()];
        assert_eq!(locked_paths(&quoted, &[&policy]).len(), 1);
        assert_eq!(locked_paths(&quoted, &[&policy])[0].last_key(), Some("WindowsTerminal.exe"));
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

    /// P6-N13: empty tables of the policy are merged like the loader merges them (they create
    /// their key); unknown ones are ignored like the loader ignores them.
    #[test]
    fn empty_tables_of_the_policy() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let policy = dir.join("policy.toml");
        std::fs::write(&policy, "[wallpaper.params.aurora]\n[general]\n[bogus]\n[hotkeys.bindings.\"alt+h\"]\n")
            .unwrap();
        let l = layers_from(None, Some(policy), &cfg::LoadOptions::unverified());
        assert_eq!(l.error, None);
        let aurora = KeyPath::parse("wallpaper.params.aurora");
        assert_eq!(crate::value::get(&l.policy_values, &aurora), Some(&Value::Table(Table::new())));
        assert!(!l.policy_values.contains_key("bogus"), "the loader ignores unknown keys");
        assert_eq!(l.locked, vec![KeyPath::parse("hotkeys.bindings.\"alt+h\"")], "a binding is a value");
        let t: Table = toml::from_str("[a]\n[b.c]\n[d]\nx = 1\n[hotkeys.bindings.\"alt+h\"]\n").unwrap();
        let found: Vec<String> = empty_tables(&t).iter().map(ToString::to_string).collect();
        assert_eq!(found, ["a", "b.c"]);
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
        assert!(preview.report.starts_with("# Imported settings"), "{}", preview.report);
        assert!(preview.toml.contains("# Imported by the Tessera settings."), "{}", preview.toml);
        assert_eq!(migrate_komorebi(&KomorebiFiles::default(), &dir.join("tessera.toml")), Err(NO_FILES.to_owned()));
        let missing = KomorebiFiles { whkdrc: Some(dir.join("komorebi").join("whkdrc")), ..KomorebiFiles::default() };
        let error = migrate_komorebi(&missing, &dir.join("tessera.toml")).unwrap_err();
        assert!(error.starts_with("Cannot read the hotkeys: "), "{error}");
        assert!(!crate::strings::names_other_programs(&error), "no path in the error: {error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A yasb bar (config.yaml, with the styles.css next to it unless another one is given) is
    /// imported like `tesserac migrate --yasb`.
    #[test]
    fn migration_from_yasb() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-yasb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let yasb = dir.join("yasb");
        std::fs::create_dir_all(&yasb).unwrap();
        let config = yasb.join("config.yaml");
        std::fs::write(
            &config,
            "bars:\n  main:\n    widgets: { left: [\"clock\"], right: [\"cpu\"] }\nwidgets:\n  clock: { type: \"yasb.clock.ClockWidget\", options: { label: \"{%H:%M}\" } }\n  cpu: { type: \"yasb.cpu.CpuWidget\" }\n",
        )
        .unwrap();
        std::fs::write(yasb.join("styles.css"), "* { font-family: \"Cascadia Code\"; font-size: 13px; }\n").unwrap();
        let other_css = dir.join("other.css");
        std::fs::write(&other_css, "* { font-family: \"Segoe UI\"; }\n").unwrap();
        let target = dir.join("tessera.toml");

        let files = KomorebiFiles { yasb_config: Some(config.clone()), ..KomorebiFiles::default() };
        assert_eq!(yasb_styles_path(&files), Some(yasb.join("styles.css")), "styles.css next to config.yaml");
        let preview = migrate_komorebi(&files, &target).unwrap();
        assert!(preview.toml.contains("# Imported by the Tessera settings."), "{}", preview.toml);
        assert!(!crate::strings::names_other_programs(&preview.toml.lines().take(3).collect::<String>()));
        let t: Table = toml::from_str(&preview.toml).unwrap();
        assert_eq!(t["bar"]["font_family"].as_str(), Some("Cascadia Code"), "{}", preview.toml);
        assert!(
            t["bar"]["left"].as_array().is_some_and(|l| l.iter().any(|w| w.as_str() == Some("clock"))),
            "{}",
            preview.toml
        );
        assert!(!preview.report.contains("no styles.css was given"), "{}", preview.report);
        assert!(!preview.has_hotkeys);

        // An explicitly given stylesheet wins.
        let files = KomorebiFiles { yasb_styles: Some(other_css), ..files };
        let preview = migrate_komorebi(&files, &target).unwrap();
        let t: Table = toml::from_str(&preview.toml).unwrap();
        assert_eq!(t["bar"]["font_family"].as_str(), Some("Segoe UI"));

        // Without a stylesheet the report says so.
        std::fs::remove_file(yasb.join("styles.css")).unwrap();
        let files = KomorebiFiles { yasb_config: Some(config), ..KomorebiFiles::default() };
        assert_eq!(yasb_styles_path(&files), None);
        let preview = migrate_komorebi(&files, &target).unwrap();
        assert!(preview.report.contains("no styles.css was given"), "{}", preview.report);
        assert!(
            preview
                .approximated
                .iter()
                .chain(&preview.skipped)
                .all(|i| !crate::strings::names_other_programs(&i.message)),
            "{preview:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
