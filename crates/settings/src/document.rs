//! The document model: the user's `tessera.toml` as loaded, the edits made in the editor, the
//! layers below and above it (built-in defaults, machine defaults, policy) and the resulting
//! effective configuration with its validation findings.
//!
//! Values are kept as TOML value trees. The *user layer* ([`Document::user`]) contains exactly
//! the keys written in the file; editing a value writes only that key, resetting removes it.
//! Arrays replace the array of lower layers as a whole (like the loader), so editing an element
//! of an array that the user file does not contain first copies the effective array into the
//! user layer.
//!
//! The effective configuration is built with the loader's rules: every layer's hotkeys are
//! compared by key combination (`"Alt + H"` in the file is the binding `alt+h` of the machine
//! defaults or the policy), and the values the policy sets replace the merged values exactly
//! like the loader merges the policy file. Paths given to the methods may use either spelling
//! of a key combination: values are read from and written to the key as the user file spells it
//! ([`Document::user_path`]), locks and findings use the spelling of the effective
//! configuration ([`Document::effective_path`]).
//!
//! Undo and redo restore the complete state of the edits: the edited values *and* the text they
//! are applied to when saving (the *working text*). Replacing the text (text editor, import) and
//! merging are undo steps like changing a value, so undoing them brings back the previous text
//! with its comments. Reloading the file is an undo step as well when it changes the state, also
//! when another program wrote the file: every state remembers the version of the file it was
//! edited against ([`Document::edited_against`]), and saving a state from before such a reload
//! is a conflict like any other change of the file by another program. A merge of such a state
//! compares it with that version too, so it keeps the other program's changes.

use std::sync::Arc;

use toml::{Table, Value};

use crate::backend::config::{self as adapter, Layers};
use crate::keypath::{KeyPath, Seg};
use crate::patch::{self, PatchError, Style};
use crate::schema::{Kind, Schema};
use crate::storage::{DiskState, Fingerprint};
use crate::validation::{Problem, Problems, Severity};
use crate::value::{self, SetError};

/// Where the text the editor is based on came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The file on disk.
    Disk,
    /// The file does not exist; the default template (not yet written).
    Template,
    /// Text entered in the raw editor or produced by the komorebi import (not yet written).
    Replaced,
}

/// Where the effective value of a key comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The user file sets it.
    User,
    /// The administrator policy sets it (read-only).
    Policy,
    /// The machine defaults set it.
    Machine,
    /// Tessera's built-in default.
    Builtin,
    /// Nobody sets it (an optional value).
    Unset,
}

/// Why an edit was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The value is locked by the administrator policy.
    #[error("'{0}' is locked by the administrator policy")]
    Locked(KeyPath),
    /// The path does not fit the current values.
    #[error(transparent)]
    Path(#[from] SetError),
    /// The value does not exist.
    #[error("'{0}' does not exist")]
    Missing(KeyPath),
    /// A key with this name already exists.
    #[error("'{0}' already exists")]
    Exists(String),
    /// The file cannot be edited structurally (it has a syntax error).
    #[error("the file has a syntax error; fix it in the text editor first")]
    SyntaxError,
}

const HISTORY_LIMIT: usize = 200;

/// The text the edits are applied to when saving: the file as it was loaded or saved, the
/// template, or text that replaced it (text editor, import, merge). It never changes; a new
/// text is a new `Working`, shared by the undo steps that use it.
#[derive(Debug)]
struct Working {
    text: String,
    /// The values of `text` (empty if it cannot be parsed).
    values: Table,
    origin: Origin,
    /// Why `text` cannot be parsed (structured editing is then disabled).
    syntax_error: Option<String>,
}

impl Working {
    fn new(text: String, origin: Origin) -> Arc<Self> {
        let (values, syntax_error) = match parse(&text) {
            Ok(t) => (t, None),
            Err(e) => (Table::new(), Some(e)),
        };
        Arc::new(Self { text, values, origin, syntax_error })
    }
}

/// The version of the file a state of the edits was edited against. It belongs to the state
/// (also in the undo history), so that saving and merging a state from before a reload compare
/// it with the version it was really edited against.
#[derive(Debug)]
struct Base {
    /// Saving expects to find this version on disk ([`Document::edited_against`]).
    fingerprint: Fingerprint,
    /// The values the edits started from: that version of the file, or the template if there
    /// was no file. A merge applies the difference between these and the edited values.
    loaded: Table,
    /// The values of that version of the file (empty if it was missing). A merge takes the
    /// difference between these and the new version as the changes of the other program.
    disk: Table,
}

impl Base {
    fn new(fingerprint: Fingerprint, loaded: Table, disk: Table) -> Arc<Self> {
        Arc::new(Self { fingerprint, loaded, disk })
    }
}

/// One state of the edits for undo and redo: the edited values, the text they apply to and the
/// version of the file they were edited against.
#[derive(Debug, Clone)]
struct Step {
    edited: Table,
    working: Arc<Working>,
    base: Arc<Base>,
}

/// The edited configuration file.
#[derive(Debug, Clone)]
pub struct Document {
    schema: Arc<Schema>,
    layers: Arc<Layers>,
    disk: DiskState,
    /// The values of the file on disk when it was last read or written (empty if it is missing).
    disk_values: Table,
    working: Arc<Working>,
    edited: Table,
    effective: Table,
    /// Binding keys of the user file that the loader merges under another spelling:
    /// (binding table, key as written, key as merged).
    respelled: Vec<(KeyPath, String, String)>,
    generation: u64,
    problems: Problems,
    problems_generation: u64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    last_edit: Option<KeyPath>,
    /// How many undo steps were recorded so far ([`Document::undo_mark`]).
    recorded: u64,
    /// The version of the file the current state was edited against ([`Document::edited_against`]).
    base: Arc<Base>,
    /// The working text of the save in flight and the version of the file it was edited against
    /// ([`Document::begin_save`]).
    saving_from: Option<(Arc<Working>, Fingerprint)>,
}

/// The text of a configuration file that does not exist yet.
#[must_use]
pub fn new_file_text(layers: &Layers) -> String {
    let template = adapter::default_template();
    if layers.defaults_file.is_none() {
        return template.to_owned();
    }
    // With machine defaults the full template would override them all; start minimal instead.
    let schema_line = template.lines().next().filter(|l| l.starts_with("#:schema")).unwrap_or("");
    format!(
        "{schema_line}\n#\n# Tessera configuration. Settings that are not listed here use the machine defaults\n# \
         ({}) or Tessera's built-in defaults.\n",
        layers.defaults_file.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
    )
}

fn parse(text: &str) -> Result<Table, String> {
    text.parse::<toml_edit::DocumentMut>().map_err(|e| e.to_string().trim().to_owned())?;
    toml::from_str::<Table>(text).map_err(|e| e.to_string().trim().to_owned())
}

impl Document {
    /// Opens the document for a file state read from disk.
    #[must_use]
    pub fn open(disk: DiskState, schema: Arc<Schema>, layers: Arc<Layers>) -> Self {
        let working = Self::working_for(&disk, &layers);
        let disk_values = if disk.exists() { working.values.clone() } else { Table::new() };
        let base = Base::new(disk.fingerprint, working.values.clone(), disk_values.clone());
        let mut doc = Self {
            schema,
            layers,
            disk,
            disk_values,
            edited: working.values.clone(),
            working,
            effective: Table::new(),
            respelled: Vec::new(),
            generation: 1,
            problems: Problems::default(),
            problems_generation: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            recorded: 0,
            base,
            saving_from: None,
        };
        doc.recompute_effective();
        doc
    }

    /// The working text for a file state: the file, or the text of a new file if it is missing.
    fn working_for(disk: &DiskState, layers: &Layers) -> Arc<Working> {
        if disk.exists() {
            Working::new(disk.text.clone(), Origin::Disk)
        } else {
            Working::new(new_file_text(layers), Origin::Template)
        }
    }

    /// The schema.
    #[must_use]
    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    /// A shared handle to the schema.
    #[must_use]
    pub fn schema_arc(&self) -> Arc<Schema> {
        Arc::clone(&self.schema)
    }

    /// The machine layers.
    #[must_use]
    pub fn layers(&self) -> &Layers {
        &self.layers
    }

    /// A shared handle to the machine layers.
    #[must_use]
    pub fn layers_arc(&self) -> Arc<Layers> {
        Arc::clone(&self.layers)
    }

    /// The file on disk as last read or written.
    #[must_use]
    pub fn disk(&self) -> &DiskState {
        &self.disk
    }

    /// The text the edits are applied to (the file, the template or replaced text).
    #[must_use]
    pub fn base_text(&self) -> &str {
        &self.working.text
    }

    /// Where the working text comes from.
    #[must_use]
    pub fn origin(&self) -> Origin {
        self.working.origin
    }

    /// The syntax error of the file, if it could not be parsed (structured editing is then
    /// disabled).
    #[must_use]
    pub fn syntax_error(&self) -> Option<&str> {
        self.working.syntax_error.as_deref()
    }

    /// Increases with every change of the values.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// The user layer (the values the file will contain).
    #[must_use]
    pub fn user(&self) -> &Table {
        &self.edited
    }

    /// The effective configuration (all layers merged).
    #[must_use]
    pub fn effective(&self) -> &Table {
        &self.effective
    }

    /// The effective value at `path`.
    #[must_use]
    pub fn effective_value(&self, path: &KeyPath) -> Option<&Value> {
        value::get(&self.effective, &self.effective_path(path))
    }

    /// The value the user file sets at `path`.
    #[must_use]
    pub fn user_value(&self, path: &KeyPath) -> Option<&Value> {
        value::get(&self.edited, &self.user_path(path))
    }

    /// The value that applies when the user file does not set `path` (machine or built-in
    /// default).
    #[must_use]
    pub fn inherited_value(&self, path: &KeyPath) -> Option<&Value> {
        value::get(&self.layers.machine, &self.effective_path(path))
    }

    /// Maps the key combination of a binding at `path` (if the path leads through a binding
    /// table) with `map(table, key)`.
    fn map_binding_key(&self, path: &KeyPath, map: impl Fn(&KeyPath, &str) -> Option<String>) -> KeyPath {
        if path.section() != Some("hotkeys") {
            return path.clone();
        }
        let segs = path.segments();
        for (i, seg) in segs.iter().enumerate() {
            let table = KeyPath::from_segments(&segs[..i]);
            if let Seg::Key(k) = seg
                && adapter::is_binding_table(&table)
            {
                let Some(mapped) = map(&table, k) else { return path.clone() };
                let mut out = segs.to_vec();
                out[i] = Seg::Key(mapped);
                return KeyPath::from_segments(&out);
            }
        }
        path.clone()
    }

    /// `path` in the spelling of the effective configuration, the policy locks and the
    /// findings: a key combination the user file writes as `"Alt + H"` is `alt+h` there, like in
    /// the loader. A spelling that nobody writes is taken in its canonical form.
    #[must_use]
    pub fn effective_path(&self, path: &KeyPath) -> KeyPath {
        self.map_binding_key(path, |table, key| {
            if let Some((_, _, merged)) = self.respelled.iter().find(|(t, w, _)| t == table && w == key) {
                return Some(merged.clone());
            }
            let present =
                value::get(&self.effective, table).and_then(Value::as_table).is_some_and(|t| t.contains_key(key));
            if present { None } else { adapter::canonical_hotkey(key) }
        })
    }

    /// `path` in the spelling of the user file: the binding `alt+h` of the effective
    /// configuration is the key `"Alt + H"` if the file writes it that way.
    #[must_use]
    pub fn user_path(&self, path: &KeyPath) -> KeyPath {
        let path = self.effective_path(path);
        self.map_binding_key(&path, |table, key| {
            self.respelled.iter().find(|(t, _, m)| t == table && m == key).map(|(_, written, _)| written.clone())
        })
    }

    /// The policy key that locks `path` (the path itself or one of its parents).
    #[must_use]
    pub fn locked_by(&self, path: &KeyPath) -> Option<&KeyPath> {
        let path = self.effective_path(path);
        self.layers.locked.iter().find(|k| path.starts_with(k))
    }

    /// The first policy key strictly inside `path`, e.g. the entry of one application in a
    /// binding (compound editors must not replace or remove `path` as a whole).
    #[must_use]
    pub fn lock_inside(&self, path: &KeyPath) -> Option<&KeyPath> {
        let path = self.effective_path(path);
        self.layers.locked.iter().find(|k| k.starts_with(&path) && **k != path)
    }

    /// Whether `path` or a value inside it is locked (compound editors must not replace it).
    #[must_use]
    pub fn has_locks_inside(&self, path: &KeyPath) -> bool {
        self.locked_by(path).is_some() || self.lock_inside(path).is_some()
    }

    /// Where the effective value of `path` comes from.
    #[must_use]
    pub fn source(&self, path: &KeyPath) -> Source {
        let effective = self.effective_path(path);
        if self.locked_by(&effective).is_some() {
            Source::Policy
        } else if self.user_value(&effective).is_some() {
            Source::User
        } else if self.layers.machine_keys.iter().any(|k| k.overlaps(&effective)) {
            Source::Machine
        } else if value::get(&self.layers.builtin, &effective).is_some() {
            Source::Builtin
        } else {
            Source::Unset
        }
    }

    /// The binding keys of the user layer that the loader merges under another spelling.
    fn respellings(user: &Table) -> Vec<(KeyPath, String, String)> {
        let mut tables = vec![KeyPath::from_keys(&["hotkeys", "bindings"])];
        let modes = KeyPath::from_keys(&["hotkeys", "modes"]);
        if let Some(Value::Table(m)) = value::get(user, &modes) {
            tables.extend(m.keys().map(|name| modes.key(name.clone()).key("bindings")));
        }
        let mut out = Vec::new();
        for table in tables {
            if let Some(Value::Table(bindings)) = value::get(user, &table) {
                for (written, merged) in adapter::binding_keys(bindings) {
                    if written != merged {
                        out.push((table.clone(), written, merged));
                    }
                }
            }
        }
        out
    }

    /// Merges the layers like the loader: machine layer, the user layer (hotkeys compared by
    /// key combination), the values the policy sets, then the entries the policy appends.
    fn recompute_effective(&mut self) {
        self.respelled = Self::respellings(&self.edited);
        let mut user = self.edited.clone();
        adapter::canonicalize_hotkeys(&mut user);
        let mut effective = self.layers.machine.clone();
        adapter::merge(&mut effective, user);
        adapter::merge(&mut effective, self.layers.policy_values.clone());
        for key in &self.layers.locked {
            if value::get(&self.layers.policy_values, key).is_none() {
                // A locked value the configuration types do not write out (its default).
                value::remove(&mut effective, key);
            }
        }
        // Arrays the policy appends to: its entries follow the user's (or inherited) entries.
        for (path, extra) in &self.layers.appended {
            match value::get_mut(&mut effective, path) {
                Some(Value::Array(a)) => a.extend(extra.iter().cloned()),
                _ => {
                    let _ = value::set(&mut effective, path, Value::Array(extra.clone()));
                }
            }
        }
        self.effective = effective;
    }

    /// The entries of the array at `path` that the user edits: the user's array or the
    /// inherited one, without the entries the policy appends.
    #[must_use]
    pub fn own_items(&self, path: &KeyPath) -> Vec<Value> {
        if let Some(Value::Array(a)) = self.user_value(path) {
            return a.clone();
        }
        let all = self.effective_value(path).and_then(Value::as_array).cloned().unwrap_or_default();
        let extra = self.layers.appended_to(&self.effective_path(path)).map_or(0, <[Value]>::len);
        all[..all.len().saturating_sub(extra)].to_vec()
    }

    /// The entries the administrator policy appends to the array at `path` (read-only).
    #[must_use]
    pub fn appended_items(&self, path: &KeyPath) -> &[Value] {
        self.layers.appended_to(&self.effective_path(path)).unwrap_or(&[])
    }

    fn touch(&mut self) {
        self.generation += 1;
        self.recompute_effective();
    }

    /// The current state of the edits (an undo step).
    fn step(&self) -> Step {
        Step { edited: self.edited.clone(), working: Arc::clone(&self.working), base: Arc::clone(&self.base) }
    }

    /// Makes `step` the current state of the edits and returns the previous one.
    fn restore(&mut self, step: Step) -> Step {
        Step {
            edited: std::mem::replace(&mut self.edited, step.edited),
            working: std::mem::replace(&mut self.working, step.working),
            base: std::mem::replace(&mut self.base, step.base),
        }
    }

    /// Adds `step` to the undo history.
    fn push_undo(&mut self, step: Step) {
        self.recorded += 1;
        self.undo.push(step);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
    }

    /// Records an undo step; returns whether one was added.
    fn snapshot(&mut self, path: Option<&KeyPath>) -> bool {
        // Consecutive edits of the same value (typing) form one undo step.
        if path.is_some() && path == self.last_edit.as_ref() {
            return false;
        }
        self.push_undo(self.step());
        self.redo.clear();
        self.last_edit = path.cloned();
        true
    }

    /// Whether the value at `path` may be replaced or removed: neither it, a parent nor a value
    /// inside it is locked by the policy (replacing a table would drop or override the locked
    /// values inside, which the daemon ignores).
    fn check_editable(&self, path: &KeyPath) -> Result<(), EditError> {
        if self.working.syntax_error.is_some() {
            return Err(EditError::SyntaxError);
        }
        if let Some(k) = self.locked_by(path).or_else(|| self.lock_inside(path)) {
            return Err(EditError::Locked(k.clone()));
        }
        Ok(())
    }

    /// Restores the values and the undo history after a failed edit.
    fn undo_failed(&mut self, before: Table, pushed: bool, last_edit: Option<KeyPath>) {
        self.edited = before;
        if pushed {
            self.undo.pop();
            self.recorded -= 1;
        }
        self.last_edit = last_edit;
    }

    /// Copies effective arrays into the user layer before an element of them is edited.
    fn materialize(&mut self, path: &KeyPath) {
        let segs = path.segments();
        for (i, seg) in segs.iter().enumerate() {
            if matches!(seg, Seg::Index(_)) && i > 0 {
                let array_path = KeyPath::from_segments(&segs[..i]);
                if value::get(&self.edited, &array_path).is_none() && self.effective_value(&array_path).is_some() {
                    let own = Value::Array(self.own_items(&array_path));
                    let _ = value::set(&mut self.edited, &array_path, own);
                }
            }
        }
    }

    /// Sets the value at `path` in the user layer.
    pub fn set(&mut self, path: &KeyPath, v: Value) -> Result<(), EditError> {
        self.check_editable(path)?;
        let path = self.user_path(path);
        if value::get(&self.edited, &path).is_some_and(|old| value::same(old, &v)) {
            return Ok(());
        }
        let (before, last_edit) = (self.edited.clone(), self.last_edit.clone());
        let pushed = self.snapshot(Some(&path));
        self.materialize(&path);
        if let Err(e) = value::set(&mut self.edited, &path, v) {
            self.undo_failed(before, pushed, last_edit);
            return Err(e.into());
        }
        self.touch();
        Ok(())
    }

    /// Removes the value at `path` from the user layer (the inherited value applies again).
    pub fn reset(&mut self, path: &KeyPath) -> Result<(), EditError> {
        self.check_editable(path)?;
        let path = self.user_path(path);
        if value::get(&self.edited, &path).is_none() {
            return Ok(());
        }
        self.snapshot(None);
        value::remove(&mut self.edited, &path);
        self.touch();
        Ok(())
    }

    /// Adds a binding that runs `command` to the binding table at `table` (`hotkeys.bindings`
    /// or a mode's bindings). A key combination that is already bound — in any spelling, by the
    /// user file, the machine defaults or the policy — is refused, so that an existing binding
    /// is never replaced by accident.
    pub fn add_binding(&mut self, table: &KeyPath, combo: &str, command: Value) -> Result<(), EditError> {
        let path = table.key(combo);
        if self.effective_value(&path).is_some() {
            return Err(EditError::Exists(combo.to_owned()));
        }
        self.set(&path, command)
    }

    fn array_mut(&mut self, array_path: &KeyPath) -> Result<&mut Vec<Value>, EditError> {
        if value::get(&self.edited, array_path).is_none() {
            let v = Value::Array(self.own_items(array_path));
            self.materialize(array_path);
            value::set(&mut self.edited, array_path, v)?;
        }
        match value::get_mut(&mut self.edited, array_path) {
            Some(Value::Array(a)) => Ok(a),
            _ => Err(EditError::Missing(array_path.clone())),
        }
    }

    /// Changes the array at `array_path` with `f` (the inherited array is copied into the user
    /// layer first).
    fn edit_array(
        &mut self,
        array_path: &KeyPath,
        f: impl FnOnce(&mut Vec<Value>) -> Result<(), EditError>,
    ) -> Result<(), EditError> {
        self.check_editable(array_path)?;
        let array_path = self.user_path(array_path);
        let (before, last_edit) = (self.edited.clone(), self.last_edit.clone());
        let pushed = self.snapshot(None);
        if let Err(e) = self.array_mut(&array_path).and_then(f) {
            self.undo_failed(before, pushed, last_edit);
            return Err(e);
        }
        self.touch();
        Ok(())
    }

    /// Inserts an element into the array at `array_path` (`index` = length appends).
    pub fn insert_element(&mut self, array_path: &KeyPath, index: usize, v: Value) -> Result<(), EditError> {
        self.edit_array(array_path, |a| {
            a.insert(index.min(a.len()), v);
            Ok(())
        })
    }

    /// Removes an element of the array at `array_path`.
    pub fn remove_element(&mut self, array_path: &KeyPath, index: usize) -> Result<(), EditError> {
        let missing = array_path.index(index);
        self.edit_array(array_path, |a| {
            if index >= a.len() {
                return Err(EditError::Missing(missing));
            }
            a.remove(index);
            Ok(())
        })
    }

    /// Moves an element of the array at `array_path` to another position.
    pub fn move_element(&mut self, array_path: &KeyPath, from: usize, to: usize) -> Result<(), EditError> {
        let missing = array_path.index(from.max(to));
        self.edit_array(array_path, |a| {
            if from >= a.len() || to >= a.len() {
                return Err(EditError::Missing(missing));
            }
            let v = a.remove(from);
            a.insert(to, v);
            Ok(())
        })
    }

    /// Renames a key of the table at `table_path` (keeps its position in the file). A name
    /// that already exists in the effective configuration (also only in the machine defaults or
    /// the policy, and for key combinations in any spelling) is refused.
    pub fn rename_key(&mut self, table_path: &KeyPath, old: &str, new: &str) -> Result<(), EditError> {
        let (old_path, new_path) = (table_path.key(old), table_path.key(new));
        self.check_editable(&old_path)?;
        self.check_editable(&new_path)?;
        if old == new {
            return Ok(());
        }
        // Respelling the same key combination (`Alt + H` → `alt+h`) is a rename, too.
        let same_entry = self.effective_path(&old_path) == self.effective_path(&new_path);
        if !same_entry && (self.user_value(&new_path).is_some() || self.effective_value(&new_path).is_some()) {
            return Err(EditError::Exists(new.to_owned()));
        }
        let user_old = self.user_path(&old_path);
        let Some(old_key) = user_old.last_key().map(str::to_owned) else {
            return Err(EditError::Missing(old_path));
        };
        if value::get(&self.edited, &user_old).is_none() {
            // An inherited entry: copy it under the new name.
            let v = self.effective_value(&old_path).cloned().ok_or_else(|| EditError::Missing(old_path.clone()))?;
            return self.set(&new_path, v);
        }
        let user_table = self.user_path(table_path);
        self.snapshot(None);
        value::rename_key(&mut self.edited, &user_table, &old_key, new);
        self.touch();
        Ok(())
    }

    /// Undoes the last edit: the values and the working text are restored as they were (a
    /// replaced text gets its comments back).
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        let current = self.restore(prev);
        self.redo.push(current);
        self.last_edit = None;
        self.touch();
        true
    }

    /// Redoes the last undone edit.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        let current = self.restore(next);
        self.undo.push(current);
        self.last_edit = None;
        self.touch();
        true
    }

    /// Whether there is something to undo / redo.
    #[must_use]
    pub fn history(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }

    /// A mark of the undo history: the edits after it can be joined into one undo step with
    /// [`Document::join_since`].
    #[must_use]
    pub fn undo_mark(&self) -> u64 {
        self.recorded
    }

    /// Joins the undo steps recorded since `mark` ([`Document::undo_mark`]) into one: a single
    /// undo goes back to the state before the first of them.
    pub fn join_since(&mut self, mark: u64) {
        let new = usize::try_from(self.recorded.saturating_sub(mark)).unwrap_or(usize::MAX);
        if new > 1 {
            let keep = self.undo.len().saturating_sub(new - 1);
            self.undo.truncate(keep);
            self.recorded -= u64::try_from(new - 1).unwrap_or(0);
        }
    }

    /// Ends the current undo step (e.g. when a text field loses focus).
    pub fn end_edit(&mut self) {
        self.last_edit = None;
    }

    /// Whether saving would change something: values were edited, or the working text is not
    /// the file's text (it was replaced, or an undo step brought back an older text).
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        if !value::same_table(&value::normalized(&self.edited), &value::normalized(&self.working.values)) {
            return true;
        }
        match self.working.origin {
            // An unchanged template is only written when something was changed.
            Origin::Template => self.disk.exists(),
            Origin::Disk | Origin::Replaced => !self.disk.exists() || self.working.text != self.disk.text,
        }
    }

    /// The values that differ from the file on disk.
    #[must_use]
    pub fn changes(&self) -> Vec<KeyPath> {
        value::diff(&value::normalized(&self.disk_values), &value::normalized(&self.edited))
            .into_iter()
            .map(|c| c.path)
            .collect()
    }

    /// Recomputes the findings if the values changed since the last call.
    pub fn refresh(&mut self) {
        if self.problems_generation == self.generation {
            return;
        }
        self.problems_generation = self.generation;
        let mut items = Vec::new();
        if let Some(e) = &self.working.syntax_error {
            items.push(Problem::error(KeyPath::root(), format!("syntax error: {e}")));
            self.problems = Problems::new(items);
            return;
        }
        // Numbers outside their range do not stop the validation (it reports them as well, and
        // its other findings stay visible); other structural problems do.
        let found = self.schema.check_parts(&self.edited);
        if found.structure.is_empty() {
            if let Some(msg) = adapter::structure_error(&self.edited) {
                items.push(Problem::error(KeyPath::root(), msg));
            } else {
                items.extend(adapter::validate(&self.effective));
            }
        }
        // Findings of the user layer use the file's spelling of key combinations; the pages
        // show the effective configuration.
        let structural = found.structure.into_iter().chain(found.ranges);
        items.extend(structural.map(|p| Problem { path: self.effective_path(&p.path), ..p }));
        self.problems = Problems::new(items);
    }

    /// The findings of the current values (call [`Document::refresh`] first).
    #[must_use]
    pub fn problems(&self) -> &Problems {
        &self.problems
    }

    /// Whether saving is allowed (no errors).
    #[must_use]
    pub fn can_save(&mut self) -> bool {
        self.refresh();
        !self.problems.has_errors()
    }

    /// Style preference for new tables at `path`.
    fn style_hint(&self, path: &KeyPath) -> Option<Style> {
        let node = self.schema.node_at(path, Some(&self.edited))?;
        if node.is_map() {
            return Some(Style::Standard);
        }
        if let Some(parent) = path.parent()
            && matches!(path.last(), Some(Seg::Key(_)))
            && self.schema.node_at(&parent, Some(&self.edited)).is_some_and(|p| p.is_map())
            && matches!(node.non_null().kind(), Kind::Object { .. })
        {
            return Some(Style::Standard);
        }
        if let Kind::Array(items) = node.non_null().kind()
            && let Kind::Object { fields, .. } = items.non_null().kind()
            && fields.len() >= 5
        {
            return Some(Style::Standard);
        }
        None
    }

    /// The text to save: the working text with the edits applied, keeping its formatting and
    /// its line endings (verified, see [`patch::render`]).
    pub fn render(&self) -> Result<String, PatchError> {
        if let Some(e) = &self.working.syntax_error {
            return Err(PatchError::Parse(e.clone()));
        }
        let hint = |p: &KeyPath| self.style_hint(p);
        patch::render(&self.working.text, &self.edited, &hint)
    }

    /// The edited values as a freshly formatted file (fallback if [`Document::render`] fails;
    /// comments are lost). Uses the line endings of the working text; verified like
    /// [`Document::render`].
    pub fn render_reformatted(&self) -> Result<String, String> {
        let body = toml::to_string_pretty(&self.edited).map_err(|e| e.to_string())?;
        let text = format!("# Tessera configuration (reformatted by the settings app)\n\n{body}");
        let text = crate::line_endings::restore(&self.working.text, &text);
        patch::verify(&text, &self.edited).map_err(|e| e.to_string())?;
        Ok(text)
    }

    /// Replaces the working text (raw editor, komorebi import); the edits are replaced too. This
    /// is one undo step, which brings back the previous text.
    ///
    /// The line breaks of `text` get the line endings of the current text
    /// ([`crate::line_endings::restore`]): its lines keep their endings, new lines get the ending
    /// most of its lines have. So text typed with plain line breaks (the text editor) or an
    /// imported configuration follows the line endings of a CRLF file.
    pub fn replace_text(&mut self, text: &str) -> Result<(), String> {
        let text = crate::line_endings::restore(&self.working.text, text);
        let table = parse(&text)?;
        if text == self.working.text
            && self.working.origin != Origin::Template
            && value::same_table(&value::normalized(&table), &value::normalized(&self.edited))
        {
            return Ok(()); // The same text and values: nothing changes.
        }
        self.snapshot(None);
        self.working = Arc::new(Working { text, values: table.clone(), origin: Origin::Replaced, syntax_error: None });
        self.edited = table;
        self.touch();
        Ok(())
    }

    /// The version of the file the current state was edited against: the file as it was loaded,
    /// saved or merged. Saving expects to find this version on disk; otherwise another program
    /// changed the file and saving is a conflict. It differs from [`Document::disk`] after Undo
    /// went back past a reload of a version that another program wrote.
    #[must_use]
    pub fn edited_against(&self) -> Fingerprint {
        self.base.fingerprint
    }

    /// Notes that the current state is being saved; [`Document::saved`] receives the result.
    pub fn begin_save(&mut self) {
        self.saving_from = Some((Arc::clone(&self.working), self.base.fingerprint));
    }

    /// Records a successful save of `text`, which is now the content of the file. Changes made
    /// while the file was being written stay unsaved:
    ///
    /// * edited values (the values differ from those of `text`) are kept on top of the saved
    ///   values;
    /// * if the working text was replaced since [`Document::begin_save`] (text applied in the
    ///   text editor, an import, an undo step), that text and its values stay as they are.
    ///
    /// States of the undo history that were edited against the same version of the file as the
    /// saved state are now edited against the saved file: Undo works across saving.
    pub fn saved(&mut self, text: &str, disk: DiskState) {
        let saved = parse(text).unwrap_or_else(|_| self.edited.clone());
        let (replaced, before) = match self.saving_from.take() {
            Some((from, against)) => (!Arc::ptr_eq(&from, &self.working), against),
            None => (false, self.base.fingerprint),
        };
        let base = Base::new(disk.fingerprint, saved.clone(), saved.clone());
        for step in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            if step.base.fingerprint == before {
                step.base = Arc::clone(&base);
            }
        }
        if !replaced || self.base.fingerprint == before {
            self.base = base;
        }
        if !replaced {
            let since = value::diff(&value::normalized(&saved), &value::normalized(&self.edited));
            let mut edited = saved.clone();
            value::apply(&mut edited, &since);
            self.working = Arc::new(Working {
                text: text.to_owned(),
                values: saved.clone(),
                origin: Origin::Disk,
                syntax_error: None,
            });
            self.edited = edited;
        }
        self.disk_values = saved;
        self.disk = disk;
        self.last_edit = None;
        self.touch();
    }

    /// Accepts a new version of the file that was changed by another program and merges the
    /// edits made here into it (three-way merge): the base is the version the current state was
    /// edited against (the file as it was loaded or saved, or the template if there was no file;
    /// after Undo past a reload, the version before that reload), "theirs" is the new version and
    /// "mine" are the values changed here since the base. Returns the values that were
    /// changed both here and there; the value from here wins. If their version turned a table
    /// into another kind of value (e.g. a binding with application entries into a plain
    /// command), a value of mine inside it cannot be set: my whole table replaces theirs there
    /// and is returned as well.
    pub fn rebase(&mut self, disk: DiskState) -> Result<Vec<KeyPath>, String> {
        let theirs = if disk.exists() { parse(&disk.text)? } else { Table::new() };
        let working = Self::working_for(&disk, &self.layers);
        if let Some(e) = &working.syntax_error {
            return Err(e.clone());
        }
        let base = working.values.clone();
        let mine = value::diff(&value::normalized(&self.base.loaded), &value::normalized(&self.edited));
        let their_changes = value::diff(&value::normalized(&self.base.disk), &value::normalized(&theirs));
        let mut conflicts: Vec<KeyPath> = mine
            .iter()
            .filter(|m| their_changes.iter().any(|t| t.path.overlaps(&m.path)))
            .map(|m| m.path.clone())
            .collect();
        // Without a file the template is the new base; my values go on top of it.
        let mut merged = base.clone();
        for failed in value::apply(&mut merged, &mine) {
            if let Some(table) = Self::non_table_parent(&merged, &failed.path)
                && let Some(own) = value::get(&self.edited, &table).cloned()
                && value::set(&mut merged, &table, own).is_ok()
                && !conflicts.contains(&table)
            {
                conflicts.push(table);
            }
        }
        self.snapshot(None);
        self.working = working;
        self.base = Base::new(disk.fingerprint, base, theirs.clone());
        self.disk_values = theirs;
        self.edited = merged;
        self.disk = disk;
        self.touch();
        Ok(conflicts)
    }

    /// The outermost parent of `path` that is in `values` but not a table (so no value can be set
    /// at `path`).
    fn non_table_parent(values: &Table, path: &KeyPath) -> Option<KeyPath> {
        let segs = path.segments();
        (1..segs.len())
            .map(|n| KeyPath::from_segments(&segs[..n]))
            .find(|parent| value::get(values, parent).is_some_and(|v| !v.is_table()))
    }

    /// Discards all edits and loads `disk`. The undo history stays, and the reload is an undo step
    /// when it changes the state (unsaved changes are dropped, or another program changed the
    /// file): Undo brings back the state before it, unsaved. That state was edited against the
    /// previous version of the file, so saving it after another program changed the file is a
    /// conflict ([`Document::edited_against`]).
    pub fn reload(&mut self, disk: DiskState) {
        let before = self.step();
        let undo = std::mem::take(&mut self.undo);
        let redo = std::mem::take(&mut self.redo);
        let generation = self.generation;
        *self = Self::open(disk, Arc::clone(&self.schema), Arc::clone(&self.layers));
        self.undo = undo;
        self.generation = generation + 1;
        let unchanged = before.working.text == self.working.text
            && value::same_table(&value::normalized(&before.edited), &value::normalized(&self.edited));
        if unchanged {
            // Nothing changed: Redo stays available.
            self.redo = redo;
        } else {
            self.push_undo(before);
        }
    }

    /// Replaces the machine layers (after the machine files changed).
    pub fn set_layers(&mut self, layers: Arc<Layers>) {
        self.layers = layers;
        self.touch();
    }

    /// Order of the keys of the table at `path`: the effective order (declaration order of
    /// the configuration types) followed by the remaining schema fields.
    #[must_use]
    pub fn field_order(&self, path: &KeyPath, schema_fields: &[&str]) -> Vec<String> {
        let mut out: Vec<String> = match if path.is_root() {
            Some(&self.effective)
        } else {
            self.effective_value(path).and_then(Value::as_table)
        } {
            Some(t) => t.keys().filter(|k| schema_fields.contains(&k.as_str())).cloned().collect(),
            None => Vec::new(),
        };
        for f in schema_fields {
            if !out.iter().any(|o| o == f) {
                out.push((*f).to_owned());
            }
        }
        out
    }

    /// The worst finding at or below `path`.
    #[must_use]
    pub fn worst_under(&self, path: &KeyPath) -> Option<Severity> {
        self.problems.worst_under(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::config::schema_json;
    use crate::storage::Fingerprint;

    fn disk(text: &str) -> DiskState {
        DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        }
    }

    fn missing() -> DiskState {
        DiskState { path: "tessera.toml".into(), text: String::new(), bom: false, fingerprint: Fingerprint::missing() }
    }

    fn doc_with(text: &str, layers: Layers) -> Document {
        Document::open(disk(text), Arc::new(Schema::new(schema_json())), Arc::new(layers))
    }

    fn doc(text: &str) -> Document {
        doc_with(text, Layers::builtin_only())
    }

    fn p(s: &str) -> KeyPath {
        KeyPath::parse(s)
    }

    const USER: &str = r#"# My Tessera setup
#:schema ./tessera.schema.json

[general]
# bigger steps for my 4k screen
resize_delta = 80   # px
focus_follows_mouse = true

[layout]
default = "columns"

[[rules]]
# chat apps
exe = "Discord.exe"
workspace = "chat"

[hotkeys.bindings]
"alt+h" = "focus left"   # vim
"alt+l" = "focus right"
"#;

    #[test]
    fn roundtrip_keeps_comments_and_changes_only_intended_keys() {
        let mut d = doc(USER);
        d.refresh();
        assert!(d.problems().all().iter().all(|x| x.severity != Severity::Error), "{:?}", d.problems());
        assert!(!d.is_dirty());
        assert_eq!(d.render().unwrap(), USER, "no edit, no change");

        d.set(&p("general.resize_delta"), Value::Integer(120)).unwrap();
        d.set(&p("layout.smart_gaps"), Value::Boolean(true)).unwrap();
        d.set(&p("rules[0].workspace"), Value::String("social".into())).unwrap();
        d.rename_key(&p("hotkeys.bindings"), "alt+l", "alt+shift+l").unwrap();
        assert!(d.is_dirty());
        let out = d.render().unwrap();

        // Comments and formatting survive.
        for line in ["# My Tessera setup", "# bigger steps for my 4k screen", "# chat apps", "# vim"] {
            assert!(out.contains(line), "{line} missing in\n{out}");
        }
        assert!(out.contains("resize_delta = 120   # px"));
        assert!(out.contains("\"alt+h\" = \"focus left\"   # vim\n\"alt+shift+l\" = \"focus right\"\n"));
        // Only the intended keys changed, no defaults were added.
        let before: Table = toml::from_str(USER).unwrap();
        let after: Table = toml::from_str(&out).unwrap();
        let changed: Vec<String> = value::diff(&before, &after).into_iter().map(|c| c.path.to_string()).collect();
        assert_eq!(
            changed,
            [
                "general.resize_delta",
                "layout.smart_gaps",
                "rules",
                "hotkeys.bindings.\"alt+l\"",
                "hotkeys.bindings.\"alt+shift+l\""
            ]
        );
        assert_eq!(after["rules"][0]["workspace"].as_str(), Some("social"));
        assert_eq!(after["rules"][0]["exe"].as_str(), Some("Discord.exe"));
        assert!(!out.contains("mouse_follows_focus"), "defaults are not written");
        let unchanged_lines = USER.lines().filter(|l| out.lines().any(|o| o == *l)).count();
        assert_eq!(unchanged_lines, USER.lines().count() - 3, "only three lines differ");
    }

    /// The edits of the scene editor (wallpaper page) keep comments and produce a configuration
    /// that tessera-fx reads back.
    #[test]
    fn scene_editor_roundtrip() {
        let before = "# my wallpapers\n[wallpaper]\nenabled = true\ndefault = \"aurora\"   # calm\n";
        let mut d = doc(before);
        let mut scene = Table::new();
        scene.insert("background".into(), Value::String("aurora".into()));
        d.set(&p("wallpaper.scenes.lake"), Value::Table(scene)).unwrap();
        d.set(&p("wallpaper.scenes.lake.parallax.strength"), Value::Float(0.05)).unwrap();
        d.set(&p("wallpaper.scenes.lake.parallax.invert"), Value::Boolean(true)).unwrap();
        let mut layer = Table::new();
        layer.insert("image".into(), Value::String("C:\\Pictures\\fg.png".into()));
        d.insert_element(&p("wallpaper.scenes.lake.layers"), 0, Value::Table(layer)).unwrap();
        d.set(&p("wallpaper.scenes.lake.layers[0].depth"), Value::Float(-0.5)).unwrap();
        let offset = Value::Array(vec![Value::Float(0.1), Value::Float(0.0)]);
        d.set(&p("wallpaper.scenes.lake.layers[0].offset"), offset).unwrap();
        d.set(&p("wallpaper.default"), Value::String("lake".into())).unwrap();
        let out = d.render().unwrap();
        assert!(out.starts_with("# my wallpapers\n[wallpaper]\n"), "{out}");
        assert!(out.contains("default = \"lake\"   # calm"), "{out}");
        let cfg = tessera_config::parse_str(&out, "test").unwrap();
        let lake = &cfg.wallpaper.scenes["lake"];
        assert_eq!(lake.background, "aurora".into());
        assert!(lake.parallax.invert && (lake.parallax.strength - 0.05).abs() < 1e-6, "{out}");
        assert_eq!(lake.layers[0].image, std::path::PathBuf::from("C:\\Pictures\\fg.png"));
        assert_eq!((lake.layers[0].depth, lake.layers[0].offset), (-0.5, [0.1, 0.0]));

        // A later edit changes one line and keeps the rest of the file as it is.
        let mut again = doc(&out);
        again.set(&p("wallpaper.scenes.lake.layers[0].opacity"), Value::Float(0.75)).unwrap();
        let edited = again.render().unwrap();
        let added: Vec<&str> = edited.lines().filter(|l| !out.lines().any(|o| o == *l)).collect();
        assert_eq!(added, ["opacity = 0.75"], "{edited}");
        assert_eq!(edited.lines().count(), out.lines().count() + 1);
        // Deleting the scene removes all of it.
        again.reset(&p("wallpaper.scenes.lake")).unwrap();
        let removed = again.render().unwrap();
        assert!(!removed.contains("lake]") && !removed.contains("fg.png"), "{removed}");
        assert!(tessera_config::parse_str(&removed, "test").unwrap().wallpaper.scenes.is_empty());
    }

    /// The edits of the widgets tab (wallpaper page) keep comments and produce a configuration
    /// that tessera-fx reads back.
    #[test]
    fn widget_editor_roundtrip() {
        use tessera_config::widget::{DotAfterSilence, TraceDirection};
        let before = "# my wallpapers\n[wallpaper]\nenabled = true   # on\n\n[[wallpaper.widgets]]\n# the first one\n\
                      kind = \"audio-trace\"\nname = \"Pulse\"\n";
        let mut d = doc(before);
        // The "New widget" row: a widget on monitor 1.
        let mut table = Table::new();
        table.insert("kind".into(), Value::String("audio-trace".into()));
        table.insert("monitors".into(), Value::Array(vec![Value::Integer(1)]));
        d.insert_element(&p("wallpaper.widgets"), 1, Value::Table(table)).unwrap();
        // Sliders, the colour, the direction and a click into the preview.
        d.set(&p("wallpaper.widgets[1].speed"), Value::Float(0.35)).unwrap();
        d.set(&p("wallpaper.widgets[1].silence_timeout"), Value::Float(3.0)).unwrap();
        d.set(&p("wallpaper.widgets[1].color"), Value::String("#ff3355".into())).unwrap();
        d.set(&p("wallpaper.widgets[1].direction"), Value::String("up".into())).unwrap();
        d.set(&p("wallpaper.widgets[1].dot_after_silence"), Value::String("fade".into())).unwrap();
        d.set(&p("wallpaper.widgets[1].position"), Value::Array(vec![Value::Float(0.5), Value::Float(0.8)])).unwrap();
        d.set(&p("wallpaper.widgets[0].glow"), Value::Float(0.25)).unwrap();
        let out = d.render().unwrap();
        for line in ["# my wallpapers", "enabled = true   # on", "# the first one", "name = \"Pulse\""] {
            assert!(out.contains(line), "{line} missing in\n{out}");
        }
        assert!(d.problems().all().iter().all(|x| x.severity != Severity::Error), "{:?}", d.problems());
        let cfg = tessera_config::parse_str(&out, "test").unwrap();
        assert!(tessera_config::validate(&cfg).is_empty(), "{:?}", tessera_config::validate(&cfg));
        let [first, second] = cfg.wallpaper.widgets.as_slice() else { panic!("{out}") };
        assert_eq!((first.name.as_str(), first.glow), ("Pulse", 0.25));
        assert_eq!(second.monitors, [tessera_config::bar::BarMonitor::Index(1)]);
        assert_eq!((second.speed, second.silence_timeout, second.position()), (0.35, 3.0, [0.5, 0.8]));
        assert_eq!((second.direction, second.dot_after_silence), (TraceDirection::Up, DotAfterSilence::Fade));
        assert_eq!(second.color(), tessera_core::Color::rgb(0xff, 0x33, 0x55));

        // Duplicating, moving and removing (the "⋯" menu) change only the list.
        let mut again = doc(&out);
        let copy = again.effective_value(&p("wallpaper.widgets[0]")).cloned().unwrap();
        again.insert_element(&p("wallpaper.widgets"), 1, copy).unwrap();
        again.move_element(&p("wallpaper.widgets"), 2, 0).unwrap();
        again.remove_element(&p("wallpaper.widgets"), 2).unwrap();
        let edited = again.render().unwrap();
        let cfg = tessera_config::parse_str(&edited, "test").unwrap();
        let names: Vec<(&str, f32)> = cfg.wallpaper.widgets.iter().map(|w| (w.name.as_str(), w.speed)).collect();
        assert_eq!(names, [("", 0.35), ("Pulse", 0.2)], "{edited}");
        assert!(edited.starts_with("# my wallpapers\n[wallpaper]\nenabled = true   # on\n"), "{edited}");
    }

    /// The example of docs/settings.md ("Saving").
    #[test]
    fn documented_example() {
        let before = "[general]\n# bigger steps for my 4k screen\nresize_delta = 50   # px\n\n# chat apps\n[[rules]]\nexe = \"Discord.exe\"\nworkspace = \"chat\"\n";
        let mut d = doc(before);
        d.set(&p("general.resize_delta"), Value::Integer(75)).unwrap();
        let mut rule = Table::new();
        rule.insert("exe".into(), Value::String("Spotify.exe".into()));
        rule.insert("workspace".into(), Value::String("music".into()));
        d.insert_element(&p("rules"), 1, Value::Table(rule)).unwrap();
        let after = "[general]\n# bigger steps for my 4k screen\nresize_delta = 75   # px\n\n# chat apps\n[[rules]]\nexe = \"Discord.exe\"\nworkspace = \"chat\"\n\n[[rules]]\nexe = \"Spotify.exe\"\nworkspace = \"music\"\n";
        assert_eq!(d.render().unwrap(), after);
    }

    #[test]
    fn reset_removes_the_key() {
        let mut d = doc(USER);
        assert_eq!(d.source(&p("general.focus_follows_mouse")), Source::User);
        d.reset(&p("general.focus_follows_mouse")).unwrap();
        assert_eq!(d.source(&p("general.focus_follows_mouse")), Source::Builtin);
        assert_eq!(d.effective_value(&p("general.focus_follows_mouse")), Some(&Value::Boolean(false)));
        let out = d.render().unwrap();
        assert!(!out.contains("focus_follows_mouse"));
        assert!(out.contains("# bigger steps"));
    }

    #[test]
    fn effective_values_and_sources() {
        let d = doc(USER);
        assert_eq!(d.effective_value(&p("general.resize_delta")), Some(&Value::Integer(80)));
        assert_eq!(d.effective_value(&p("general.mouse_follows_focus")), Some(&Value::Boolean(true)));
        assert_eq!(d.source(&p("general.mouse_follows_focus")), Source::Builtin);
        assert_eq!(d.source(&p("rules[0].slot")), Source::Unset);
        assert_eq!(
            d.field_order(&p("daemon"), &["watch_config", "log_level", "zzz"])[..2],
            ["log_level", "watch_config"]
        );
    }

    fn locked_layers() -> Layers {
        let mut l = Layers::builtin_only();
        let mut machine = l.builtin.clone();
        value::set(&mut machine, &p("bar.height"), Value::Integer(40)).unwrap();
        value::set(&mut machine, &p("bar.right"), Value::Array(vec![Value::String("clock".into())])).unwrap();
        let mut policy = machine.clone();
        value::set(&mut policy, &p("layout.container_padding"), Value::Integer(0)).unwrap();
        l.machine_keys = value::diff(&l.builtin, &machine).into_iter().map(|c| c.path).collect();
        l.machine = machine;
        l.policy = policy;
        value::set(&mut l.policy_values, &p("layout.container_padding"), Value::Integer(0)).unwrap();
        l.locked = vec![p("layout.container_padding")];
        l.defaults_file = Some("defaults.toml".into());
        l
    }

    #[test]
    fn policy_and_machine_defaults() {
        let mut d = doc_with("[layout]\ncontainer_padding = 12\n", locked_layers());
        assert_eq!(d.source(&p("layout.container_padding")), Source::Policy);
        assert_eq!(d.effective_value(&p("layout.container_padding")), Some(&Value::Integer(0)), "policy wins");
        assert_eq!(d.user_value(&p("layout.container_padding")), Some(&Value::Integer(12)));
        assert!(matches!(d.set(&p("layout.container_padding"), Value::Integer(3)), Err(EditError::Locked(_))));
        assert!(matches!(d.reset(&p("layout.container_padding")), Err(EditError::Locked(_))));
        assert!(d.has_locks_inside(&p("layout")));
        assert_eq!(d.source(&p("bar.height")), Source::Machine);
        assert_eq!(d.effective_value(&p("bar.height")), Some(&Value::Integer(40)));
        // Editing an element of an inherited array copies the array first.
        d.set(&p("bar.right[1]"), Value::String("cpu".into())).unwrap();
        assert_eq!(d.user_value(&p("bar.right")).unwrap().as_array().unwrap().len(), 2);
        assert_eq!(d.user_value(&p("bar.right[0]")).unwrap().as_str(), Some("clock"));
    }

    #[test]
    fn policy_appended_entries_stay_out_of_the_user_file() {
        let mut layers = Layers::builtin_only();
        let mut admin = Table::new();
        admin.insert("exe".into(), Value::String("admin.exe".into()));
        layers.appended = vec![(p("rules"), vec![Value::Table(admin)])];
        let mut d = doc_with(USER, layers);
        let rules = d.effective_value(&p("rules")).unwrap().as_array().unwrap().clone();
        assert_eq!(rules.len(), 2, "user rule + policy rule");
        assert_eq!(rules[1]["exe"].as_str(), Some("admin.exe"));
        assert_eq!(d.own_items(&p("rules")).len(), 1);
        assert_eq!(d.appended_items(&p("rules")).len(), 1);
        d.set(&p("rules[0].follow"), Value::Boolean(true)).unwrap();
        let out = d.render().unwrap();
        assert!(!out.contains("admin.exe"), "{out}");
        // Without a user array, editing copies only the inherited entries.
        let mut layers = Layers::builtin_only();
        layers.appended = vec![(p("general.default_workspaces"), vec![Value::String("admin".into())])];
        let mut d = doc_with("", layers);
        assert_eq!(d.effective_value(&p("general.default_workspaces")).unwrap().as_array().unwrap().len(), 6);
        d.insert_element(&p("general.default_workspaces"), 5, Value::String("6".into())).unwrap();
        let own = d.user_value(&p("general.default_workspaces")).unwrap().as_array().unwrap();
        assert_eq!(own.len(), 6);
        assert!(!own.contains(&Value::String("admin".into())));
    }

    #[test]
    fn new_file_with_machine_defaults_is_minimal() {
        let d = Document::open(missing(), Arc::new(Schema::new(schema_json())), Arc::new(locked_layers()));
        assert_eq!(d.origin(), Origin::Template);
        assert!(!d.is_dirty(), "an untouched template is not a change");
        assert!(d.user().is_empty());
        let d = Document::open(missing(), Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()));
        assert!(d.user().contains_key("hotkeys"), "without machine defaults the template is used");
        assert!(d.render().unwrap().contains("[hotkeys.bindings]"));
    }

    #[test]
    fn arrays_and_undo() {
        let mut d = doc(USER);
        let rules = p("rules");
        let mut r = Table::new();
        r.insert("exe".into(), Value::String("Spotify.exe".into()));
        d.insert_element(&rules, 0, Value::Table(r)).unwrap();
        d.move_element(&rules, 0, 1).unwrap();
        assert_eq!(d.user_value(&p("rules[1].exe")).unwrap().as_str(), Some("Spotify.exe"));
        d.remove_element(&rules, 0).unwrap();
        assert_eq!(d.user_value(&rules).unwrap().as_array().unwrap().len(), 1);
        assert!(d.undo());
        assert_eq!(d.user_value(&rules).unwrap().as_array().unwrap().len(), 2);
        assert!(d.redo());
        assert_eq!(d.user_value(&rules).unwrap().as_array().unwrap().len(), 1);
        // Typing into one field is one undo step.
        d.set(&p("layout.default"), Value::String("r".into())).unwrap();
        d.set(&p("layout.default"), Value::String("rows".into())).unwrap();
        assert!(d.undo());
        assert_eq!(d.user_value(&p("layout.default")).unwrap().as_str(), Some("columns"));
        assert!(matches!(d.remove_element(&rules, 9), Err(EditError::Missing(_))));
    }

    #[test]
    fn validation_findings_have_paths() {
        let mut d = doc(USER);
        d.set(&p("general.resize_delta"), Value::Integer(0)).unwrap();
        d.set(&p("hotkeys.bindings.\"alt+x\""), Value::String("fly away".into())).unwrap();
        d.set(&p("rules[0].workspace"), Value::String("nowhere".into())).unwrap();
        d.refresh();
        let problems = d.problems();
        assert!(problems.at(&p("hotkeys.bindings.\"alt+x\"")).any(|x| x.severity == Severity::Error), "{problems:?}");
        assert!(!d.can_save());
        d.set(&p("hotkeys.bindings.\"alt+x\""), Value::String("retile".into())).unwrap();
        d.refresh();
        let problems = d.problems();
        assert!(problems.at(&p("general.resize_delta")).any(|x| x.severity == Severity::Error), "{problems:?}");
        assert!(problems.at(&p("rules[0].workspace")).any(|x| x.severity == Severity::Warning), "{problems:?}");
        d.set(&p("general.resize_delta"), Value::Integer(10)).unwrap();
        assert!(d.can_save(), "warnings do not block saving");
    }

    #[test]
    fn syntax_errors_disable_structured_editing() {
        let mut d = doc("[general\nresize_delta = 1\n");
        assert!(d.syntax_error().is_some());
        assert!(matches!(d.set(&p("general.resize_delta"), Value::Integer(2)), Err(EditError::SyntaxError)));
        assert!(!d.can_save());
        d.replace_text("[general]\nresize_delta = 2\n").unwrap();
        assert!(d.syntax_error().is_none());
        assert!(d.is_dirty());
        assert!(d.render().unwrap().contains("resize_delta = 2"));
        assert!(d.replace_text("x = [").is_err());
    }

    #[test]
    fn rebase_applies_my_changes_on_theirs() {
        let mut d = doc(USER);
        d.set(&p("general.resize_delta"), Value::Integer(99)).unwrap();
        d.set(&p("layout.default"), Value::String("rows".into())).unwrap();
        // Someone else changed the layout and added a section with a comment.
        let theirs = USER.replace("default = \"columns\"", "default = \"grid\"") + "\n# theirs\n[bar]\nheight = 40\n";
        let conflicts = d.rebase(disk(&theirs)).unwrap();
        assert_eq!(conflicts, vec![p("layout.default")]);
        let out = d.render().unwrap();
        assert!(out.contains("resize_delta = 99   # px"));
        assert!(out.contains("default = \"rows\""), "my value wins");
        assert!(out.contains("# theirs\n[bar]\nheight = 40"), "{out}");
    }

    /// Edits joined with `join_since` are one undo step; the steps before stay.
    #[test]
    fn joined_edits_are_one_undo_step() {
        let mut d = doc("[bar]\nheight = 30\n");
        d.set(&KeyPath::parse("bar.height"), Value::Integer(32)).unwrap();
        let mark = d.undo_mark();
        d.set(&KeyPath::parse("bar.widgets.lyrics"), Value::Table(Table::new())).unwrap();
        d.insert_element(&KeyPath::parse("bar.center"), 0, Value::String("lyrics".into())).unwrap();
        d.join_since(mark);
        d.join_since(d.undo_mark());
        assert!(d.undo());
        assert!(d.user_value(&KeyPath::parse("bar.widgets.lyrics")).is_none());
        assert!(d.user_value(&KeyPath::parse("bar.center")).is_none());
        assert_eq!(d.user_value(&KeyPath::parse("bar.height")), Some(&Value::Integer(32)));
        assert!(d.undo() && !d.is_dirty() && !d.undo());
    }

    /// P6-M7: undoing "Apply text" (or an import) brings back the previous text with its
    /// comments, and the document is unchanged again; redo brings back the applied text.
    #[test]
    fn undo_restores_the_replaced_text() {
        let mut d = doc(USER);
        let typed = USER.replace("# bigger steps for my 4k screen\n", "").replace("80", "90");
        d.replace_text(&typed).unwrap();
        assert!(d.is_dirty());
        assert!(d.undo());
        assert_eq!(d.render().unwrap(), USER);
        assert_eq!(d.origin(), Origin::Disk);
        assert!(!d.is_dirty(), "everything is as in the file again");
        assert!(d.redo());
        assert_eq!(d.render().unwrap(), typed);
        assert!(d.is_dirty());
        // Applying the same text again is no new undo step.
        d.replace_text(&typed).unwrap();
        assert!(d.undo());
        assert_eq!(d.render().unwrap(), USER);
    }

    /// P6-M7: undoing a merge brings back the text and the values from before the merge; saving
    /// then writes them (the other program's version stays in the backups).
    #[test]
    fn undo_restores_the_text_before_a_merge() {
        let mut d = doc(USER);
        d.set(&p("general.resize_delta"), Value::Integer(99)).unwrap();
        let theirs = USER.replace("# My Tessera setup\n", "# Their header\n") + "\n[bar]\nheight = 40\n";
        d.rebase(disk(&theirs)).unwrap();
        assert!(d.render().unwrap().contains("# Their header"));
        assert!(d.undo());
        let out = d.render().unwrap();
        assert!(out.starts_with("# My Tessera setup") && out.contains("resize_delta = 99") && !out.contains("[bar]"));
        assert!(d.is_dirty(), "the file on disk is their version");
        assert!(d.redo());
        assert!(d.render().unwrap().contains("# Their header"));
    }

    /// P6-M7: after a save, undo returns to the text before the save (also a replaced one), and
    /// the document is unsaved again.
    #[test]
    fn undo_after_saving_is_unsaved() {
        let mut d = doc(USER);
        d.replace_text("[general]\nresize_delta = 5\n").unwrap();
        let text = d.render().unwrap();
        d.saved(&text, disk(&text));
        assert!(!d.is_dirty());
        assert!(d.undo());
        assert!(d.is_dirty(), "the file has the replaced text");
        assert_eq!(d.render().unwrap(), USER);
        assert!(d.redo());
        assert!(!d.is_dirty());
        // A template that became a file by saving is unsaved after undo, too.
        let mut d = Document::open(missing(), Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()));
        d.set(&p("general.resize_delta"), Value::Integer(7)).unwrap();
        let text = d.render().unwrap();
        d.saved(&text, disk(&text));
        d.replace_text("[general]\nresize_delta = 8\n").unwrap();
        d.undo();
        d.undo();
        assert_eq!(d.origin(), Origin::Template);
        assert!(d.is_dirty(), "saving writes the template over the file");
    }

    /// P6-N11: text applied while the file is written stays, unsaved; value edits made meanwhile
    /// stay too.
    #[test]
    fn text_replaced_while_saving_stays_unsaved() {
        let mut d = doc(USER);
        d.set(&p("general.resize_delta"), Value::Integer(81)).unwrap();
        let sent = d.render().unwrap();
        d.begin_save();
        let note = format!("{sent}# NOTE: applied while saving\n");
        d.replace_text(&note).unwrap();
        d.set(&p("layout.default"), Value::String("rows".into())).unwrap();
        d.saved(&sent, disk(&sent));
        assert!(d.is_dirty());
        let out = d.render().unwrap();
        assert!(out.contains("# NOTE: applied while saving") && out.contains("default = \"rows\""), "{out}");
        assert_eq!(d.changes(), vec![p("layout.default")]);
        // Without a replacement the saved text becomes the working text.
        let mut d = doc(USER);
        d.set(&p("general.resize_delta"), Value::Integer(81)).unwrap();
        let sent = d.render().unwrap();
        d.begin_save();
        d.saved(&sent, disk(&sent));
        assert!(!d.is_dirty());
        assert_eq!(d.base_text(), sent);
    }

    /// P6-N12: their version turned the table that holds my new value into a plain value: my
    /// table is kept (and reported), so the value reported as kept is really there.
    #[test]
    fn merge_keeps_my_table_that_they_turned_into_a_value() {
        let loaded = "[hotkeys.bindings.\"alt+h\"]\ndefault = \"focus left\"\napps = { \"a.exe\" = \"pass\" }\n";
        let mut d = doc(loaded);
        let mine = p("hotkeys.bindings.\"alt+h\".apps.\"b.exe\"");
        d.set(&mine, Value::String("pass".into())).unwrap();
        d.set(&p("general.resize_delta"), Value::Integer(9)).unwrap();
        let theirs = "[hotkeys.bindings]\n\"alt+h\" = \"close\"\n\"alt+j\" = \"focus down\"\n";
        let conflicts = d.rebase(disk(theirs)).unwrap();
        assert_eq!(conflicts, vec![mine.clone(), p("hotkeys.bindings.\"alt+h\"")]);
        assert_eq!(d.user_value(&mine).and_then(Value::as_str), Some("pass"));
        assert_eq!(d.user_value(&p("hotkeys.bindings.\"alt+h\".default")).and_then(Value::as_str), Some("focus left"));
        assert_eq!(d.user_value(&p("hotkeys.bindings.\"alt+j\"")).and_then(Value::as_str), Some("focus down"));
        assert_eq!(d.user_value(&p("general.resize_delta")), Some(&Value::Integer(9)));
        assert!(toml::from_str::<Table>(&d.render().unwrap()).is_ok());
    }

    #[test]
    fn saved_updates_the_base() {
        let mut d = doc(USER);
        d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
        let text = d.render().unwrap();
        d.saved(&text, disk(&text));
        assert!(!d.is_dirty());
        assert!(d.changes().is_empty());
        assert_eq!(d.render().unwrap(), text);
    }

    #[test]
    fn crlf_files_stay_crlf() {
        let text = "[general]\r\nresize_delta = 5\r\n";
        let mut d = doc(text);
        d.set(&p("general.focus_follows_mouse"), Value::Boolean(true)).unwrap();
        let out = d.render().unwrap();
        assert!(out.contains("resize_delta = 5\r\nfocus_follows_mouse = true\r\n"), "{out:?}");
        assert!(!out.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn style_hints_from_schema() {
        let mut d = doc("[bar]\nenabled = true\n[rgb]\nenabled = true\n");
        d.set(&p("bar.widgets.weather.type"), Value::String("custom".into())).unwrap();
        d.set(&p("hotkeys.modes.resize.enter"), Value::String("alt+r".into())).unwrap();
        let mut dev = Table::new();
        dev.insert("name".into(), Value::String("Strip".into()));
        dev.insert("backend".into(), Value::String("wled".into()));
        d.set(&p("rgb.devices"), Value::Array(vec![Value::Table(dev)])).unwrap();
        let out = d.render().unwrap();
        assert!(out.contains("[bar.widgets.weather]\ntype = \"custom\""), "{out}");
        assert!(out.contains("[hotkeys.modes.resize]\nenter = \"alt+r\""), "{out}");
        assert!(out.contains("[[rgb.devices]]\nname = \"Strip\""), "{out}");
    }

    /// P6-N15: `nan` is a valid TOML float; a file containing it is unchanged after loading and
    /// can be saved (also reformatted).
    #[test]
    fn nan_values_do_not_block_saving() {
        let text = "[wallpaper.params.aurora]\nspeed = nan   # keep\nglow = -nan\n\n[general]\nresize_delta = 30\n";
        let mut d = doc(text);
        assert!(!d.is_dirty());
        assert!(d.changes().is_empty());
        assert_eq!(d.render().unwrap(), text);
        d.set(&p("wallpaper.params.aurora.speed"), Value::Float(f64::NAN)).unwrap();
        assert!(!d.is_dirty(), "setting nan again changes nothing");
        d.set(&p("general.resize_delta"), Value::Integer(31)).unwrap();
        let out = d.render().unwrap();
        assert!(out.contains("speed = nan   # keep\nglow = -nan\n") && out.contains("resize_delta = 31"), "{out}");
        assert!(d.render_reformatted().unwrap().contains("nan"));
        d.saved(&out, disk(&out));
        assert!(!d.is_dirty());
    }

    #[test]
    fn reformatted_fallback_is_equivalent() {
        let mut d = doc(USER);
        d.set(&p("general.resize_delta"), Value::Integer(7)).unwrap();
        let text = d.render_reformatted().unwrap();
        let back: Table = toml::from_str(&text).unwrap();
        assert_eq!(value::normalized(&back), value::normalized(d.user()));
    }
}
