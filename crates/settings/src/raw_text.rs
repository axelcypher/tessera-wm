//! The text of the "Advanced (TOML)" page, and what saving does with text typed there that was
//! not applied yet.
//!
//! The text shows the file as it would be saved, with plain line breaks (a text field treats the
//! `\r` of a CRLF line ending as a character of its own); applying the text gives its lines the
//! line endings of the file again ([`Document::replace_text`]). Typing into it does not change
//! the document until the text is applied; [`plan_save`] makes sure such text is never dropped
//! silently:
//!
//! * valid text is applied before saving (like saving in a text editor);
//! * invalid text blocks saving (nothing is written, the text stays);
//! * text that was taken before values were changed on other pages ("stale" text, see
//!   [`RawText::is_stale`]) would undo those changes when applied, so the user is asked first.

use toml::Table;

use crate::backend::config as adapter;
use crate::document::Document;
use crate::{line_endings, value};

/// State of the text editor.
#[derive(Debug, Default)]
pub struct RawText {
    text: String,
    /// Generation of the document the text was rendered from.
    generation: u64,
    /// The values the text was rendered from.
    rendered_from: Table,
    /// The user typed into the text since it was rendered.
    edited: bool,
    /// The last checked text and its result.
    check: Option<(String, Result<(), String>)>,
}

impl RawText {
    /// Shows the current document (with plain line breaks), unless the user typed into the text.
    pub fn sync(&mut self, doc: &Document) {
        if !self.edited && self.generation != doc.generation() {
            let text = doc.render().unwrap_or_else(|_| doc.base_text().to_owned());
            self.text = line_endings::to_lf(&text);
            self.generation = doc.generation();
            self.rendered_from = doc.user().clone();
        }
    }

    /// The text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text for editing; call [`RawText::mark_edited`] when it was changed.
    pub fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    /// Records that the user changed the text.
    pub fn mark_edited(&mut self) {
        self.edited = true;
    }

    /// Replaces the text as if the user typed it.
    pub fn type_text(&mut self, text: &str) {
        text.clone_into(&mut self.text);
        self.edited = true;
    }

    /// Whether the text has changes that were not applied.
    #[must_use]
    pub const fn has_unapplied(&self) -> bool {
        self.edited
    }

    /// Whether the text has unapplied changes and the values were changed elsewhere (another
    /// page, undo, a merge) since it was taken: applying it would undo those changes.
    #[must_use]
    pub fn is_stale(&self, doc: &Document) -> bool {
        self.edited && !value::same_table(&value::normalized(doc.user()), &value::normalized(&self.rendered_from))
    }

    /// The syntax and structure check of the text, like the loader's (cached).
    pub fn check(&mut self) -> Result<(), String> {
        match &self.check {
            Some((checked, result)) if *checked == self.text => result.clone(),
            _ => {
                let result = check(&self.text);
                self.check = Some((self.text.clone(), result.clone()));
                result
            }
        }
    }

    /// Makes the text the content of the document.
    pub fn apply(&mut self, doc: &mut Document) -> Result<(), String> {
        self.check()?;
        doc.replace_text(&self.text)?;
        self.edited = false;
        self.generation = doc.generation();
        self.rendered_from = doc.user().clone();
        Ok(())
    }

    /// Drops the typed text; the editor shows the document again.
    pub fn revert(&mut self) {
        self.edited = false;
        self.generation = 0;
    }
}

/// Syntax check like the loader: TOML syntax (with line and column), then the structure.
fn check(text: &str) -> Result<(), String> {
    if let Err(e) = text.parse::<toml_edit::DocumentMut>() {
        return Err(e.to_string());
    }
    match adapter::text_error(text, "tessera.toml") {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// A one-line summary of a (multi-line) parser message: its first and its last line.
#[must_use]
pub fn summary(message: &str) -> String {
    let mut lines = message.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('|'));
    let first = lines.next().unwrap_or_default().to_owned();
    match lines.next_back() {
        Some(last) if !last.starts_with(|c: char| c.is_ascii_digit()) => format!("{first}: {last}"),
        _ => first,
    }
}

/// What saving does with unapplied text of the TOML editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingText {
    /// Apply it first; ask if it is stale.
    Include,
    /// Apply it even though it is stale (the user confirmed).
    ApplyStale,
    /// Save without it; it stays in the editor, unapplied (the user chose so).
    Leave,
}

/// The outcome of preparing a save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavePlan {
    /// Write this text (unapplied text of the TOML editor was applied first).
    Write(String),
    /// The file already has exactly this content: nothing is written.
    Unchanged,
    /// The unapplied text of the TOML editor is not valid; nothing is saved and the text stays.
    InvalidText(String),
    /// The unapplied text of the TOML editor is stale; ask whether to apply it.
    StaleText,
    /// The values have errors; nothing is saved.
    Blocked,
    /// The edits cannot be applied to the formatting of the file (an internal error).
    PatchFailed(String),
}

/// Decides what saving does now (see the module documentation). May apply the text of the TOML
/// editor to the document. For [`SavePlan::Write`] the document notes that it is being saved
/// ([`Document::begin_save`]), so that text applied while the file is written is kept.
pub fn plan_save(doc: &mut Document, raw: &mut RawText, pending: PendingText) -> SavePlan {
    if raw.has_unapplied() && pending != PendingText::Leave {
        if let Err(e) = raw.check() {
            return SavePlan::InvalidText(e);
        }
        if pending == PendingText::Include && raw.is_stale(doc) {
            return SavePlan::StaleText;
        }
        if let Err(e) = raw.apply(doc) {
            return SavePlan::InvalidText(e);
        }
    }
    if !doc.can_save() {
        return SavePlan::Blocked;
    }
    match doc.render() {
        Ok(text) if doc.disk().exists() && text == doc.disk().text => SavePlan::Unchanged,
        Ok(text) => {
            doc.begin_save();
            SavePlan::Write(text)
        }
        Err(e) => SavePlan::PatchFailed(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use toml::Value;

    use super::*;
    use crate::backend::config::{Layers, schema_json};
    use crate::keypath::KeyPath;
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};

    const FILE: &str = "[general]\nresize_delta = 30\n\n[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n";

    fn doc(text: &str) -> Document {
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
    }

    fn opened(text: &str) -> (Document, RawText) {
        let d = doc(text);
        let mut raw = RawText::default();
        raw.sync(&d);
        (d, raw)
    }

    #[test]
    fn nothing_to_save() {
        let (mut d, mut raw) = opened(FILE);
        assert_eq!(raw.text(), FILE);
        assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::Unchanged);
    }

    /// P6-H1: Ctrl+S with typed, unapplied text saves that text.
    #[test]
    fn unapplied_text_is_saved() {
        let (mut d, mut raw) = opened(FILE);
        let typed = format!("{FILE}\"alt+j\" = \"focus down\"\n");
        raw.type_text(&typed);
        assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::Write(typed.clone()));
        assert!(!raw.has_unapplied());
        assert_eq!(
            d.user_value(&KeyPath::parse("hotkeys.bindings.\"alt+j\"")).and_then(Value::as_str),
            Some("focus down")
        );
    }

    #[test]
    fn invalid_text_blocks_saving_and_stays() {
        let (mut d, mut raw) = opened(FILE);
        d.set(&KeyPath::parse("general.resize_delta"), Value::Integer(40)).unwrap();
        raw.sync(&d);
        raw.type_text("[general\n");
        assert!(matches!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::InvalidText(_)));
        assert!(raw.has_unapplied(), "the typed text is kept");
        assert_eq!(raw.text(), "[general\n");
        // Saving without it is the user's explicit choice.
        assert!(matches!(plan_save(&mut d, &mut raw, PendingText::Leave), SavePlan::Write(t) if t.contains("40")));
        assert!(raw.has_unapplied());
    }

    /// P6-N9: text taken before a change on another page would undo that change.
    #[test]
    fn stale_text_is_not_applied_without_asking() {
        let (mut d, mut raw) = opened(FILE);
        raw.type_text(&FILE.replace("30", "35"));
        assert!(!raw.is_stale(&d));
        d.set(&KeyPath::parse("general.focus_follows_mouse"), Value::Boolean(true)).unwrap();
        assert!(raw.is_stale(&d));
        assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::StaleText);
        assert_eq!(d.user_value(&KeyPath::parse("general.focus_follows_mouse")), Some(&Value::Boolean(true)));
        let SavePlan::Write(text) = plan_save(&mut d, &mut raw, PendingText::ApplyStale) else { panic!() };
        assert!(text.contains("resize_delta = 35") && !text.contains("focus_follows_mouse"), "{text}");
        // Undoing the other change makes the text current again.
        let (mut d, mut raw) = opened(FILE);
        raw.type_text(&FILE.replace("30", "35"));
        d.set(&KeyPath::parse("general.focus_follows_mouse"), Value::Boolean(true)).unwrap();
        d.undo();
        assert!(!raw.is_stale(&d));
    }

    /// P6-N14: the text editor of a CRLF file shows plain line breaks (no invisible `\r` that
    /// Backspace could leave behind); typed lines are saved with the file's line endings, and
    /// the lines of a mixed file keep theirs.
    #[test]
    fn line_endings_of_typed_text() {
        let crlf = "[general]\r\nresize_delta = 5\r\n";
        let (mut d, mut raw) = opened(crlf);
        assert_eq!(raw.text(), "[general]\nresize_delta = 5\n");
        // Backspace at the start of an empty line removes the whole line break.
        raw.type_text(&format!("{}\nfocus_follows_mouse = true\n", raw.text()));
        raw.type_text(&raw.text().replacen("5\n\nfocus", "5\nfocus", 1));
        assert_eq!(raw.check(), Ok(()));
        let SavePlan::Write(out) = plan_save(&mut d, &mut raw, PendingText::Include) else { panic!() };
        assert_eq!(out, "[general]\r\nresize_delta = 5\r\nfocus_follows_mouse = true\r\n");
        // Typing the unchanged text of a CRLF file changes nothing.
        let (mut d, mut raw) = opened(crlf);
        raw.type_text("[general]\nresize_delta = 5\n");
        assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::Unchanged);
        // Mixed endings: every line keeps its own.
        let mixed = "# lf\n[general]\r\nresize_delta = 5\r\n";
        let (mut d, mut raw) = opened(mixed);
        raw.type_text(&raw.text().replace("5", "6"));
        let SavePlan::Write(out) = plan_save(&mut d, &mut raw, PendingText::Include) else { panic!() };
        assert_eq!(out, "# lf\n[general]\r\nresize_delta = 6\r\n");
    }

    #[test]
    fn errors_block_saving() {
        let (mut d, mut raw) = opened(FILE);
        raw.type_text("[general]\nresize_delta = 0\n");
        assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::Blocked);
        assert!(!raw.has_unapplied(), "applied: the errors are shown on the pages");
    }

    #[test]
    fn revert_and_sync() {
        let (mut d, mut raw) = opened(FILE);
        raw.type_text("x");
        d.set(&KeyPath::parse("general.resize_delta"), Value::Integer(31)).unwrap();
        raw.sync(&d);
        assert_eq!(raw.text(), "x", "typed text is not replaced");
        raw.revert();
        raw.sync(&d);
        assert!(raw.text().contains("resize_delta = 31"));
    }

    #[test]
    fn summaries() {
        let e = check("[general\nx = 1\n").unwrap_err();
        let s = summary(&e);
        assert!(!s.contains('\n') && s.contains("line 1"), "{s}");
        assert_eq!(summary("one line"), "one line");
    }
}
