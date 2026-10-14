//! The document model: the user's `tessera.toml` as loaded, the edits made in the editor, the
//! layers below and above it (built-in defaults, machine defaults, policy) and the resulting
//! effective configuration with its validation findings.
//!
//! Values are kept as TOML value trees. The *user layer* ([`Document::user`]) contains exactly
//! the keys written in the file; editing a value writes only that key, resetting removes it.
//! Arrays replace the array of lower layers as a whole (like the loader), so editing an element
//! of an array that the user file does not contain first copies the effective array into the
//! user layer.

use std::sync::Arc;

use toml::{Table, Value};

use crate::backend::config::{self as adapter, Layers};
use crate::keypath::{KeyPath, Seg};
use crate::patch::{self, PatchError, Style};
use crate::schema::{Kind, Schema};
use crate::storage::DiskState;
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

/// The edited configuration file.
#[derive(Debug, Clone)]
pub struct Document {
    schema: Arc<Schema>,
    layers: Arc<Layers>,
    disk: DiskState,
    disk_values: Table,
    base_text: String,
    base: Table,
    origin: Origin,
    edited: Table,
    effective: Table,
    syntax_error: Option<String>,
    generation: u64,
    problems: Problems,
    problems_generation: u64,
    undo: Vec<Table>,
    redo: Vec<Table>,
    last_edit: Option<KeyPath>,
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
        let (base_text, origin) =
            if disk.exists() { (disk.text.clone(), Origin::Disk) } else { (new_file_text(&layers), Origin::Template) };
        let (base, syntax_error) = match parse(&base_text) {
            Ok(t) => (t, None),
            Err(e) => (Table::new(), Some(e)),
        };
        let disk_values = if disk.exists() { base.clone() } else { Table::new() };
        let mut doc = Self {
            schema,
            layers,
            disk,
            disk_values,
            base_text,
            edited: base.clone(),
            base,
            origin,
            effective: Table::new(),
            syntax_error,
            generation: 1,
            problems: Problems::default(),
            problems_generation: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
        };
        doc.recompute_effective();
        doc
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
        &self.base_text
    }

    /// Where the working text comes from.
    #[must_use]
    pub const fn origin(&self) -> Origin {
        self.origin
    }

    /// The syntax error of the file, if it could not be parsed (structured editing is then
    /// disabled).
    #[must_use]
    pub fn syntax_error(&self) -> Option<&str> {
        self.syntax_error.as_deref()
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
        value::get(&self.effective, path)
    }

    /// The value the user file sets at `path`.
    #[must_use]
    pub fn user_value(&self, path: &KeyPath) -> Option<&Value> {
        value::get(&self.edited, path)
    }

    /// The value that applies when the user file does not set `path` (machine or built-in
    /// default).
    #[must_use]
    pub fn inherited_value(&self, path: &KeyPath) -> Option<&Value> {
        value::get(&self.layers.machine, path)
    }

    /// The policy key that locks `path` (the path itself or one of its parents).
    #[must_use]
    pub fn locked_by(&self, path: &KeyPath) -> Option<&KeyPath> {
        self.layers.locked.iter().find(|k| path.starts_with(k))
    }

    /// Whether a value inside `path` is locked (compound editors must not replace it).
    #[must_use]
    pub fn has_locks_inside(&self, path: &KeyPath) -> bool {
        self.layers.locked.iter().any(|k| k.starts_with(path))
    }

    /// Where the effective value of `path` comes from.
    #[must_use]
    pub fn source(&self, path: &KeyPath) -> Source {
        if self.locked_by(path).is_some() {
            Source::Policy
        } else if self.user_value(path).is_some() {
            Source::User
        } else if self.layers.machine_keys.iter().any(|k| k.overlaps(path)) {
            Source::Machine
        } else if value::get(&self.layers.builtin, path).is_some() {
            Source::Builtin
        } else {
            Source::Unset
        }
    }

    fn recompute_effective(&mut self) {
        let mut effective = self.layers.machine.clone();
        adapter::merge(&mut effective, self.edited.clone());
        for key in &self.layers.locked {
            match value::get(&self.layers.policy, key) {
                Some(v) => {
                    let _ = value::set(&mut effective, key, v.clone());
                }
                None => {
                    value::remove(&mut effective, key);
                }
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
        let extra = self.layers.appended_to(path).map_or(0, <[Value]>::len);
        all[..all.len().saturating_sub(extra)].to_vec()
    }

    /// The entries the administrator policy appends to the array at `path` (read-only).
    #[must_use]
    pub fn appended_items(&self, path: &KeyPath) -> &[Value] {
        self.layers.appended_to(path).unwrap_or(&[])
    }

    fn touch(&mut self) {
        self.generation += 1;
        self.recompute_effective();
    }

    fn snapshot(&mut self, path: Option<&KeyPath>) {
        // Consecutive edits of the same value (typing) form one undo step.
        if path.is_some() && path == self.last_edit.as_ref() {
            return;
        }
        self.undo.push(self.edited.clone());
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last_edit = path.cloned();
    }

    fn check_editable(&self, path: &KeyPath) -> Result<(), EditError> {
        if self.syntax_error.is_some() {
            return Err(EditError::SyntaxError);
        }
        if let Some(k) = self.locked_by(path) {
            return Err(EditError::Locked(k.clone()));
        }
        Ok(())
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
        if self.user_value(path) == Some(&v) {
            return Ok(());
        }
        let before = self.edited.clone();
        self.snapshot(Some(path));
        self.materialize(path);
        if let Err(e) = value::set(&mut self.edited, path, v) {
            self.edited = before;
            return Err(e.into());
        }
        self.touch();
        Ok(())
    }

    /// Removes the value at `path` from the user layer (the inherited value applies again).
    pub fn reset(&mut self, path: &KeyPath) -> Result<(), EditError> {
        self.check_editable(path)?;
        if self.user_value(path).is_none() {
            return Ok(());
        }
        self.snapshot(None);
        value::remove(&mut self.edited, path);
        self.touch();
        Ok(())
    }

    fn array_mut(&mut self, array_path: &KeyPath) -> Result<&mut Vec<Value>, EditError> {
        self.check_editable(array_path)?;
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

    /// Inserts an element into the array at `array_path` (`index` = length appends).
    pub fn insert_element(&mut self, array_path: &KeyPath, index: usize, v: Value) -> Result<(), EditError> {
        self.check_editable(array_path)?;
        self.snapshot(None);
        let a = self.array_mut(array_path)?;
        let index = index.min(a.len());
        a.insert(index, v);
        self.touch();
        Ok(())
    }

    /// Removes an element of the array at `array_path`.
    pub fn remove_element(&mut self, array_path: &KeyPath, index: usize) -> Result<(), EditError> {
        self.check_editable(array_path)?;
        self.snapshot(None);
        let a = self.array_mut(array_path)?;
        if index >= a.len() {
            return Err(EditError::Missing(array_path.index(index)));
        }
        a.remove(index);
        self.touch();
        Ok(())
    }

    /// Moves an element of the array at `array_path` to another position.
    pub fn move_element(&mut self, array_path: &KeyPath, from: usize, to: usize) -> Result<(), EditError> {
        self.check_editable(array_path)?;
        self.snapshot(None);
        let a = self.array_mut(array_path)?;
        if from >= a.len() || to >= a.len() {
            return Err(EditError::Missing(array_path.index(from.max(to))));
        }
        let v = a.remove(from);
        a.insert(to, v);
        self.touch();
        Ok(())
    }

    /// Renames a key of the table at `table_path` (keeps its position in the file).
    pub fn rename_key(&mut self, table_path: &KeyPath, old: &str, new: &str) -> Result<(), EditError> {
        self.check_editable(&table_path.key(old))?;
        self.check_editable(&table_path.key(new))?;
        if old == new {
            return Ok(());
        }
        if self.user_value(&table_path.key(new)).is_some() {
            return Err(EditError::Exists(new.to_owned()));
        }
        if self.user_value(&table_path.key(old)).is_none() {
            // An inherited entry: copy it under the new name.
            let v = self
                .effective_value(&table_path.key(old))
                .cloned()
                .ok_or_else(|| EditError::Missing(table_path.key(old)))?;
            return self.set(&table_path.key(new), v);
        }
        self.snapshot(None);
        value::rename_key(&mut self.edited, table_path, old, new);
        self.touch();
        Ok(())
    }

    /// Undoes the last edit.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.edited, prev));
        self.last_edit = None;
        self.touch();
        true
    }

    /// Redoes the last undone edit.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.edited, next));
        self.last_edit = None;
        self.touch();
        true
    }

    /// Whether there is something to undo / redo.
    #[must_use]
    pub fn history(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }

    /// Ends the current undo step (e.g. when a text field loses focus).
    pub fn end_edit(&mut self) {
        self.last_edit = None;
    }

    /// Whether saving would change something.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        if value::normalized(&self.edited) != value::normalized(&self.base) {
            return true;
        }
        match self.origin {
            Origin::Disk => false,
            Origin::Template => false,
            Origin::Replaced => self.base_text != self.disk.text || !self.disk.exists(),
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
        if let Some(e) = &self.syntax_error {
            items.push(Problem::error(KeyPath::root(), format!("syntax error: {e}")));
            self.problems = Problems::new(items);
            return;
        }
        let structural = self.schema.check(&self.edited);
        if structural.is_empty() {
            if let Some(msg) = adapter::structure_error(&self.edited) {
                items.push(Problem::error(KeyPath::root(), msg));
            } else {
                items.extend(adapter::validate(&self.effective));
            }
        }
        items.extend(structural);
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
        if let Some(e) = &self.syntax_error {
            return Err(PatchError::Parse(e.clone()));
        }
        let hint = |p: &KeyPath| self.style_hint(p);
        patch::render(&self.base_text, &self.edited, &hint)
    }

    /// The edited values as a freshly formatted file (fallback if [`Document::render`] fails;
    /// comments are lost). Uses the line endings of the working text; verified like
    /// [`Document::render`].
    pub fn render_reformatted(&self) -> Result<String, String> {
        let body = toml::to_string_pretty(&self.edited).map_err(|e| e.to_string())?;
        let text = format!("# Tessera configuration (reformatted by the settings app)\n\n{body}");
        let text = crate::line_endings::restore(&self.base_text, &text);
        patch::verify(&text, &self.edited).map_err(|e| e.to_string())?;
        Ok(text)
    }

    /// Replaces the working text (raw editor, komorebi import). The edits are replaced too.
    pub fn replace_text(&mut self, text: &str) -> Result<(), String> {
        let table = parse(text)?;
        self.snapshot(None);
        self.base_text = text.to_owned();
        self.base = table.clone();
        self.edited = table;
        self.origin = Origin::Replaced;
        self.syntax_error = None;
        self.touch();
        Ok(())
    }

    /// Records a successful save of `text`, which is now the content of the file.
    pub fn saved(&mut self, text: &str, disk: DiskState) {
        self.disk_values = parse(text).unwrap_or_else(|_| self.edited.clone());
        self.base_text = text.to_owned();
        self.base = self.disk_values.clone();
        self.edited = self.disk_values.clone();
        self.disk = disk;
        self.origin = Origin::Disk;
        self.last_edit = None;
        self.touch();
    }

    /// Accepts a new version of the file that was changed by another program, applying the
    /// edits made here on top of it. Returns the values that were changed both here and
    /// there (the value from here wins).
    pub fn rebase(&mut self, disk: DiskState) -> Result<Vec<KeyPath>, String> {
        let theirs = if disk.exists() { parse(&disk.text)? } else { Table::new() };
        let mine = value::diff(&self.disk_values, &self.edited);
        let their_changes = value::diff(&self.disk_values, &theirs);
        let conflicts: Vec<KeyPath> = mine
            .iter()
            .filter(|m| their_changes.iter().any(|t| t.path.overlaps(&m.path)))
            .map(|m| m.path.clone())
            .collect();
        let mut merged = theirs.clone();
        value::apply(&mut merged, &mine);
        self.snapshot(None);
        if disk.exists() {
            self.base_text = disk.text.clone();
            self.origin = Origin::Disk;
        } else {
            self.base_text = new_file_text(&self.layers);
            self.origin = Origin::Template;
        }
        self.base = parse(&self.base_text)?;
        if !disk.exists() {
            // The template is the new base; keep my values on top of it.
            let mut on_template = self.base.clone();
            value::apply(&mut on_template, &mine);
            merged = on_template;
        }
        self.disk_values = theirs;
        self.edited = merged;
        self.disk = disk;
        self.syntax_error = None;
        self.touch();
        Ok(conflicts)
    }

    /// Discards all edits and loads `disk`.
    pub fn reload(&mut self, disk: DiskState) {
        *self = Self::open(disk, Arc::clone(&self.schema), Arc::clone(&self.layers));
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

    #[test]
    fn reformatted_fallback_is_equivalent() {
        let mut d = doc(USER);
        d.set(&p("general.resize_delta"), Value::Integer(7)).unwrap();
        let text = d.render_reformatted().unwrap();
        let back: Table = toml::from_str(&text).unwrap();
        assert_eq!(value::normalized(&back), value::normalized(d.user()));
    }
}
