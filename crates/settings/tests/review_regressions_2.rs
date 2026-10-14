//! Regression tests for the findings of the second phase 6 review
//! (`docs/reviews/phase-6-attempt-2.md`).
//!
//! The reviewer's confirmation tests (`review-tests/phase-6-attempt-2.rs`) are kept here: the
//! former `bug_*` tests are named after the behaviour they check and name their finding; the
//! former `ok_*` tests check risky paths. Further tests cover the parts of the findings that the
//! reviewer reproduced in the user interface (the logic behind them).
//!
//! Some tests need a special environment and are ignored otherwise (see their documentation):
//! a file size limit of 16 KiB with SIGXFSZ ignored, or an unprivileged user.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::path::PathBuf;
use std::sync::Arc;

use tessera_config::{LoadOptions, Sources};
use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::document::Document;
use tessera_settings::keypath::KeyPath;
use tessera_settings::raw_text::{PendingText, RawText, SavePlan, plan_save};
use tessera_settings::schema::Schema;
use tessera_settings::storage::{DiskState, Fingerprint};
use tessera_settings::value;
use toml::Value;

fn p(s: &str) -> KeyPath {
    KeyPath::parse(s)
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tessera-settings-p6a2-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn disk(text: &str) -> DiskState {
    DiskState {
        path: "tessera.toml".into(),
        text: text.into(),
        bom: false,
        fingerprint: Fingerprint::of(text.as_bytes()),
    }
}

fn schema() -> Arc<Schema> {
    Arc::new(Schema::new(adapter::schema_json()))
}

fn doc_with(text: &str, layers: Layers) -> Document {
    Document::open(disk(text), schema(), Arc::new(layers))
}

fn doc(text: &str) -> Document {
    doc_with(text, Layers::builtin_only())
}

/// A file with the comments a user cares about.
const COMMENTED: &str = "# My Tessera setup (hand written, keep these notes!)\n\
[general]\n\
# bigger steps for my 4k screen\n\
resize_delta = 80   # px\n\
\n\
[layout]\n\
default = \"columns\"   # I like columns\n\
\n\
# chat apps\n\
[[rules]]\n\
exe = \"Discord.exe\"\n\
workspace = \"2\"\n";

// =============================================================================================
// P6-M7: undo after replacing the text (import, "Apply text").
// =============================================================================================

/// Import from komorebi ("Load into editor"), then Undo (Ctrl+Z): the values and the text with
/// the user's comments come back, and nothing is unsaved.
#[test]
fn undo_after_an_import_brings_back_the_comments_of_the_file() {
    let mut d = doc(COMMENTED);
    let migrated = "#:schema https://example/tessera.schema.json\n\
# Migrated from komorebi by the Tessera settings. Values not listed here use Tessera's defaults.\n\n\
[general]\nresize_delta = 20\n\n[layout]\ndefault = \"bsp\"\n";
    d.replace_text(migrated).unwrap();
    assert!(d.undo(), "the import is one undo step");
    assert_eq!(value::normalized(d.user()), value::normalized(&toml::from_str(COMMENTED).unwrap()));
    let out = d.render().unwrap();
    let lost: Vec<&str> = COMMENTED.lines().filter(|l| l.contains('#') && !out.contains(*l)).collect();
    assert!(
        lost.is_empty() && !d.is_dirty(),
        "after Undo the editor would save (dirty = {}) a file without the user's comments {lost:?}:\n{out}",
        d.is_dirty()
    );
}

/// The same for text applied in the TOML editor: the user deletes a comment block by mistake,
/// applies, and presses Undo. The value change is undone and the deleted comment comes back.
#[test]
fn undo_after_apply_text_brings_back_the_text() {
    let mut d = doc(COMMENTED);
    let mut raw = RawText::default();
    raw.sync(&d);
    let typed = raw.text().replace("# bigger steps for my 4k screen\n", "").replace("80", "90");
    raw.type_text(&typed);
    raw.apply(&mut d).unwrap();
    assert!(d.undo());
    assert_eq!(d.user_value(&p("general.resize_delta")), Some(&Value::Integer(80)), "the value is undone");
    let out = d.render().unwrap();
    assert!(
        out.contains("# bigger steps for my 4k screen"),
        "Undo restored the value but not the deleted comment; saving writes:\n{out}"
    );
    // The text editor shows the restored text again.
    raw.sync(&d);
    assert_eq!(raw.text(), COMMENTED);
}

// =============================================================================================
// P6-N11: text applied while a save is in flight (separate file thread).
// =============================================================================================

/// The UI keeps the pages editable while the file thread saves. Text applied on the Advanced
/// page meanwhile is kept when the save completes: it is in the editor and unsaved.
#[test]
fn text_applied_while_saving_stays_when_the_save_completes() {
    let mut d = doc(COMMENTED);
    let mut raw = RawText::default();
    d.set(&p("general.resize_delta"), Value::Integer(81)).unwrap();
    raw.sync(&d);
    // Ctrl+S: the UI sends Job::Save with this text and sets `saving`.
    let SavePlan::Write(sent) = plan_save(&mut d, &mut raw, PendingText::Include) else { panic!("nothing to save") };
    // While the file thread writes: the user adds a note in the TOML editor and applies it.
    raw.type_text(&format!("{}# NOTE: keep resize_delta in sync with the bar height\n", raw.text()));
    raw.apply(&mut d).unwrap();
    // Event::Saved arrives: App::saved -> Document::saved(text, disk).
    d.saved(&sent, disk(&sent));
    raw.sync(&d);
    let out = d.render().unwrap();
    assert!(
        out.contains("# NOTE") && d.is_dirty(),
        "the applied note must stay in the editor, unsaved (dirty = {}):\n{out}",
        d.is_dirty()
    );
    // The next save writes it.
    let SavePlan::Write(next) = plan_save(&mut d, &mut raw, PendingText::Include) else { panic!("nothing to save") };
    assert!(next.contains("# NOTE") && next.contains("resize_delta = 81"), "{next}");
}

// =============================================================================================
// P6-N12: three-way merge.
// =============================================================================================

/// The other program turned a per-application binding into a plain one; the user had added an
/// application entry. The merge lists the path as "changed both here and in the file (your
/// value was kept)", and the user's value is really in the merged values (with the user's whole
/// binding, which is listed too).
#[test]
fn merge_keeps_the_value_it_reports_as_kept() {
    let loaded = "[hotkeys.bindings.\"alt+h\"]\ndefault = \"focus left\"\napps = { \"a.exe\" = \"pass\" }\n";
    let mut d = doc(loaded);
    let mine = p("hotkeys.bindings.\"alt+h\".apps.\"b.exe\"");
    d.set(&mine, Value::String("pass".into())).unwrap();
    let theirs = "[hotkeys.bindings]\n\"alt+h\" = \"close\"\n";
    let conflicts = d.rebase(disk(theirs)).unwrap();
    assert!(conflicts.contains(&mine), "{conflicts:?}");
    assert!(conflicts.contains(&p("hotkeys.bindings.\"alt+h\"")), "{conflicts:?}");
    assert_eq!(
        d.user_value(&mine).and_then(Value::as_str),
        Some("pass"),
        "reported as kept, but the merged values are {:?}",
        d.user().get("hotkeys")
    );
}

/// A merge with non-conflicting changes on both sides keeps both, also in arrays of tables
/// whose other elements the other program did not touch; comments of the new file stay.
#[test]
fn merge_keeps_both_sides() {
    let mut d = doc(COMMENTED);
    d.set(&p("general.focus_follows_mouse"), Value::Boolean(true)).unwrap();
    let theirs =
        COMMENTED.replace("default = \"columns\"", "default = \"rows\"") + "\n# their bar\n[bar]\nheight = 30\n";
    let conflicts = d.rebase(disk(&theirs)).unwrap();
    assert!(conflicts.is_empty(), "{conflicts:?}");
    let out = d.render().unwrap();
    assert!(out.contains("focus_follows_mouse = true") && out.contains("default = \"rows\""), "{out}");
    assert!(out.contains("# their bar") && out.contains("# I like columns"), "{out}");
}

// =============================================================================================
// P6-N15: `nan`.
// =============================================================================================

/// `nan` is a valid TOML float, and wallpaper parameters accept any number. A file with such a
/// value loads in the daemon; the settings app can save it (the result is verified with a
/// comparison in which `nan` equals itself), and the reformatted fallback works too.
#[test]
fn a_nan_parameter_does_not_block_saving() {
    let text = "[wallpaper.params.aurora]\nspeed = nan\n\n[general]\nresize_delta = 30\n";
    let dir = tmpdir("nan");
    let sources = Sources { machine_defaults: None, user: dir.join("tessera.toml"), policy: None };
    let loaded = tessera_config::load_from_str(&sources, text, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(loaded.is_ok(), "precondition: the daemon loads the file: {loaded:?}");
    let mut d = doc(text);
    let mut raw = RawText::default();
    raw.sync(&d);
    assert!(!d.is_dirty(), "an unchanged file with nan is not dirty");
    assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::Unchanged);
    d.set(&p("general.resize_delta"), Value::Integer(31)).unwrap();
    let plan = plan_save(&mut d, &mut raw, PendingText::Include);
    let fallback = d.render_reformatted();
    assert!(
        matches!(&plan, SavePlan::Write(t) if t.contains("speed = nan") && t.contains("resize_delta = 31")),
        "{plan:?}"
    );
    assert!(fallback.is_ok(), "{fallback:?}");
}
