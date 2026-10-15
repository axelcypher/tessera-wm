//! Regression tests for the findings of the third review of phase 6
//! (`docs/reviews/phase-6-attempt-3.md`), including the reviewer's model of the undo history
//! (`review-tests/phase-6-attempt-3.rs`), which now expects an automatic reload to be an undo
//! step like every other operation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines, clippy::cast_possible_truncation)]

use std::path::PathBuf;
use std::sync::Arc;

use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::document::Document;
use tessera_settings::keypath::KeyPath;
use tessera_settings::line_endings;
use tessera_settings::schema::Schema;
use tessera_settings::storage::{self, DiskState, Fingerprint, StorageError};
use tessera_settings::value;
use toml::{Table, Value};

fn p(s: &str) -> KeyPath {
    KeyPath::parse(s)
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

fn doc(text: &str) -> Document {
    Document::open(disk(text), schema(), Arc::new(Layers::builtin_only()))
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tessera-settings-p6r3-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A small deterministic random generator (xorshift).
struct Rnd(u64);

impl Rnd {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// The lines of a hand-written file (content only; the endings are chosen per test).
const LINES: &[&str] = &[
    "# My Tessera setup (hand written, keep these notes!)",
    "[general]",
    "# bigger steps for my 4k screen",
    "resize_delta = 80   # px",
    "",
    "[layout]",
    "default = \"columns\"   # I like columns",
    "",
    "# chat apps",
    "[[rules]]",
    "exe = \"Discord.exe\"",
    "workspace = \"2\"",
];

fn join(lines: &[(String, bool)]) -> String {
    lines.iter().map(|(l, crlf)| format!("{l}{}", if *crlf { "\r\n" } else { "\n" })).collect()
}

fn lf_file() -> String {
    join(&LINES.iter().map(|l| ((*l).to_owned(), false)).collect::<Vec<_>>())
}

/// What the model compares: the text that would be saved, the edited values and the working
/// text.
#[derive(Debug, Clone, PartialEq)]
struct State {
    render: String,
    user: Table,
    base: String,
}

fn state(d: &Document) -> State {
    State { render: d.render().unwrap(), user: value::normalized(d.user()), base: d.base_text().to_owned() }
}

// =============================================================================================
// P6-N20: undo after an automatic reload.
// =============================================================================================

/// Another program changes the file while nothing is unsaved, and the settings reload it. The
/// first Undo takes back only that reload (the user's own last change stays), the second one the
/// user's change.
#[test]
fn undo_after_an_automatic_reload_takes_back_only_the_reload() {
    let mut d = doc(&lf_file());
    d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
    let saved = d.render().unwrap();
    d.begin_save();
    d.saved(&saved, disk(&saved));
    let theirs = saved.replace("\"columns\"", "\"bsp\"").replace("# chat apps\n", "# chat apps (added by a script)\n");
    d.reload(disk(&theirs));
    assert!(!d.is_dirty());
    assert!(d.undo(), "the reload is an undo step");
    assert_eq!(d.render().unwrap(), saved, "back to the saved version, with the user's change");
    assert!(d.is_dirty(), "unsaved against the file of the other program");
    assert!(d.undo());
    assert_eq!(d.user_value(&p("general.resize_delta")), Some(&Value::Integer(80)));
    assert!(d.redo() && d.redo());
    assert_eq!(d.render().unwrap(), theirs);
    assert!(!d.is_dirty());
}

/// Saving a version from before the reload of another program's version is a conflict (like
/// any change of the file by another program), so the other version is never overwritten
/// without asking. Undo across the user's own saves is not a conflict.
#[test]
fn saving_a_version_from_before_an_automatic_reload_is_a_conflict() {
    let dir = tmpdir("n20");
    let path = dir.join("tessera.toml");
    std::fs::write(&path, lf_file()).unwrap();
    let mut d = Document::open(storage::read(&path).unwrap(), schema(), Arc::new(Layers::builtin_only()));
    let save = |d: &mut Document| {
        let text = d.render().unwrap();
        d.begin_save();
        let result = storage::save(&path, &text, false, &d.edited_against());
        if let Ok(new) = &result {
            d.saved(&text, new.clone());
        }
        result
    };
    // Undo across the user's own save, then save: no conflict.
    d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
    save(&mut d).unwrap();
    d.end_edit();
    d.set(&p("general.resize_delta"), Value::Integer(6)).unwrap();
    save(&mut d).unwrap();
    assert!(d.undo());
    save(&mut d).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("resize_delta = 5"));
    // Another program changes the file; the settings reload it.
    let theirs = std::fs::read_to_string(&path).unwrap().replace("\"columns\"", "\"bsp\"");
    std::fs::write(&path, &theirs).unwrap();
    d.reload(storage::read(&path).unwrap());
    assert_eq!(d.edited_against(), d.disk().fingerprint);
    // Undo goes back to the version before; saving it asks (conflict) and writes nothing.
    assert!(d.undo());
    assert_ne!(d.edited_against(), d.disk().fingerprint);
    let Err(StorageError::Conflict(current)) = save(&mut d) else { panic!("saving must be a conflict") };
    assert_eq!(current.text, theirs);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs, "the other version is kept");
    // Merging (the conflict dialog) compares with the version from before the reload: their
    // change stays (nothing of the user's is newer), and saving keeps it.
    d.rebase(*current).unwrap();
    save(&mut d).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs, "the merge keeps their change");
    // Redo after a reload, without undoing past it: saving is no conflict.
    let mut d = Document::open(storage::read(&path).unwrap(), schema(), Arc::new(Layers::builtin_only()));
    std::fs::write(&path, lf_file()).unwrap();
    d.reload(storage::read(&path).unwrap());
    d.set(&p("general.resize_delta"), Value::Integer(9)).unwrap();
    assert!(d.undo() && d.redo());
    save(&mut d).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The reviewer's model of the undo history (`ok_random_undo_redo_sessions_follow_the_model`),
/// with an automatic reload as an undo step like every other operation: random sessions of
/// value edits, "Apply text", imports, saves (also with text applied while the file is written),
/// reloads, external changes with automatic reload or merge, and undo/redo.
///
/// * every operation that records a step is taken back by exactly one Undo and redone by one
///   Redo (text, values and working text);
/// * Undo and Redo walk the recorded states in order, across saves and reloads;
/// * a document that is not dirty would save exactly the file's text;
/// * in a file with CRLF line endings only, no line ever gets a bare LF;
/// * undoing everything brings back the original text.
#[test]
fn random_undo_redo_sessions_follow_the_model() {
    let mut rnd = Rnd(0x9E37_79B9_7F4A_7C15);
    let mut steps_checked = 0;
    for round in 0..120 {
        // Line endings: LF, CRLF or mixed.
        let kind = round % 3;
        let original = join(
            &LINES.iter().map(|l| ((*l).to_owned(), kind == 1 || (kind == 2 && rnd.below(2) == 0))).collect::<Vec<_>>(),
        );
        let crlf_only = kind == 1;
        let mut d = doc(&original);
        let mut disk_text = original.clone();
        let mut undo_model: Vec<State> = Vec::new();
        let mut redo_model: Vec<State> = Vec::new();
        let first = state(&d);
        for n in 0..60 {
            let before = state(&d);
            let was_dirty = d.is_dirty();
            // Some(true): the operation records a step if it changed the state; Some(false): it
            // always records one; None: it records none.
            let records: Option<bool>;
            match rnd.below(11) {
                0 => {
                    d.set(&p("general.resize_delta"), Value::Integer(rnd.below(50) as i64)).unwrap();
                    d.end_edit();
                    records = Some(true);
                }
                1 => {
                    let v = ["columns", "rows", "bsp"][rnd.below(3)];
                    d.set(&p("layout.default"), Value::String(v.into())).unwrap();
                    d.end_edit();
                    records = Some(true);
                }
                2 => {
                    // "Apply text": a comment line is removed or added in the editor.
                    let text = line_endings::to_lf(&before.render);
                    let mut lines: Vec<&str> = text.lines().collect();
                    let comments: Vec<usize> =
                        lines.iter().enumerate().filter(|(_, l)| l.starts_with('#')).map(|(i, _)| i).collect();
                    let note = format!("# note {round}-{n}");
                    if !comments.is_empty() && rnd.below(2) == 0 {
                        lines.remove(comments[rnd.below(comments.len())]);
                    } else {
                        lines.insert(rnd.below(lines.len() + 1), &note);
                    }
                    d.replace_text(&(lines.join("\n") + "\n")).unwrap();
                    records = Some(true);
                }
                3 => {
                    // An import: a different file (always LF).
                    let text = format!("# imported {round}-{n}\n[general]\nresize_delta = {}\n", rnd.below(9));
                    d.replace_text(&text).unwrap();
                    records = Some(true);
                }
                4 => {
                    let text = d.render().unwrap();
                    d.begin_save();
                    d.saved(&text, disk(&text));
                    disk_text = text;
                    records = None;
                }
                5 => {
                    // Text applied while the file is written stays, unsaved.
                    let sent = d.render().unwrap();
                    d.begin_save();
                    let applied = format!("{}# during {round}-{n}\n", line_endings::to_lf(&sent));
                    d.replace_text(&applied).unwrap();
                    // That is the recorded step; the save result itself records none.
                    let after_replace = state(&d);
                    assert_ne!(after_replace, before);
                    redo_model.clear();
                    undo_model.push(before.clone());
                    d.saved(&sent, disk(&sent));
                    disk_text = sent;
                    assert_eq!(state(&d), after_replace, "round {round}: the applied text was dropped");
                    assert!(d.is_dirty());
                    records = None;
                }
                6 => {
                    // Discard changes / Reload from disk.
                    d.reload(disk(&disk_text));
                    records = Some(true);
                    if !was_dirty {
                        assert_eq!(state(&d), before, "round {round}: reloading the same file changes nothing");
                    }
                }
                7 => {
                    // Another program changes the file: reloaded automatically when nothing is
                    // unsaved, otherwise merged from the notice.
                    // (written with the file's line endings, so that the CRLF check stays ours)
                    let nl = if crlf_only { "\r\n" } else { "\n" };
                    let other = disk_text.replacen("[layout]", &format!("# theirs {round}-{n}{nl}[layout]"), 1);
                    if was_dirty {
                        d.rebase(disk(&other)).unwrap();
                        records = Some(false);
                    } else {
                        d.reload(disk(&other));
                        records = Some(true);
                    }
                    disk_text = other;
                }
                8 | 9 => {
                    let now = state(&d);
                    match undo_model.pop() {
                        Some(expected) => {
                            assert!(d.undo(), "round {round}: undo refused");
                            assert_eq!(state(&d), expected, "round {round} op {n}: undo");
                            redo_model.push(now);
                        }
                        None => assert!(!d.undo(), "round {round}: undo without a recorded step"),
                    }
                    records = None;
                }
                _ => {
                    let now = state(&d);
                    match redo_model.pop() {
                        Some(expected) => {
                            assert!(d.redo(), "round {round}: redo refused");
                            assert_eq!(state(&d), expected, "round {round} op {n}: redo");
                            undo_model.push(now);
                        }
                        None => assert!(!d.redo(), "round {round}: redo without a recorded step"),
                    }
                    records = None;
                }
            }
            let after = state(&d);
            if let Some(only_if_changed) = records
                && (!only_if_changed || after != before)
            {
                // One Undo takes it back, one Redo brings it again.
                assert!(d.undo());
                assert_eq!(state(&d), before, "round {round} op {n}: undo of the operation");
                assert!(d.redo());
                assert_eq!(state(&d), after, "round {round} op {n}: redo of the operation");
                undo_model.push(before);
                redo_model.clear();
                steps_checked += 1;
            }
            if !d.is_dirty() {
                assert_eq!(after.render, disk_text, "round {round} op {n}: not dirty but saving would change the file");
            }
            if crlf_only {
                let bare = after.render.match_indices('\n').any(|(i, _)| i == 0 || &after.render[i - 1..i] != "\r");
                assert!(!bare, "round {round} op {n}: a bare LF in a CRLF file:\n{:?}", after.render);
            }
        }
        let recorded = undo_model.len();
        let mut undone = 0;
        while let Some(expected) = undo_model.pop() {
            assert!(d.undo(), "round {round}: undo {undone} of {recorded} refused");
            assert_eq!(state(&d), expected, "round {round}: undo {undone} of {recorded}");
            undone += 1;
        }
        assert!(!d.undo(), "round {round}: more undo steps than recorded ({recorded})");
        assert_eq!(state(&d).render, first.render, "round {round}: undoing everything");
        if disk_text == original {
            assert!(!d.is_dirty());
        }
    }
    assert!(steps_checked > 2000, "{steps_checked}");
}
