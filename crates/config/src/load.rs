//! Loading the configuration from disk.
//!
//! Precedence (lowest to highest): built-in defaults, machine defaults
//! (`C:\ProgramData\Tessera\defaults.toml`), the user file, machine policy
//! (`C:\ProgramData\Tessera\policy.toml`). Every file is parsed on its own first so syntax and
//! schema errors are reported with exact line numbers; the files are then deep-merged:
//!
//! * tables are merged key by key, every other value (including arrays) is replaced by the
//!   higher layer;
//! * a hotkey binding (`[hotkeys.bindings."<keys>"]`, also inside modes) is one value: a higher
//!   layer replaces it as a whole, including its per-application entries;
//! * hotkey combinations are canonicalized before merging (`"Alt + H"` and `"alt+h"` are the
//!   same key), so a policy binding replaces the user's binding of the same keys;
//! * the policy may list arrays in `[policy] append = [...]`; those arrays are **appended** to the
//!   lower layers instead of replacing them (e.g. mandatory `rules` in addition to the user's
//!   rules). Policy entries come last, so they take precedence (`ignore` always wins).
//!
//! Machine files are only read when they are protected against modification by ordinary users
//! (see [`crate::trust`]); otherwise they are skipped with a warning, whatever they contain. Keys
//! that this version of Tessera does not know are warnings in machine files (a policy written for
//! a newer version still applies), but errors in the user file.
//!
//! [`load_from_with`] is strict: any problem is an error. Long running programs use
//! [`load_from_with_fallback`], which never fails and degrades safely: a broken user file or
//! broken machine defaults are left out, and a policy that cannot be applied **fails closed** —
//! the settings it names are locked to the values below it (all settings when not even its keys
//! can be read) and the user file cannot override them.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml::de::{DeTable, DeValue};

use crate::hotkey::Hotkey;
use crate::policy::ALL_SETTINGS;
use crate::validate::{Diagnostic, Severity, validate_with};
use crate::{Config, paths, trust};

/// Maximum accepted configuration file size (protects against accidental huge files).
const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;
/// Upper bound of unknown keys dropped from one machine file (each one costs a parse).
const MAX_UNKNOWN_KEYS: usize = 64;

/// Errors while loading the configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// A file exists but cannot be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: io::Error,
    },
    /// A file exceeds the size limit of 4 MiB.
    #[error("{path} is larger than 4 MiB")]
    TooLarge {
        /// The file.
        path: PathBuf,
    },
    /// A file is not valid TOML or does not match the schema.
    #[error("{origin}: {message}")]
    Parse {
        /// The file (or `merged configuration`).
        origin: String,
        /// The parser message, including line and column when known.
        message: String,
    },
    /// The merged configuration violates semantic rules.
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
    /// Machine defaults (`defaults.toml`), applied below the user file.
    pub machine_defaults: Option<PathBuf>,
    /// The user file (it may not exist).
    pub user: PathBuf,
    /// Machine policy (`policy.toml`), applied above the user file.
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

    /// Every file, whether it exists or not, lowest precedence first. These are the files to
    /// watch for hot reload: a machine file deployed later must be noticed as well.
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::with_capacity(3);
        out.extend(self.machine_defaults.clone());
        out.push(self.user.clone());
        out.extend(self.policy.clone());
        out
    }
}

/// Options of [`load_from_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadOptions {
    /// Only apply machine files that are owned by and writable only by administrators (see
    /// [`crate::trust`]). Disable this for tests and tools that read explicitly given files.
    pub verify_machine_files: bool,
    /// Warn about image and video files the configuration names that do not exist (see
    /// [`crate::validate::validate_with`]). Off where a file on a network drive that is away must
    /// not hold up the caller (the start of the FX service).
    pub check_files: bool,
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self { verify_machine_files: true, check_files: true }
    }
}

impl LoadOptions {
    /// The options used by [`load`] and [`load_from`]: machine files are verified, except in debug
    /// builds whose machine directory was relocated with `TESSERA_MACHINE_HOME`.
    #[must_use]
    pub fn standard() -> Self {
        Self { verify_machine_files: paths::machine_home_override().is_none(), check_files: true }
    }

    /// Options that apply machine files without verifying their permissions.
    #[must_use]
    pub const fn unverified() -> Self {
        Self { verify_machine_files: false, check_files: true }
    }

    /// These options without looking for the image and video files the configuration names.
    #[must_use]
    pub const fn without_file_checks(self) -> Self {
        Self { check_files: false, ..self }
    }
}

/// A successfully loaded configuration.
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    /// The merged configuration.
    pub config: Config,
    /// The user configuration file (it may not exist).
    pub path: PathBuf,
    /// Whether the user file exists.
    pub user_file_exists: bool,
    /// Files that contributed, lowest precedence first.
    pub files: Vec<PathBuf>,
    /// The files the configuration is assembled from, whether they exist or not.
    pub sources: Sources,
    /// Dotted keys set by the machine policy (read-only for users). [`ALL_SETTINGS`] (`"*"`)
    /// means that every setting is locked (a policy that cannot be read, see
    /// [`load_from_with_fallback`]).
    pub locked_keys: Vec<String>,
    /// Dotted paths of the arrays the machine policy appends its entries to
    /// (`[policy] append`). Users keep their own entries in the file, but runtime commands that
    /// change these arrays are refused, see [`LoadedConfig::runtime_locked_keys`].
    pub appended_keys: Vec<String>,
    /// Non-fatal findings: validation warnings, machine files that were skipped, unknown keys in
    /// machine files and user values replaced by the policy.
    pub warnings: Vec<Diagnostic>,
}

impl LoadedConfig {
    /// The keys runtime commands must not change ([`crate::locked_setting_for`]): the locked keys
    /// and the arrays the policy appends to. A runtime change of such an array (e.g. a rule added
    /// with `float-rule`, which is evaluated after the policy's rules) cannot keep the policy's
    /// entries in force.
    #[must_use]
    pub fn runtime_locked_keys(&self) -> Vec<String> {
        self.locked_keys.iter().chain(&self.appended_keys).cloned().collect()
    }

    /// The files to watch for hot reload: all sources, including machine files that do not
    /// exist (yet) and files that were skipped.
    #[must_use]
    pub fn watch_paths(&self) -> Vec<PathBuf> {
        self.sources.paths()
    }

    /// Whether every setting is locked (the policy exists but cannot be read).
    #[must_use]
    pub fn all_settings_locked(&self) -> bool {
        self.locked_keys.iter().any(|k| k == ALL_SETTINGS)
    }

    /// The keys this configuration locks at runtime ([`Self::runtime_locked_keys`]) that `running`
    /// (the runtime locked keys of the configuration in use) does not lock yet, neither directly
    /// nor through a parent table or [`ALL_SETTINGS`].
    ///
    /// A long running program that cannot apply changed files keeps its running configuration,
    /// unless this is not empty: then the machine policy demands more than the running
    /// configuration enforces, and the fallback configuration must be applied (fail closed).
    #[must_use]
    pub fn locks_beyond(&self, running: &[String]) -> Vec<String> {
        self.runtime_locked_keys()
            .into_iter()
            .filter(|key| !running.iter().any(|lock| lock == ALL_SETTINGS || lock_covers(lock, key)))
            .collect()
    }

    /// What a long running program applies when its files changed, given the result of
    /// [`load_with_fallback`] (this configuration and its `error`) and `running`, the runtime
    /// locked keys of the configuration in use: this configuration if it loaded completely or if
    /// the machine policy now locks more than `running` (fail closed, see [`Self::locks_beyond`]),
    /// otherwise the error (the running configuration stays active until the files are fixed).
    ///
    /// # Errors
    ///
    /// `error` when the files cannot be applied completely and the policy does not lock more.
    pub fn into_reload(self, error: Option<String>, running: &[String]) -> Result<Self, String> {
        match error {
            Some(e) if self.locks_beyond(running).is_empty() => Err(e),
            _ => Ok(self),
        }
    }
}

/// Loads the configuration from the standard locations.
pub fn load(user: Option<&Path>) -> Result<LoadedConfig, ConfigError> {
    load_from(&Sources::standard(user))
}

/// Loads the configuration from the standard locations like [`load`], but never fails; see
/// [`load_from_with_fallback`].
#[must_use]
pub fn load_with_fallback(user: Option<&Path>) -> (LoadedConfig, Option<String>) {
    load_from_with_fallback(&Sources::standard(user), &LoadOptions::standard())
}

/// Decodes the bytes of a configuration file: UTF-8 (with or without byte order mark) or UTF-16
/// (as written by Windows PowerShell 5 `Out-File` and Notepad's "Unicode" encoding).
pub fn decode_text(bytes: &[u8]) -> Result<String, String> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(rest.to_vec()).map_err(|e| invalid_utf8(&e));
    }
    let utf16 = |rest: &[u8], le: bool| -> Result<String, String> {
        if !rest.len().is_multiple_of(2) {
            return Err("the file looks like UTF-16 but has an odd number of bytes; save it as UTF-8".into());
        }
        let (pairs, _) = rest.as_chunks::<2>();
        let units: Vec<u16> =
            pairs.iter().map(|&c| if le { u16::from_le_bytes(c) } else { u16::from_be_bytes(c) }).collect();
        String::from_utf16(&units).map_err(|_| "the file is not valid UTF-16; save it as UTF-8".to_owned())
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    if bytes.contains(&0) {
        // UTF-16 without byte order mark: ASCII characters have a zero high byte.
        let zeros_at = |parity: usize| bytes.iter().skip(parity).step_by(2).filter(|b| **b == 0).count();
        let (even, odd) = (zeros_at(0), zeros_at(1));
        if odd > even && bytes.len().is_multiple_of(2) {
            return utf16(bytes, true);
        }
        if even > odd && bytes.len().is_multiple_of(2) {
            return utf16(bytes, false);
        }
        return Err("the file contains NUL bytes; save it as UTF-8 text".into());
    }
    String::from_utf8(bytes.to_vec()).map_err(|e| invalid_utf8(&e))
}

fn invalid_utf8(e: &std::string::FromUtf8Error) -> String {
    format!(
        "the file is not valid UTF-8 (invalid byte at offset {}); save it as UTF-8, e.g. with \
         `Set-Content -Encoding utf8` or your editor's \"Save with encoding\"",
        e.utf8_error().valid_up_to()
    )
}

/// Reads and decodes a file of at most [`MAX_FILE_SIZE`] bytes; `Ok(None)` if it does not exist.
fn read_file(path: &Path) -> Result<Option<String>, ConfigError> {
    match fs::File::open(path) {
        Ok(file) => read_open(file, path).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ConfigError::Io { path: path.to_path_buf(), source }),
    }
}

/// Reads and decodes an opened file of at most [`MAX_FILE_SIZE`] bytes.
fn read_open(file: fs::File, path: &Path) -> Result<String, ConfigError> {
    let io_err = |source| ConfigError::Io { path: path.to_path_buf(), source };
    let meta = file.metadata().map_err(io_err)?;
    if !meta.is_file() {
        return Err(io_err(io::Error::new(io::ErrorKind::InvalidInput, "it is not a regular file")));
    }
    if meta.len() > MAX_FILE_SIZE {
        return Err(ConfigError::TooLarge { path: path.to_path_buf() });
    }
    // The file may grow between the size check and the read: never read more than the limit.
    let mut bytes = Vec::new();
    file.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes).map_err(io_err)?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(ConfigError::TooLarge { path: path.to_path_buf() });
    }
    decode_text(&bytes).map_err(|message| ConfigError::Parse { origin: path.display().to_string(), message })
}

/// Parses one configuration file (structure only, no semantic validation).
pub fn parse_str(text: &str, origin: &str) -> Result<Config, ConfigError> {
    toml::from_str::<Config>(text).map_err(|e| ConfigError::Parse { origin: origin.to_owned(), message: e.to_string() })
}

/// The `[policy]` section of `policy.toml` (not part of [`Config`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct PolicyMeta {
    /// Dotted paths of arrays that are appended to the lower layers instead of replacing them.
    append: Vec<String>,
}

/// The kinds of configuration files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    /// `defaults.toml`.
    MachineDefaults,
    /// The user file.
    User,
    /// `policy.toml`.
    Policy,
}

/// One parsed file.
#[derive(Debug, Clone, Default)]
struct Parsed {
    /// The file as a table (hotkeys canonicalized, unknown keys of machine files removed).
    table: toml::Table,
    /// The `[policy]` section (policy only).
    meta: PolicyMeta,
    /// Keys the file sets but that are left out because they contain a key this version does not
    /// know inside a list or a hotkey binding (machine files only). A policy locks them to the
    /// value below the user file, like keys whose value cannot be applied.
    withheld: Vec<Vec<String>>,
}

/// A step of a path into a TOML document.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Key(String),
    Index(usize),
}

fn display_path(path: &[Segment]) -> String {
    let mut out = String::new();
    for segment in path {
        match segment {
            Segment::Key(k) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(k);
            }
            Segment::Index(i) => out.push_str(&format!("[{i}]")),
        }
    }
    out
}

/// The name of the field of an "unknown field `name`, expected ..." error.
fn unknown_field_name(message: &str) -> Option<&str> {
    message.strip_prefix("unknown field `")?.split('`').next()
}

/// Finds the key that an "unknown field" error points at: a key `name` whose own span is the
/// error span, or (for hand written deserializers, which report the whole table) a key `name`
/// directly inside the table whose header or value has the error span.
fn find_key(table: &DeTable<'_>, name: &str, span: &Range<usize>, prefix: &mut Vec<Segment>) -> Option<Vec<Segment>> {
    for (key, value) in table {
        prefix.push(Segment::Key(key.get_ref().to_string()));
        if key.get_ref() == name && key.span() == *span {
            return Some(prefix.clone());
        }
        let found = match value.get_ref() {
            DeValue::Table(inner) => {
                if (key.span() == *span || value.span() == *span) && inner.get(name).is_some() {
                    prefix.push(Segment::Key(name.to_owned()));
                    let path = prefix.clone();
                    prefix.pop();
                    Some(path)
                } else {
                    find_key(inner, name, span, prefix)
                }
            }
            DeValue::Array(items) => {
                let mut found = None;
                for (i, item) in items.iter().enumerate() {
                    if let DeValue::Table(inner) = item.get_ref() {
                        prefix.push(Segment::Index(i));
                        found = find_key(inner, name, span, prefix);
                        prefix.pop();
                        if found.is_some() {
                            break;
                        }
                    }
                }
                found
            }
            _ => None,
        };
        prefix.pop();
        if found.is_some() {
            return found;
        }
    }
    None
}

fn remove_from_de(table: &mut DeTable<'_>, path: &[Segment]) {
    match path {
        [Segment::Key(k)] => {
            table.remove(k.as_str());
        }
        [Segment::Key(k), rest @ ..] => match table.get_mut(k.as_str()).map(toml::Spanned::get_mut) {
            Some(DeValue::Table(inner)) => remove_from_de(inner, rest),
            Some(DeValue::Array(items)) => {
                if let [Segment::Index(i), rest @ ..] = rest
                    && let Some(DeValue::Table(inner)) = items.get_mut(*i).map(toml::Spanned::get_mut)
                {
                    remove_from_de(inner, rest);
                }
            }
            _ => {}
        },
        _ => {}
    }
}

fn remove_from_table(table: &mut toml::Table, path: &[Segment]) {
    match path {
        [Segment::Key(k)] => {
            table.remove(k);
        }
        [Segment::Key(k), rest @ ..] => match table.get_mut(k) {
            Some(toml::Value::Table(inner)) => remove_from_table(inner, rest),
            Some(toml::Value::Array(items)) => {
                if let [Segment::Index(i), rest @ ..] = rest
                    && let Some(toml::Value::Table(inner)) = items.get_mut(*i)
                {
                    remove_from_table(inner, rest);
                }
            }
            _ => {}
        },
        _ => {}
    }
}

/// Parses one layer: validates its structure against [`Config`] (with line numbers) and returns
/// it as a table. Machine files may contain keys this version does not know: they are removed and
/// reported in `warnings`. Only the policy may contain a `[policy]` section.
fn parse_layer(text: &str, origin: &str, layer: Layer, warnings: &mut Vec<Diagnostic>) -> Result<Parsed, ConfigError> {
    let parse_err = |e: toml::de::Error| ConfigError::Parse { origin: origin.to_owned(), message: e.to_string() };
    let mut unknown: Vec<Vec<Segment>> = Vec::new();
    loop {
        let mut document = DeTable::parse(text).map_err(parse_err)?;
        if layer == Layer::Policy {
            document.get_mut().remove("policy");
        }
        for path in &unknown {
            remove_from_de(document.get_mut(), path);
        }
        // Validate the structure of this file alone first so that errors point at the right line.
        let Err(mut error) = Config::deserialize(toml::de::Deserializer::from(document)) else { break };
        if layer != Layer::User
            && unknown.len() < MAX_UNKNOWN_KEYS
            && let (Some(name), Some(span)) = (unknown_field_name(error.message()), error.span())
            && let Ok(pristine) = DeTable::parse(text)
            && let Some(path) = find_key(pristine.get_ref(), name, &span, &mut Vec::new())
            && !unknown.contains(&path)
        {
            unknown.push(path);
            continue;
        }
        error.set_input(Some(text));
        return Err(parse_err(error));
    }
    let mut table = toml::from_str::<toml::Table>(text).map_err(parse_err)?;
    let mut dropped_rules = BTreeSet::new();
    let mut withheld: Vec<Vec<String>> = Vec::new();
    for path in &unknown {
        let shown = display_path(path);
        match unknown_key_scope(path) {
            UnknownScope::Key => {
                remove_from_table(&mut table, path);
                warnings.push(warning(
                    format!("{origin}: {shown}"),
                    "unknown key, not supported by this version of Tessera; ignored",
                ));
            }
            UnknownScope::Rule(index) => {
                dropped_rules.insert(index);
                warnings.push(warning(
                    format!("{origin}: rules[{index}]"),
                    format!(
                        "rule not applied: `{shown}` is not supported by this version of Tessera (without it, the \
                         rule would match more windows)"
                    ),
                ));
            }
            UnknownScope::Entry(entry) => {
                let consequence = if layer == Layer::Policy {
                    "the setting is locked to the value below the user file"
                } else {
                    "the built-in default applies"
                };
                warnings.push(warning(
                    format!("{origin}: {}", dotted(&entry)),
                    format!(
                        "not applied: `{shown}` is not supported by this version of Tessera (without it, the value \
                         could mean something else); {consequence}"
                    ),
                ));
                if !withheld.contains(&entry) {
                    withheld.push(entry);
                }
            }
        }
    }
    if let Some(toml::Value::Array(rules)) = table.get_mut("rules") {
        for index in dropped_rules.iter().rev() {
            if *index < rules.len() {
                rules.remove(*index);
            }
        }
    }
    let meta = match table.remove("policy") {
        Some(toml::Value::Table(section)) if layer == Layer::Policy => {
            for key in section.keys().filter(|k| *k != "append") {
                warnings.push(warning(
                    format!("{origin}: policy.{key}"),
                    "unknown key, not supported by this version of Tessera; ignored",
                ));
            }
            toml::Value::Table(section).try_into::<PolicyMeta>().map_err(|e| ConfigError::Parse {
                origin: origin.to_owned(),
                message: format!("invalid [policy] section: {e}"),
            })?
        }
        Some(_) if layer == Layer::Policy => {
            return Err(ConfigError::Parse {
                origin: origin.to_owned(),
                message: "invalid [policy] section: expected a table".into(),
            });
        }
        _ => PolicyMeta::default(),
    };
    canonicalize_hotkeys(&mut table);
    for entry in &mut withheld {
        canonicalize_binding_path(entry);
        remove_path(&mut table, entry);
    }
    Ok(Parsed { table, meta, withheld })
}

/// What an unknown key of a machine file affects.
#[derive(Debug, Clone, PartialEq, Eq)]
enum UnknownScope {
    /// A setting in a table: only the key is left out.
    Key,
    /// A condition or option of the rule `rules[i]`: the rule is left out (without the key it
    /// would match more windows).
    Rule(usize),
    /// A key inside a hotkey binding or inside an element of another list: the whole value the
    /// file sets (the binding, the list) is left out.
    Entry(Vec<String>),
}

/// Decides what an unknown key at `path` affects (see [`UnknownScope`]). Dropping a key is only
/// harmless for a setting; inside a rule, a binding or a list element it can change the meaning
/// of the entry (e.g. widen a rule).
fn unknown_key_scope(path: &[Segment]) -> UnknownScope {
    if let [Segment::Key(rules), Segment::Index(i), ..] = path
        && rules == "rules"
    {
        return UnknownScope::Rule(*i);
    }
    let mut keys = Vec::new();
    for segment in path {
        match segment {
            Segment::Key(k) => {
                keys.push(k.clone());
                if merged_as_a_whole(&keys) && keys.len() < path.len() {
                    return UnknownScope::Entry(keys);
                }
            }
            Segment::Index(_) => return UnknownScope::Entry(keys),
        }
    }
    UnknownScope::Key
}

/// Rewrites the key combination of a binding path (`hotkeys.bindings.<keys>`, also in modes)
/// into its canonical spelling, like [`canonicalize_hotkeys`] does for the table.
fn canonicalize_binding_path(path: &mut [String]) {
    if merged_as_a_whole(path)
        && let Some(last) = path.last_mut()
        && let Ok(hotkey) = last.parse::<Hotkey>()
    {
        *last = hotkey.to_string();
    }
}

/// Rewrites the hotkey keys of `[hotkeys.bindings]` and `[hotkeys.modes.*.bindings]` into their
/// canonical spelling (`"Alt + H"` → `"alt+h"`), so that layers address the same key combination
/// with the same table key. A key is left alone if its canonical form is already present, so
/// that duplicates within one file are still reported by the validation.
fn canonicalize_hotkeys(table: &mut toml::Table) {
    let Some(toml::Value::Table(hotkeys)) = table.get_mut("hotkeys") else { return };
    if let Some(toml::Value::Table(bindings)) = hotkeys.get_mut("bindings") {
        canonicalize_keys(bindings);
    }
    if let Some(toml::Value::Table(modes)) = hotkeys.get_mut("modes") {
        for (_, mode) in modes.iter_mut() {
            if let toml::Value::Table(mode) = mode
                && let Some(toml::Value::Table(bindings)) = mode.get_mut("bindings")
            {
                canonicalize_keys(bindings);
            }
        }
    }
}

fn canonicalize_keys(bindings: &mut toml::Table) {
    let keys: Vec<String> = bindings.keys().cloned().collect();
    for key in keys {
        let Ok(hotkey) = key.parse::<Hotkey>() else { continue };
        let canonical = hotkey.to_string();
        if canonical != key
            && !bindings.contains_key(&canonical)
            && let Some(value) = bindings.remove(&key)
        {
            bindings.insert(canonical, value);
        }
    }
}

/// Result of merging one layer.
#[derive(Debug, Default)]
struct Merged {
    /// Leaf paths set (replaced) by the layer.
    set: Vec<Vec<String>>,
    /// Array paths the layer appended to.
    appended: Vec<Vec<String>>,
}

fn dotted(path: &[String]) -> String {
    path.join(".")
}

/// Whether the value at `path` is merged as a whole although it is a table: a hotkey binding
/// (`hotkeys.bindings.<keys>` or `hotkeys.modes.<mode>.bindings.<keys>`). Its per-application
/// entries belong together; merging them key by key would let a lower layer add entries (or a
/// `default`) to a binding of a higher layer.
fn merged_as_a_whole(path: &[String]) -> bool {
    match path {
        [hotkeys, bindings, _] => hotkeys == "hotkeys" && bindings == "bindings",
        [hotkeys, modes, _, bindings, _] => hotkeys == "hotkeys" && modes == "modes" && bindings == "bindings",
        _ => false,
    }
}

fn merge_layer(
    base: &mut toml::Table,
    overlay: toml::Table,
    append: &BTreeSet<String>,
    prefix: &mut Vec<String>,
    out: &mut Merged,
) {
    for (key, value) in overlay {
        prefix.push(key.clone());
        match value {
            toml::Value::Table(o) if !merged_as_a_whole(prefix) => {
                if let Some(toml::Value::Table(b)) = base.get_mut(&key) {
                    merge_layer(b, o, append, prefix, out);
                } else {
                    // Recurse into a fresh table so that leaf keys are reported.
                    let mut fresh = toml::Table::new();
                    merge_layer(&mut fresh, o, append, prefix, out);
                    base.insert(key, toml::Value::Table(fresh));
                }
            }
            toml::Value::Array(items) if append.contains(&dotted(prefix)) => {
                if let Some(toml::Value::Array(existing)) = base.get_mut(&key) {
                    existing.extend(items);
                } else {
                    base.insert(key, toml::Value::Array(items));
                }
                out.appended.push(prefix.clone());
            }
            other => {
                out.set.push(prefix.clone());
                base.insert(key, other);
            }
        }
        prefix.pop();
    }
}

/// Deep-merges `overlay` into `base` like the layers of the configuration: tables are merged
/// recursively (except hotkey bindings, which are replaced as a whole), everything else
/// (including arrays) is replaced. Returns the dotted paths of all leaf keys set by `overlay`.
pub fn merge_tables(base: &mut toml::Table, overlay: toml::Table) -> Vec<String> {
    let mut out = Merged::default();
    merge_layer(base, overlay, &BTreeSet::new(), &mut Vec::new(), &mut out);
    out.set.iter().map(|p| dotted(p)).collect()
}

/// The leaf paths a layer sets (what it would lock as a policy).
fn leaf_paths(table: &toml::Table) -> Vec<Vec<String>> {
    let mut out = Merged::default();
    merge_layer(&mut toml::Table::new(), table.clone(), &BTreeSet::new(), &mut Vec::new(), &mut out);
    out.set
}

fn lookup<'a>(table: &'a toml::Table, path: &[String]) -> Option<&'a toml::Value> {
    let (first, rest) = path.split_first()?;
    let value = table.get(first)?;
    if rest.is_empty() {
        return Some(value);
    }
    match value {
        toml::Value::Table(t) => lookup(t, rest),
        _ => None,
    }
}

/// Removes the value at `path`; returns whether there was one.
fn remove_path(table: &mut toml::Table, path: &[String]) -> bool {
    match path {
        [] => false,
        [key] => table.remove(key).is_some(),
        [key, rest @ ..] => match table.get_mut(key) {
            Some(toml::Value::Table(inner)) => remove_path(inner, rest),
            _ => false,
        },
    }
}

fn warning(path: impl Into<String>, message: impl Into<String>) -> Diagnostic {
    Diagnostic { severity: Severity::Warning, path: path.into(), message: message.into() }
}

/// Reads a machine file. Its permissions are verified **before** anything is read from it, so an
/// untrusted path is skipped with a warning whatever it is (a directory, a huge or binary file).
/// The content is read from the handle that was verified ([`trust::open_machine_file`]).
///
/// Errors are only returned for files that only an administrator can have created (or when
/// verification is disabled): a trusted file that is broken, and a file in a protected directory
/// that cannot be checked or read (it fails closed instead of being ignored).
fn read_machine_file(
    path: &Path,
    options: &LoadOptions,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Option<String>, ConfigError> {
    if !options.verify_machine_files {
        return read_file(path);
    }
    match trust::open_machine_file(path) {
        Ok(None) => Ok(None),
        Ok(Some(file)) => read_open(file, path).map(Some),
        Err(trust::Refusal::Unprotected(reason)) => {
            tracing::warn!(file = %path.display(), %reason, "ignoring an unprotected machine configuration file");
            warnings.push(warning(
                path.display().to_string(),
                format!(
                    "ignored because {reason}. Machine files must be owned by Administrators (or SYSTEM) and must not \
                     be writable by other users; see docs/configuration.md#machine-defaults-and-policy"
                ),
            ));
            Ok(None)
        }
        Err(trust::Refusal::Unreadable(reason)) => {
            tracing::error!(file = %path.display(), %reason, "a protected machine configuration file cannot be read");
            Err(ConfigError::Io {
                path: path.to_path_buf(),
                source: io::Error::new(io::ErrorKind::PermissionDenied, reason),
            })
        }
    }
}

/// Reads and parses a machine file (`None` if it does not exist or is not trusted).
fn machine_layer(
    path: Option<&Path>,
    layer: Layer,
    options: &LoadOptions,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Option<Parsed>, ConfigError> {
    let Some(path) = path else { return Ok(None) };
    let Some(text) = read_machine_file(path, options, warnings)? else { return Ok(None) };
    parse_layer(&text, &path.display().to_string(), layer, warnings).map(Some)
}

/// Loads and validates the configuration from explicit sources. Machine files are verified as
/// described in [`LoadOptions::standard`].
pub fn load_from(sources: &Sources) -> Result<LoadedConfig, ConfigError> {
    load_from_with(sources, &LoadOptions::standard())
}

/// Loads and validates the configuration from explicit sources with explicit options.
pub fn load_from_with(sources: &Sources, options: &LoadOptions) -> Result<LoadedConfig, ConfigError> {
    let user_text = read_file(&sources.user)?;
    load_layers(sources, user_text, options)
}

/// Validates `user_text` as if it were the content of `sources.user`, together with the machine
/// files of `sources` (exactly what loading the written file would report). Used to check a
/// configuration before it is written, e.g. by `tesserac migrate`.
pub fn load_from_str(sources: &Sources, user_text: &str, options: &LoadOptions) -> Result<LoadedConfig, ConfigError> {
    load_layers(sources, Some(user_text.trim_start_matches('\u{feff}').to_owned()), options)
}

fn load_layers(
    sources: &Sources,
    user_text: Option<String>,
    options: &LoadOptions,
) -> Result<LoadedConfig, ConfigError> {
    let mut warnings = Vec::new();
    let defaults = machine_layer(sources.machine_defaults.as_deref(), Layer::MachineDefaults, options, &mut warnings)?;
    let user_file_exists = user_text.is_some();
    let user = user_text
        .map(|text| parse_layer(&text, &sources.user.display().to_string(), Layer::User, &mut warnings))
        .transpose()?;
    let policy = machine_layer(sources.policy.as_deref(), Layer::Policy, options, &mut warnings)?;
    let inputs = Inputs {
        defaults: defaults.as_ref(),
        user: user.as_ref(),
        ..Inputs::new(
            sources,
            user_file_exists,
            policy.as_ref().map_or(PolicyUse::None, PolicyUse::Apply),
            options.check_files,
        )
    };
    assemble(&inputs, warnings)
}

/// How the policy takes part in assembling the configuration.
#[derive(Debug, Clone, Copy)]
enum PolicyUse<'a> {
    /// There is no policy (or it was skipped because it is not protected).
    None,
    /// The policy is applied.
    Apply(&'a Parsed),
    /// The policy cannot be applied: the keys it sets keep the values below the user file and are
    /// locked; the user's values for them are left out.
    LockNamed(&'a [Vec<String>]),
    /// The policy cannot be applied and not even its keys are known: every setting is locked
    /// (the caller leaves the user file out).
    LockAll,
}

/// The layers of one attempt to assemble the configuration.
struct Inputs<'a> {
    sources: &'a Sources,
    defaults: Option<&'a Parsed>,
    user: Option<&'a Parsed>,
    user_file_exists: bool,
    policy: PolicyUse<'a>,
    /// Entries of the user file that are left out because they conflict with the machine files
    /// (only for the message of [`load_from_with_fallback`]).
    conflicts: &'a [String],
    /// See [`LoadOptions::check_files`].
    check_files: bool,
}

impl<'a> Inputs<'a> {
    const fn new(sources: &'a Sources, user_file_exists: bool, policy: PolicyUse<'a>, check_files: bool) -> Self {
        Self { sources, defaults: None, user: None, user_file_exists, policy, conflicts: &[], check_files }
    }
}

/// Values of a workspace (`[[monitors.workspaces]]`) that override a global default, by the
/// global key. While the policy locks the global key, the per-workspace values of the layers below
/// it are not used: the locked value applies to every workspace (the runtime commands that set
/// them are refused for the same reason, see [`crate::policy`]).
const WORKSPACE_OVERRIDES: &[(&str, &[&str])] = &[
    ("layout.default", &["layout", "layout_rules"]),
    ("layout.container_padding", &["container_padding"]),
    ("layout.workspace_padding", &["workspace_padding"]),
];

/// The global key that provides the workspaces of every monitor; the workspace lists of
/// `[[monitors]]` replace it per monitor.
const WORKSPACE_LIST: &str = "general.default_workspaces";

/// Whether the policy key `lock` covers `key` (the same key or a parent table of it).
fn lock_covers(lock: &str, key: &str) -> bool {
    lock == key || key.strip_prefix(lock).is_some_and(|rest| rest.starts_with('.'))
}

/// Removes the values of `[[monitors]]` in a layer below the policy that would override global
/// values the policy locks (`locks`: dotted keys, see [`WORKSPACE_OVERRIDES`] and
/// [`WORKSPACE_LIST`]), with a warning for each. Nothing is removed when the policy sets
/// `monitors` itself: then its monitors replace those of the lower layers anyway. A policy that
/// only appends to `monitors` (`appended`, its `[policy] append`) keeps the monitors of the
/// lower layers, so their values are removed as usual.
fn strip_workspace_overrides(
    table: &mut toml::Table,
    locks: &[String],
    appended: &[String],
    file: &Path,
    warnings: &mut Vec<Diagnostic>,
) {
    let locked = |key: &str| locks.iter().any(|lock| lock_covers(lock, key));
    let replaces_monitors = locks.iter().any(|lock| {
        (lock_covers("monitors", lock) || lock_covers(lock, "monitors"))
            && !appended.iter().any(|array| lock_covers(array, lock))
    });
    if replaces_monitors {
        return;
    }
    let Some(toml::Value::Array(monitors)) = table.get_mut("monitors") else { return };
    let mut note = |path: String, lock: &str| {
        warnings.push(warning(
            path,
            format!(
                "the value in {} is not used: the machine policy locks {lock}, which applies to every workspace",
                file.display()
            ),
        ));
    };
    for (mi, monitor) in monitors.iter_mut().enumerate() {
        let toml::Value::Table(monitor) = monitor else { continue };
        if locked(WORKSPACE_LIST) {
            if monitor.remove("workspaces").is_some() {
                note(format!("monitors[{mi}].workspaces"), WORKSPACE_LIST);
            }
            continue;
        }
        let Some(toml::Value::Array(workspaces)) = monitor.get_mut("workspaces") else { continue };
        for (wi, workspace) in workspaces.iter_mut().enumerate() {
            let toml::Value::Table(workspace) = workspace else { continue };
            for (lock, keys) in WORKSPACE_OVERRIDES {
                if !locked(lock) {
                    continue;
                }
                for key in *keys {
                    if workspace.remove(*key).is_some() {
                        note(format!("monitors[{mi}].workspaces[{wi}].{key}"), lock);
                    }
                }
            }
        }
    }
}

/// The keys the policy locks for the layers below it (to strip overriding workspace values):
/// what it sets, what it withholds and the arrays it appends to.
fn policy_locks(policy: &PolicyUse<'_>) -> Vec<String> {
    match policy {
        PolicyUse::None | PolicyUse::LockAll => Vec::new(),
        PolicyUse::Apply(parsed) => leaf_paths(&parsed.table)
            .iter()
            .chain(&parsed.withheld)
            .map(|p| dotted(p))
            .chain(parsed.meta.append.iter().cloned())
            .collect(),
        PolicyUse::LockNamed(named) => named.iter().map(|p| dotted(p)).collect(),
    }
}

fn assemble(inputs: &Inputs<'_>, mut load_warnings: Vec<Diagnostic>) -> Result<LoadedConfig, ConfigError> {
    let sources = inputs.sources;
    let mut merged = toml::Table::new();
    let mut files = Vec::new();
    let no_append = BTreeSet::new();
    let locks = policy_locks(&inputs.policy);
    let appended: &[String] = match &inputs.policy {
        PolicyUse::Apply(parsed) => &parsed.meta.append,
        PolicyUse::None | PolicyUse::LockAll | PolicyUse::LockNamed(_) => &[],
    };

    if let (Some(defaults), Some(path)) = (inputs.defaults, &sources.machine_defaults) {
        let mut table = defaults.table.clone();
        strip_workspace_overrides(&mut table, &locks, appended, path, &mut load_warnings);
        merge_layer(&mut merged, table, &no_append, &mut Vec::new(), &mut Merged::default());
        files.push(path.clone());
    }

    // Keys the policy sets but that cannot be applied: they keep the values below the user file.
    let not_applied: &[Vec<String>] = match inputs.policy {
        PolicyUse::LockNamed(named) => named,
        PolicyUse::Apply(policy) => &policy.withheld,
        PolicyUse::None | PolicyUse::LockAll => &[],
    };
    let mut user_table = toml::Table::new();
    if let Some(user) = inputs.user {
        user_table = user.table.clone();
        for path in not_applied {
            if remove_path(&mut user_table, path) {
                load_warnings.push(warning(
                    dotted(path),
                    format!(
                        "the value in {} is not used: the machine policy sets this key but cannot be applied",
                        sources.user.display()
                    ),
                ));
            }
        }
        strip_workspace_overrides(&mut user_table, &locks, appended, &sources.user, &mut load_warnings);
        merge_layer(&mut merged, user_table.clone(), &no_append, &mut Vec::new(), &mut Merged::default());
        files.push(sources.user.clone());
    }

    let mut locked_keys = Vec::new();
    let mut appended_keys = Vec::new();
    match inputs.policy {
        PolicyUse::None => {}
        PolicyUse::Apply(policy) => {
            let origin = sources.policy.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
            let append: BTreeSet<String> = policy.meta.append.iter().cloned().collect();
            for entry in &policy.meta.append {
                let segments: Vec<String> = entry.split('.').map(str::to_owned).collect();
                match lookup(&policy.table, &segments) {
                    Some(toml::Value::Array(_)) => {}
                    Some(_) => load_warnings.push(warning(
                        format!("{origin}: policy.append"),
                        format!("'{entry}' is not an array; it replaces the user's value"),
                    )),
                    None => load_warnings.push(warning(
                        format!("{origin}: policy.append"),
                        format!("'{entry}' is not set in the policy; the entry has no effect"),
                    )),
                }
            }
            let mut result = Merged::default();
            merge_layer(&mut merged, policy.table.clone(), &append, &mut Vec::new(), &mut result);
            for path in &result.set {
                if let Some(user_value) = lookup(&user_table, path)
                    && lookup(&policy.table, path) != Some(user_value)
                {
                    load_warnings.push(warning(
                        dotted(path),
                        format!("the value in {} is overridden by the machine policy", sources.user.display()),
                    ));
                }
            }
            locked_keys = result.set.iter().chain(&policy.withheld).map(|p| dotted(p)).collect();
            appended_keys = result.appended.iter().map(|p| dotted(p)).collect();
            files.extend(sources.policy.clone());
        }
        PolicyUse::LockNamed(named) => locked_keys = named.iter().map(|p| dotted(p)).collect(),
        PolicyUse::LockAll => locked_keys = vec![ALL_SETTINGS.to_owned()],
    }

    let config: Config = merged.try_into().map_err(|e: toml::de::Error| ConfigError::Parse {
        origin: "merged configuration".into(),
        message: e.to_string(),
    })?;
    let diagnostics = validate_with(&config, inputs.check_files);
    let (errors, mut warnings): (Vec<Diagnostic>, Vec<Diagnostic>) =
        diagnostics.into_iter().partition(|d| d.severity == Severity::Error);
    if !errors.is_empty() {
        return Err(ConfigError::Invalid(errors));
    }
    load_warnings.append(&mut warnings);
    Ok(LoadedConfig {
        config,
        path: sources.user.clone(),
        user_file_exists: inputs.user_file_exists,
        files,
        sources: sources.clone(),
        locked_keys,
        appended_keys,
        warnings: load_warnings,
    })
}

/// The state of the policy for [`load_from_with_fallback`].
enum PolicyState {
    Absent,
    Valid(Parsed),
    /// A protected policy that cannot be used; `named` are the keys it sets when at least its
    /// TOML syntax could be read.
    Unusable {
        named: Option<Vec<Vec<String>>>,
    },
}

/// The keys a policy text sets, if its TOML syntax can be read.
fn keys_named_by(text: &str) -> Option<Vec<Vec<String>>> {
    let mut table = toml::from_str::<toml::Table>(text).ok()?;
    table.remove("policy");
    canonicalize_hotkeys(&mut table);
    Some(leaf_paths(&table))
}

/// The keys of a diagnostic path (`hotkeys.bindings."alt+r"`, `monitors[0].workspaces[1].layout`),
/// without the array indices.
fn diagnostic_keys(path: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = path.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '.' | '[' if !quoted => {
                if !current.is_empty() {
                    keys.push(std::mem::take(&mut current));
                }
                if c == '[' {
                    chars.by_ref().find(|c| *c == ']');
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        keys.push(current);
    }
    keys
}

/// The entries of `table` (a user file) that a validation error at `path` points at: a binding
/// mode as a whole (its keys belong together), otherwise the values at, above or below the path.
fn entries_at(table: &toml::Table, path: &str) -> Vec<Vec<String>> {
    let keys = diagnostic_keys(path);
    if let [hotkeys, modes, name, ..] = keys.as_slice()
        && hotkeys == "hotkeys"
        && modes == "modes"
    {
        let mode = vec![hotkeys.clone(), modes.clone(), name.clone()];
        if lookup(table, &mode).is_some() {
            return vec![mode];
        }
    }
    leaf_paths(table).into_iter().filter(|leaf| leaf.starts_with(&keys) || keys.starts_with(leaf)).collect()
}

/// At most this many rounds of removing conflicting entries (each round removes what the errors
/// of the previous one point at).
const MAX_CONFLICT_ROUNDS: usize = 8;

/// The user file without the entries that conflict with the machine files, for a user file that
/// is valid on its own (with `defaults`) but not together with the policy, e.g. a mode entered
/// with a key combination the policy binds. Leaves out what the validation errors point at, and
/// if that is not enough one section (`[hotkeys]`, `[bar]`, ...) of the user file. Returns the
/// reduced file, the dotted keys left out and a warning for each; `None` if the conflict cannot
/// be isolated this way.
fn without_conflicts(
    base: &Inputs<'_>,
    user: &Parsed,
    defaults: Option<&Parsed>,
) -> Option<(Parsed, Vec<String>, Vec<Diagnostic>)> {
    let attempt = |user: &Parsed, policy: PolicyUse<'_>| {
        assemble(
            &Inputs {
                defaults,
                user: Some(user),
                ..Inputs::new(base.sources, base.user_file_exists, policy, base.check_files)
            },
            Vec::new(),
        )
    };
    // Only a conflict is resolved here; a user file that is invalid on its own is left out.
    attempt(user, PolicyUse::None).ok()?;
    let file = base.sources.user.display().to_string();
    let mut reduced = user.clone();
    let mut removed = Vec::new();
    let mut notes = Vec::new();
    for _ in 0..MAX_CONFLICT_ROUNDS {
        let errors = match attempt(&reduced, base.policy) {
            Ok(_) => return Some((reduced, removed, notes)),
            Err(ConfigError::Invalid(errors)) => errors,
            Err(_) => break,
        };
        let mut progress = false;
        for error in &errors {
            for entry in entries_at(&reduced.table, &error.path) {
                if remove_path(&mut reduced.table, &entry) {
                    progress = true;
                    notes.push(warning(
                        dotted(&entry),
                        format!(
                            "the value in {file} is not used: it conflicts with the machine configuration ({}: {})",
                            error.path, error.message
                        ),
                    ));
                    removed.push(dotted(&entry));
                }
            }
        }
        if !progress {
            break;
        }
    }
    // Coarser: leave out one section of the user file.
    let sections: Vec<String> = reduced.table.keys().cloned().collect();
    for section in sections {
        let mut candidate = reduced.clone();
        candidate.table.remove(&section);
        if attempt(&candidate, base.policy).is_ok() {
            notes.push(warning(
                section.clone(),
                format!("the section in {file} is not used: it conflicts with the machine configuration"),
            ));
            removed.push(section);
            return Some((candidate, removed, notes));
        }
    }
    None
}

/// Loads the configuration like [`load_from_with`], but never fails. Returns the configuration
/// to run with and, if not everything could be applied, a message that describes the problem
/// and what was left out (to be shown to the user).
///
/// The fallback is chosen so that the machine policy stays enforceable (**fail closed**):
///
/// * machine defaults that cannot be read or parsed are left out;
/// * a user file that cannot be read, parsed or validated is left out (the machine files still
///   apply);
/// * a user file that is valid on its own but conflicts with the machine files (e.g. a mode
///   entered with a key combination the policy binds) applies without the conflicting entries;
/// * a protected policy that cannot be applied — unreadable (also when users may not read it),
///   too large, not UTF-8, invalid TOML, invalid values, or an invalid result — is not applied,
///   but the keys it sets are locked to the values below the user file (machine or built-in
///   defaults) and the user file cannot set them. When not even its TOML syntax can be read,
///   **every** setting is locked ([`crate::policy::ALL_SETTINGS`]) and the user file is left out.
///
/// Keys a machine file sets that this version does not know are only warnings (see
/// [`LoadedConfig::warnings`]), so a policy written for a newer version still applies.
#[must_use]
pub fn load_from_with_fallback(sources: &Sources, options: &LoadOptions) -> (LoadedConfig, Option<String>) {
    let strict_error = match load_from_with(sources, options) {
        Ok(loaded) => return (loaded, None),
        Err(e) => e,
    };
    let mut warnings = Vec::new();
    let defaults = machine_layer(sources.machine_defaults.as_deref(), Layer::MachineDefaults, options, &mut warnings);
    let defaults_failed = defaults.is_err();
    let defaults = defaults.ok().flatten();
    let user_text = read_file(&sources.user).ok().flatten();
    let user_file_exists = user_text.is_some() || sources.user.exists();
    let user = user_text
        .and_then(|text| parse_layer(&text, &sources.user.display().to_string(), Layer::User, &mut Vec::new()).ok());
    let policy = match sources.policy.as_deref() {
        None => PolicyState::Absent,
        Some(path) => match read_machine_file(path, options, &mut warnings) {
            Ok(None) => PolicyState::Absent,
            Ok(Some(text)) => match parse_layer(&text, &path.display().to_string(), Layer::Policy, &mut warnings) {
                Ok(parsed) => PolicyState::Valid(parsed),
                Err(_) => PolicyState::Unusable { named: keys_named_by(&text) },
            },
            Err(_) => PolicyState::Unusable { named: None },
        },
    };
    let valid_named: Vec<Vec<String>> = match &policy {
        PolicyState::Valid(parsed) => leaf_paths(&parsed.table).into_iter().chain(parsed.withheld.clone()).collect(),
        _ => Vec::new(),
    };
    // Candidates in order of preference: apply the policy rather than keep the user file, keep
    // the user file (as a whole, then without what conflicts) rather than the machine defaults.
    let modes: Vec<PolicyUse<'_>> = match &policy {
        PolicyState::Absent => vec![PolicyUse::None],
        PolicyState::Valid(parsed) => vec![PolicyUse::Apply(parsed), PolicyUse::LockNamed(&valid_named)],
        PolicyState::Unusable { named: Some(named) } => vec![PolicyUse::LockNamed(named)],
        PolicyState::Unusable { named: None } => vec![PolicyUse::LockAll],
    };
    let defaults_choices: Vec<Option<&Parsed>> =
        if defaults.is_some() { vec![defaults.as_ref(), None] } else { vec![None] };
    let finish = |inputs: &Inputs<'_>, loaded: LoadedConfig| {
        let defaults_left_out = defaults_failed || (defaults.is_some() && inputs.defaults.is_none());
        let message = fallback_message(&strict_error, sources, inputs, defaults_left_out);
        (loaded, Some(message))
    };
    for mode in modes {
        let base = Inputs::new(sources, user_file_exists, mode, options.check_files);
        // The user file is left out when every setting is locked.
        if let (Some(user), false) = (&user, matches!(mode, PolicyUse::LockAll)) {
            for &chosen_defaults in &defaults_choices {
                let inputs = Inputs { defaults: chosen_defaults, user: Some(user), ..base };
                if let Ok(loaded) = assemble(&inputs, warnings.clone()) {
                    return finish(&inputs, loaded);
                }
            }
            for &chosen_defaults in &defaults_choices {
                let Some((reduced, removed, notes)) = without_conflicts(&base, user, chosen_defaults) else { continue };
                let inputs = Inputs { defaults: chosen_defaults, user: Some(&reduced), conflicts: &removed, ..base };
                let mut with_notes = warnings.clone();
                with_notes.extend(notes);
                if let Ok(loaded) = assemble(&inputs, with_notes) {
                    return finish(&inputs, loaded);
                }
            }
        }
        for &chosen_defaults in &defaults_choices {
            let inputs = Inputs { defaults: chosen_defaults, ..base };
            if let Ok(loaded) = assemble(&inputs, warnings.clone()) {
                return finish(&inputs, loaded);
            }
        }
    }
    // Unreachable in practice (the built-in defaults are valid): run with them, everything locked
    // if there is a policy.
    let locked_keys = if matches!(policy, PolicyState::Absent) { Vec::new() } else { vec![ALL_SETTINGS.to_owned()] };
    let loaded = LoadedConfig {
        config: Config::default(),
        path: sources.user.clone(),
        user_file_exists,
        files: Vec::new(),
        sources: sources.clone(),
        locked_keys,
        appended_keys: Vec::new(),
        warnings,
    };
    (loaded, Some(format!("{strict_error}\nTessera uses its built-in defaults until this is fixed.")))
}

/// Describes what [`load_from_with_fallback`] left out.
fn fallback_message(error: &ConfigError, sources: &Sources, chosen: &Inputs<'_>, defaults_left_out: bool) -> String {
    let mut consequences = Vec::new();
    if let Some(path) = &sources.machine_defaults
        && defaults_left_out
    {
        consequences.push(format!("the machine defaults ({}) are not applied", path.display()));
    }
    if chosen.user.is_none() && chosen.user_file_exists {
        consequences.push(format!("your configuration ({}) is not applied", sources.user.display()));
    }
    if !chosen.conflicts.is_empty() {
        consequences.push(format!(
            "these parts of your configuration ({}) conflict with the machine configuration and are not applied: {}",
            sources.user.display(),
            chosen.conflicts.join(", ")
        ));
    }
    let policy = sources.policy.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    match chosen.policy {
        PolicyUse::None | PolicyUse::Apply(_) => {}
        PolicyUse::LockNamed(_) => consequences.push(format!(
            "the machine policy ({policy}) cannot be applied: the settings it sets keep their defaults and are locked"
        )),
        PolicyUse::LockAll => consequences
            .push(format!("the machine policy ({policy}) cannot be read: all settings are locked to their defaults")),
    }
    if consequences.is_empty() {
        return error.to_string();
    }
    format!("{error}\nUntil this is fixed, {}.", consequences.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty directory for the test `name`. Windows reuses process ids, so a directory a
    /// crashed or older run left behind under the same id is cleared first.
    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tessera-config-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn unverified(sources: &Sources) -> Result<LoadedConfig, ConfigError> {
        load_from_with(sources, &LoadOptions::unverified())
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
        let loaded = unverified(&Sources { machine_defaults: Some(defaults), user, policy: Some(policy) }).unwrap();
        assert_eq!(loaded.config.general.resize_delta, 20, "user beats machine defaults");
        assert!(!loaded.config.general.mouse_follows_focus, "machine defaults beat built-in defaults");
        assert_eq!(loaded.config.layout.container_padding, 0, "policy beats user");
        assert_eq!(loaded.locked_keys, vec!["layout.container_padding".to_owned()]);
        assert_eq!(loaded.files.len(), 3);
        assert!(
            loaded.warnings.iter().any(|w| w.path == "layout.container_padding" && w.message.contains("policy")),
            "{:?}",
            loaded.warnings
        );
    }

    #[test]
    fn locked_keys_are_leaves_even_without_a_user_file() {
        let dir = tmp("leaves");
        let policy = dir.join("policy.toml");
        fs::write(&policy, "[general]\nfocus_follows_mouse = true\nresize_delta = 30\n").unwrap();
        let loaded =
            unverified(&Sources { machine_defaults: None, user: dir.join("none.toml"), policy: Some(policy) }).unwrap();
        assert_eq!(loaded.locked_keys, vec!["general.focus_follows_mouse", "general.resize_delta"]);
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
        let err = load_from(&Sources { machine_defaults: None, user: user.clone(), policy: None }).unwrap_err();
        assert!(matches!(err, ConfigError::Invalid(_)), "{err}");
        // A [policy] section is only allowed in policy.toml.
        fs::write(&user, "[policy]\nappend = [\"rules\"]\n").unwrap();
        let text = load_from(&Sources { machine_defaults: None, user, policy: None }).unwrap_err().to_string();
        assert!(text.contains("unknown field `policy`"), "{text}");
    }

    #[test]
    fn merge_replaces_arrays_and_merges_tables() {
        let mut base: toml::Table = toml::from_str("a = [1, 2]\n[t]\nx = 1\ny = 2\n").unwrap();
        let overlay: toml::Table = toml::from_str("a = [3]\n[t]\ny = 5\n[n]\nz = 1\n").unwrap();
        let keys = merge_tables(&mut base, overlay);
        assert_eq!(base["a"].as_array().unwrap().len(), 1);
        assert_eq!(base["t"]["x"].as_integer(), Some(1));
        assert_eq!(base["t"]["y"].as_integer(), Some(5));
        assert_eq!(base["n"]["z"].as_integer(), Some(1));
        assert_eq!(keys, vec!["a".to_owned(), "t.y".to_owned(), "n.z".to_owned()]);
    }

    #[test]
    fn hotkey_bindings_are_merged_as_a_whole() {
        let mut base: toml::Table =
            toml::from_str("[hotkeys.bindings.\"alt+q\"]\ndefault = \"close\"\napps = { \"a.exe\" = \"pass\" }\n")
                .unwrap();
        let overlay: toml::Table =
            toml::from_str("[hotkeys.modes.m.bindings.h]\napps = { x = \"pass\" }\n[hotkeys.bindings.\"alt+q\"]\napps = { \"b.exe\" = \"pass\" }\n")
                .unwrap();
        let keys = merge_tables(&mut base, overlay);
        assert_eq!(keys, vec!["hotkeys.modes.m.bindings.h", "hotkeys.bindings.alt+q"]);
        let binding = base["hotkeys"]["bindings"]["alt+q"].as_table().unwrap();
        assert!(binding.get("default").is_none(), "the lower layer's default is not kept: {binding:?}");
        assert_eq!(binding["apps"].as_table().unwrap().keys().collect::<Vec<_>>(), vec!["b.exe"]);
    }

    #[test]
    fn policy_arrays_can_be_appended() {
        let dir = tmp("append");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        fs::write(&user, "[[rules]]\nexe = \"user.exe\"\naction = \"float\"\n").unwrap();
        fs::write(
            &policy,
            "[policy]\nappend = [\"rules\", \"general.default_workspaces\"]\n\n[[rules]]\nexe = \"kiosk.exe\"\naction = \"ignore\"\n",
        )
        .unwrap();
        let loaded =
            unverified(&Sources { machine_defaults: None, user: user.clone(), policy: Some(policy.clone()) }).unwrap();
        let exes: Vec<String> = loaded.config.rules.iter().map(|r| format!("{:?}", r.exe.as_ref().unwrap())).collect();
        assert_eq!(loaded.config.rules.len(), 2, "{exes:?}");
        assert!(exes[0].contains("user.exe") && exes[1].contains("kiosk.exe"), "policy rules come last: {exes:?}");
        assert!(loaded.locked_keys.is_empty(), "appended arrays are not locked: {:?}", loaded.locked_keys);
        assert_eq!(loaded.appended_keys, vec!["rules"]);
        assert_eq!(loaded.runtime_locked_keys(), vec!["rules"], "but runtime changes are refused");
        assert!(
            loaded.warnings.iter().any(|w| w.message.contains("general.default_workspaces")),
            "an append entry that the policy does not set is reported: {:?}",
            loaded.warnings
        );
        // Without `append` the policy replaces the array.
        fs::write(&policy, "[[rules]]\nexe = \"kiosk.exe\"\naction = \"ignore\"\n").unwrap();
        let loaded = unverified(&Sources { machine_defaults: None, user, policy: Some(policy) }).unwrap();
        assert_eq!(loaded.config.rules.len(), 1);
        assert_eq!(loaded.locked_keys, vec!["rules"]);
        assert!(loaded.appended_keys.is_empty());
    }

    #[test]
    fn policy_can_disable_the_community_rules() {
        let dir = tmp("community");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        let defaults = dir.join("defaults.toml");
        fs::write(&user, "[community_rules]\nenabled = true\nexclude = [\"Steam\"]\n").unwrap();
        fs::write(&policy, "[community_rules]\nenabled = false\n").unwrap();
        let loaded =
            unverified(&Sources { machine_defaults: None, user: user.clone(), policy: Some(policy.clone()) }).unwrap();
        assert!(!loaded.config.community_rules.enabled, "the policy wins");
        assert_eq!(loaded.config.community_rules.exclude, vec!["Steam"], "other keys stay the user's");
        assert_eq!(loaded.locked_keys, vec!["community_rules.enabled"]);
        // Machine defaults can switch them off as a default the user may change.
        fs::write(&defaults, "[community_rules]\nenabled = false\n").unwrap();
        let loaded = unverified(&Sources { machine_defaults: Some(defaults), user, policy: None }).unwrap();
        assert!(loaded.config.community_rules.enabled);
        assert!(loaded.locked_keys.is_empty());
    }

    #[test]
    fn invalid_policy_meta_is_an_error() {
        let dir = tmp("meta");
        let policy = dir.join("policy.toml");
        fs::write(&policy, "[policy]\nappend = \"rules\"\n").unwrap();
        let err = unverified(&Sources { machine_defaults: None, user: dir.join("u.toml"), policy: Some(policy) })
            .unwrap_err()
            .to_string();
        assert!(err.contains("[policy]"), "{err}");
    }

    #[test]
    fn policy_and_user_hotkey_spelling() {
        // N11: the same key combination written differently by user and policy.
        let dir = tmp("hotkeys");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        fs::write(&user, "[hotkeys.bindings]\n\"Alt + H\" = \"focus right\"\n\"alt+j\" = \"focus down\"\n").unwrap();
        fs::write(&policy, "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n").unwrap();
        let loaded = unverified(&Sources { machine_defaults: None, user, policy: Some(policy) }).unwrap();
        let bindings = &loaded.config.hotkeys.bindings;
        assert_eq!(bindings.len(), 2, "{bindings:?}");
        assert_eq!(bindings["alt+h"].commands()[0].to_string(), "focus left", "the policy wins");
        assert_eq!(bindings["alt+j"].commands()[0].to_string(), "focus down");
        assert!(
            loaded.warnings.iter().any(|w| w.path == "hotkeys.bindings.alt+h" && w.message.contains("policy")),
            "{:?}",
            loaded.warnings
        );
    }

    #[test]
    fn duplicate_spellings_in_one_file_are_still_errors() {
        let dir = tmp("dup-hotkeys");
        let user = dir.join("user.toml");
        fs::write(&user, "[hotkeys.bindings]\n\"Alt + H\" = \"focus right\"\n\"alt+h\" = \"focus left\"\n").unwrap();
        let err = unverified(&Sources { machine_defaults: None, user, policy: None }).unwrap_err().to_string();
        assert!(err.contains("same key combination"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn unprotected_machine_files_are_ignored() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp("unprotected");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let policy = dir.join("policy.toml");
        let defaults = dir.join("defaults.toml");
        fs::write(&policy, "[general]\nresize_delta = 99\n").unwrap();
        fs::write(&defaults, "[general]\nmouse_follows_focus = false\n").unwrap();
        for f in [&policy, &defaults] {
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o666)).unwrap();
        }
        let sources =
            Sources { machine_defaults: Some(defaults), user: dir.join("user.toml"), policy: Some(policy.clone()) };
        let loaded = load_from_with(&sources, &LoadOptions::default()).unwrap();
        assert_eq!(loaded.config, Config::default(), "writable machine files are not applied");
        assert!(loaded.locked_keys.is_empty());
        assert_eq!(loaded.warnings.iter().filter(|w| w.message.contains("ignored because")).count(), 2);
        // The same files are applied when verification is disabled.
        assert_eq!(unverified(&sources).unwrap().config.general.resize_delta, 99);
    }

    #[cfg(unix)]
    #[test]
    fn untrusted_machine_paths_are_checked_before_they_are_read() {
        // M1 (phase 2, attempt 2): whatever an untrusted path is, it is skipped with a warning.
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp("check-first");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        let user = dir.join("user.toml");
        fs::write(&user, "[general]\nresize_delta = 42\n").unwrap();
        let policy = dir.join("policy.toml");
        let defaults = dir.join("defaults.toml");
        let create = |name: &str, path: &Path| match name {
            "invalid UTF-8" => fs::write(path, b"[general]\nresize_delta = \xff\xfe\n"),
            "larger than 4 MiB" => fs::write(path, vec![b'#'; 5 * 1024 * 1024]),
            "a directory" => fs::create_dir(path),
            _ => fs::write(path, "[general\n"),
        };
        for name in ["invalid UTF-8", "larger than 4 MiB", "a directory", "invalid TOML"] {
            for path in [&policy, &defaults] {
                let _ = fs::remove_file(path);
                let _ = fs::remove_dir(path);
                create(name, path).unwrap();
            }
            let sources =
                Sources { machine_defaults: Some(defaults.clone()), user: user.clone(), policy: Some(policy.clone()) };
            let loaded = load_from_with(&sources, &LoadOptions::default())
                .unwrap_or_else(|e| panic!("{name}: an untrusted machine file must be ignored, but: {e}"));
            assert_eq!(loaded.config.general.resize_delta, 42, "{name}");
            assert_eq!(loaded.warnings.iter().filter(|w| w.message.contains("ignored because")).count(), 2, "{name}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trusted_but_broken_machine_files_are_errors() {
        let dir = tmp("trusted-broken");
        let policy = dir.join("policy.toml");
        fs::create_dir_all(&policy).unwrap();
        let sources = Sources { machine_defaults: None, user: dir.join("u.toml"), policy: Some(policy.clone()) };
        let err = unverified(&sources).unwrap_err();
        assert!(matches!(err, ConfigError::Io { .. }), "{err}");
        fs::remove_dir(&policy).unwrap();
        fs::write(&policy, vec![b'#'; 5 * 1024 * 1024]).unwrap();
        assert!(matches!(unverified(&sources).unwrap_err(), ConfigError::TooLarge { .. }));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_keys_in_machine_files_are_warnings() {
        let dir = tmp("forward");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        let defaults = dir.join("defaults.toml");
        fs::write(&user, "[general]\nresize_delta = 42\n").unwrap();
        fs::write(
            &policy,
            "[policy]\nappend = []\nfuture = 1\n\n[general]\nfocus_follows_mouse = false\nsetting_of_a_newer_version = true\n\
             [future_section]\nx = 1\n[[rules]]\nexe = \"a.exe\"\naction = \"float\"\nnew_rule_key = 2\n\
             [hotkeys.bindings.\"alt+q\"]\ndefault = \"close\"\nnew_binding_key = 3\n",
        )
        .unwrap();
        fs::write(&defaults, "[layout]\nnew_layout_option = \"x\"\ncontainer_padding = 7\n").unwrap();
        let sources = Sources { machine_defaults: Some(defaults), user: user.clone(), policy: Some(policy) };
        let loaded = unverified(&sources).unwrap();
        assert_eq!(loaded.config.general.resize_delta, 42, "the user file still applies");
        assert!(!loaded.config.general.focus_follows_mouse);
        assert_eq!(loaded.config.layout.container_padding, 7);
        // N4 (phase 2, attempt 3): an unknown key inside a rule or a binding is not simply dropped
        // (that could widen the rule): the rule is left out, the binding is locked without a value.
        assert!(loaded.config.rules.is_empty(), "{:?}", loaded.config.rules);
        assert!(!loaded.config.hotkeys.bindings.contains_key("alt+q"));
        assert!(loaded.locked_keys.contains(&"general.focus_follows_mouse".to_owned()), "{:?}", loaded.locked_keys);
        assert!(loaded.locked_keys.contains(&"hotkeys.bindings.alt+q".to_owned()), "{:?}", loaded.locked_keys);
        let unknown: Vec<String> = loaded
            .warnings
            .iter()
            .filter(|w| w.message.contains("not supported by this version"))
            .map(|w| format!("{} {}", w.path, w.message))
            .collect();
        for key in [
            "policy.future",
            "general.setting_of_a_newer_version",
            "future_section",
            "rules[0].new_rule_key",
            "hotkeys.bindings.alt+q.new_binding_key",
            "layout.new_layout_option",
        ] {
            assert!(unknown.iter().any(|p| p.contains(key)), "{key} is reported: {unknown:?}");
        }
        // The user file stays strict.
        fs::write(&user, "[general]\nsetting_of_a_newer_version = true\n").unwrap();
        assert!(unverified(&Sources { machine_defaults: None, user, policy: None }).is_err());
    }

    fn fallback(sources: &Sources) -> (LoadedConfig, Option<String>) {
        load_from_with_fallback(sources, &LoadOptions::unverified())
    }

    #[test]
    fn fallback_leaves_out_a_broken_user_file() {
        let dir = tmp("fallback-user");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        fs::write(&user, "this is not toml").unwrap();
        fs::write(&policy, "[general]\nfocus_follows_mouse = true\n").unwrap();
        let (loaded, error) =
            fallback(&Sources { machine_defaults: None, user: user.clone(), policy: Some(policy.clone()) });
        let error = error.unwrap();
        assert!(error.contains("user.toml") && error.contains("your configuration"), "{error}");
        assert!(loaded.config.general.focus_follows_mouse, "the policy still applies");
        assert_eq!(loaded.locked_keys, vec!["general.focus_follows_mouse"]);
        assert!(loaded.user_file_exists);
        assert_eq!(loaded.watch_paths(), vec![user, policy]);
    }

    #[test]
    fn a_policy_with_invalid_values_locks_its_keys() {
        // M4: the policy fails closed, the user file keeps applying for everything else.
        let dir = tmp("fallback-values");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        let defaults = dir.join("defaults.toml");
        fs::write(&user, "[general]\nresize_delta = 42\nfocus_follows_mouse = true\n").unwrap();
        fs::write(&defaults, "[general]\nfocus_follows_mouse = false\n").unwrap();
        fs::write(&policy, "[general]\nfocus_follows_mouse = \"no\"\n[layout]\ncontainer_padding = 5\n").unwrap();
        let sources = Sources { machine_defaults: Some(defaults), user, policy: Some(policy) };
        assert!(unverified(&sources).is_err(), "strict loading fails");
        let (loaded, error) = fallback(&sources);
        let error = error.unwrap();
        assert!(error.contains("policy") && error.contains("locked"), "{error}");
        assert_eq!(loaded.config.general.resize_delta, 42, "the user file still applies");
        assert!(!loaded.config.general.focus_follows_mouse, "the machine default, not the user's value");
        assert_eq!(loaded.config.layout.container_padding, Config::default().layout.container_padding);
        assert_eq!(loaded.locked_keys, vec!["general.focus_follows_mouse", "layout.container_padding"]);
        assert!(loaded.warnings.iter().any(|w| w.path == "general.focus_follows_mouse"), "{:?}", loaded.warnings);
    }

    #[test]
    fn a_policy_that_makes_the_configuration_invalid_locks_its_keys() {
        let dir = tmp("fallback-semantic");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        fs::write(&user, "[general]\nresize_delta = 42\n[layout]\ndefault = \"rows\"\n").unwrap();
        fs::write(&policy, "[layout]\ndefault = \"custom:missing\"\n").unwrap();
        let (loaded, error) = fallback(&Sources { machine_defaults: None, user, policy: Some(policy) });
        assert!(error.unwrap().contains("custom layout 'missing'"));
        assert_eq!(loaded.config.general.resize_delta, 42);
        assert_eq!(loaded.config.layout.default, Config::default().layout.default);
        assert_eq!(loaded.locked_keys, vec!["layout.default"]);
    }

    #[test]
    fn an_unreadable_policy_locks_everything() {
        let dir = tmp("fallback-syntax");
        let user = dir.join("user.toml");
        let policy = dir.join("policy.toml");
        let defaults = dir.join("defaults.toml");
        fs::write(&user, "[general]\nresize_delta = 42\n").unwrap();
        fs::write(&defaults, "[general]\nresize_delta = 33\n").unwrap();
        for broken in [&b"[general\nfocus_follows_mouse = false\n"[..], b"\xff\xfe\xfd not text"] {
            fs::write(&policy, broken).unwrap();
            let sources =
                Sources { machine_defaults: Some(defaults.clone()), user: user.clone(), policy: Some(policy.clone()) };
            let (loaded, error) = fallback(&sources);
            assert!(error.unwrap().contains("all settings are locked"));
            assert_eq!(loaded.config.general.resize_delta, 33, "machine defaults, the user file is left out");
            assert!(loaded.all_settings_locked());
            assert!(crate::locked_setting_for(&tessera_core::Command::ResizeDelta(5), &loaded.locked_keys).is_some());
        }
    }

    #[test]
    fn broken_machine_defaults_are_left_out() {
        let dir = tmp("fallback-defaults");
        let user = dir.join("user.toml");
        let defaults = dir.join("defaults.toml");
        fs::write(&user, "[general]\nresize_delta = 42\n").unwrap();
        fs::write(&defaults, "[general]\nresize_delta = \"x\"\n").unwrap();
        let (loaded, error) = fallback(&Sources { machine_defaults: Some(defaults), user, policy: None });
        assert!(error.unwrap().contains("machine defaults"));
        assert_eq!(loaded.config.general.resize_delta, 42);
        assert!(loaded.locked_keys.is_empty());
    }

    #[test]
    fn utf16_files_are_decoded() {
        let text = "[general]\nresize_delta = 42\n";
        let mut le = vec![0xFF, 0xFE];
        le.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode_text(&le).unwrap(), text);
        let mut be = vec![0xFE, 0xFF];
        be.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(decode_text(&be).unwrap(), text);
        let bomless: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode_text(&bomless).unwrap(), text);
        let mut bom8 = vec![0xEF, 0xBB, 0xBF];
        bom8.extend(text.as_bytes());
        assert_eq!(decode_text(&bom8).unwrap(), text);
        let err = decode_text(b"[general]\n\xff\xfe\xfd = 1").unwrap_err();
        assert!(err.contains("not valid UTF-8") && err.contains("save it as UTF-8"), "{err}");

        let dir = tmp("utf16");
        let user = dir.join("user.toml");
        fs::write(&user, &le).unwrap();
        let loaded = load_from(&Sources { machine_defaults: None, user, policy: None }).unwrap();
        assert_eq!(loaded.config.general.resize_delta, 42);
    }
}
