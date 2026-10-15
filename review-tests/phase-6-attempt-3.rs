//! Tests of the third review of phase 6 (`docs/reviews/phase-6-attempt-3.md`).
//!
//! Run them as an integration test of the settings crate:
//!
//! ```text
//! cp review-tests/phase-6-attempt-3.rs crates/settings/tests/review_p6a3.rs
//! cargo test -p tessera-settings --test review_p6a3
//! rm crates/settings/tests/review_p6a3.rs
//! ```
//!
//! `ok_*` tests check the fixes and risky paths around them and pass. `bug_*` tests describe the
//! behaviour the review expects and fail while the finding they name is open.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines, clippy::cast_possible_truncation)]

use std::sync::Arc;

use tessera_config::{LoadOptions, Sources};
use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::document::Document;
use tessera_settings::keypath::KeyPath;
use tessera_settings::line_endings;
use tessera_settings::schema::Schema;
use tessera_settings::storage::{self, DiskState, Fingerprint};
use tessera_settings::validation::Severity;
use tessera_settings::value;
use tessera_settings::worker::{Job, ReadReason, Worker};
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

fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tessera-settings-p6a3-{}-{name}", std::process::id()));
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

/// What the review compares: the text that would be saved, the edited values and the working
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
// P6-M7, P6-N11, P6-N17: undo and redo as a model.
// =============================================================================================

/// Random sessions of value edits, "Apply text" (also typed with plain line breaks), imports,
/// saves (also with text applied while the file is written), reloads, external changes with
/// automatic reload or merge, and undo/redo. Checked against a model of the history:
///
/// * every operation that records a step is taken back by exactly one Undo and redone by one
///   Redo (text, values and working text);
/// * Undo and Redo walk the recorded states in order, across saves and reloads;
/// * a document that is not dirty would save exactly the file's text;
/// * in a file with CRLF line endings only, no line ever gets a bare LF;
/// * undoing everything brings back the original text.
#[test]
fn ok_random_undo_redo_sessions_follow_the_model() {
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
        let mut auto_reloaded = false;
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
                    records = if was_dirty { Some(false) } else { None };
                    if !was_dirty {
                        redo_model.clear();
                    }
                }
                7 => {
                    // Another program changes the file: reloaded automatically when nothing is
                    // unsaved, otherwise merged from the banner.
                    // (written with the file's line endings, so that the CRLF check stays ours)
                    let nl = if crlf_only { "\r\n" } else { "\n" };
                    let other = disk_text.replacen("[layout]", &format!("# theirs {round}-{n}{nl}[layout]"), 1);
                    if was_dirty {
                        d.rebase(disk(&other)).unwrap();
                        records = Some(false);
                    } else {
                        d.reload(disk(&other));
                        auto_reloaded = true;
                        redo_model.clear();
                        records = None;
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
        // An automatic reload records no step (see the bug_ test below): then the oldest state
        // is not the original.
        if !auto_reloaded {
            assert_eq!(state(&d).render, first.render, "round {round}: undoing everything");
        }
        if disk_text == original {
            assert!(!d.is_dirty());
        }
    }
    assert!(steps_checked > 2000, "{steps_checked}");
}

/// Text the user applied, an undo and a redo while the file is written: when the save returns
/// to the text that is being saved, it is saved; the redo brings the applied text back.
#[test]
fn ok_undo_and_redo_while_saving() {
    let original = join(&LINES.iter().map(|l| ((*l).to_owned(), true)).collect::<Vec<_>>());
    let mut d = doc(&original);
    d.set(&p("general.resize_delta"), Value::Integer(7)).unwrap();
    let sent = d.render().unwrap();
    d.begin_save();
    d.replace_text(&format!("{}# applied while saving\n", line_endings::to_lf(&sent))).unwrap();
    assert!(d.undo());
    d.saved(&sent, disk(&sent));
    assert!(!d.is_dirty(), "the state that was saved is the current one");
    assert_eq!(d.base_text(), sent);
    assert!(d.redo());
    assert!(d.is_dirty());
    assert!(d.render().unwrap().ends_with("# applied while saving\r\n"));
}

// =============================================================================================
// P6-N14: the text editor and line endings.
// =============================================================================================

/// Random files with CRLF, LF or mixed endings: the text editor shows plain line breaks, and
/// applying it (unchanged, or with lines typed, changed or deleted) gives every unchanged line
/// its own ending and every new or changed line the most common one.
#[test]
fn ok_random_text_editor_edits_keep_the_line_endings() {
    let mut rnd = Rnd(0xA076_1D64_78BD_642F);
    for round in 0..500 {
        let lines: Vec<(String, bool)> = LINES.iter().map(|l| ((*l).to_owned(), rnd.below(3) != 0)).collect();
        let original = join(&lines);
        let majority = line_endings::mostly_crlf(&original);
        let mut d = doc(&original);
        let shown = line_endings::to_lf(&d.render().unwrap());
        assert!(!shown.contains('\r'));
        // Applying the unchanged text changes nothing.
        d.replace_text(&shown).unwrap();
        assert_eq!(d.history(), (false, false), "round {round}");
        assert!(!d.is_dirty());
        // Edits: typed comment lines, a changed value, a deleted comment.
        let mut expected: Vec<(String, bool)> = lines.clone();
        for k in 0..rnd.below(3) + 1 {
            match rnd.below(3) {
                0 => {
                    let at = rnd.below(expected.len() + 1);
                    expected.insert(at, (format!("# typed {k}"), majority));
                }
                1 => {
                    if let Some(e) = expected.iter_mut().find(|(l, _)| l.starts_with("resize_delta")) {
                        *e = (format!("resize_delta = {}   # px", 81 + k), majority);
                    }
                }
                _ => {
                    if let Some(i) = expected.iter().position(|(l, _)| l.starts_with("# chat")) {
                        expected.remove(i);
                    }
                }
            }
        }
        let typed: String = expected.iter().map(|(l, _)| format!("{l}\n")).collect();
        d.replace_text(&typed).unwrap();
        assert_eq!(d.render().unwrap(), join(&expected), "round {round}\noriginal {original:?}");
    }
}

// =============================================================================================
// P6-N17: undo after an automatic reload.
// =============================================================================================

/// Another program changes the file while nothing is unsaved: the settings reload it
/// automatically (`ReadReason::Changed` → `Document::reload`). The first Ctrl+Z should take back
/// one change; it takes back the user's last edit *and* the other program's change in one step
/// (the undo step holds the text from before the save). Saving then writes the old file over the
/// other program's version without a conflict.
#[test]
fn bug_undo_after_an_automatic_reload_also_reverts_the_other_programs_change() {
    let original = join(&LINES.iter().map(|l| ((*l).to_owned(), false)).collect::<Vec<_>>());
    let mut d = doc(&original);
    d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
    let saved = d.render().unwrap();
    d.begin_save();
    d.saved(&saved, disk(&saved));
    // Another program sets the layout and adds a note.
    let theirs = saved.replace("\"columns\"", "\"bsp\"").replace("# chat apps\n", "# chat apps (added by a script)\n");
    d.reload(disk(&theirs));
    assert!(!d.is_dirty());
    assert!(d.undo());
    let after = d.render().unwrap();
    assert!(
        after.contains("\"bsp\"") && after.contains("added by a script"),
        "one Undo also reverted the other program's change:\n{after}"
    );
}

// =============================================================================================
// P6-N13: empty tables of the policy like the loader.
// =============================================================================================

fn machine(name: &str, policy: &str) -> (Layers, Sources) {
    let dir = tmpdir(name);
    let pol = dir.join("policy.toml");
    std::fs::write(&pol, policy).unwrap();
    let layers = adapter::layers_from(None, Some(pol.clone()), &LoadOptions::unverified());
    (layers, Sources { machine_defaults: None, user: dir.join("tessera.toml"), policy: Some(pol) })
}

fn normalize(t: &Table) -> Table {
    let config: tessera_config::Config = t.clone().try_into().unwrap();
    Table::try_from(&config).unwrap()
}

/// Empty tables of the policy in more places than the team's random test (sections, the
/// binding tables, modes, wallpaper parameters, custom layouts), with user files that set
/// values there: the effective configuration and the errors match the loader.
#[test]
fn ok_empty_tables_of_the_policy_like_the_loader() {
    let policies = [
        "[bar]\n",
        "[rgb]\n",
        "[hotkeys.bindings]\n",
        "[hotkeys.modes]\n",
        "[wallpaper.params]\n",
        "[wallpaper.params.aurora]\n",
        "[layouts]\n",
        "[border]\n[stackbar]\n",
        "[hotkeys.bindings.\"alt+j\"]\n",
    ];
    let users = [
        "",
        "[bar]\nheight = 40\n",
        "[hotkeys.bindings]\n\"alt+h\" = \"close\"\n\"Alt + J\" = \"focus down\"\n",
        "[wallpaper.params.aurora]\nspeed = 2.0\n",
        "[border]\nwidth = 3\n",
    ];
    let mut compared = 0;
    for (i, policy) in policies.iter().enumerate() {
        for (j, user) in users.iter().enumerate() {
            let (layers, sources) = machine(&format!("empty-{i}-{j}"), policy);
            assert_eq!(layers.error, None, "{policy}");
            let mut d = Document::open(disk(user), schema(), Arc::new(layers));
            d.refresh();
            let errors: Vec<String> = d
                .problems()
                .all()
                .iter()
                .filter(|x| x.severity == Severity::Error)
                .map(ToString::to_string)
                .collect();
            let loaded = tessera_config::load_from_str(&sources, user, &LoadOptions::unverified());
            let _ = std::fs::remove_dir_all(sources.user.parent().unwrap());
            match loaded {
                Ok(l) => {
                    assert!(errors.is_empty(), "false errors {errors:?}\n--p\n{policy}--u\n{user}");
                    assert_eq!(
                        normalize(d.effective()),
                        Table::try_from(&l.config).unwrap(),
                        "effective differs\n--p\n{policy}--u\n{user}"
                    );
                    compared += 1;
                }
                Err(e) => assert!(!errors.is_empty(), "the loader refuses ({e}), the settings do not"),
            }
        }
    }
    assert!(compared >= 30, "{compared}");
}

// =============================================================================================
// P6-N12: merge.
// =============================================================================================

/// Their version turned a section that holds my changed value into another kind of value two
/// levels up: my whole table is kept and listed, the rest of their version stays.
#[test]
fn ok_merge_keeps_my_table_two_levels_up() {
    let loaded = "[wallpaper.params.aurora]\nspeed = 1.0\nglow = 2.0\n\n[general]\nresize_delta = 30\n";
    let mut d = doc(loaded);
    d.set(&p("wallpaper.params.aurora.speed"), Value::Float(3.0)).unwrap();
    let theirs = "[wallpaper]\nparams = [1, 2]\n\n[general]\nresize_delta = 31\n";
    let conflicts = d.rebase(disk(theirs)).unwrap();
    assert!(conflicts.contains(&p("wallpaper.params")), "{conflicts:?}");
    assert_eq!(d.user_value(&p("wallpaper.params.aurora.speed")), Some(&Value::Float(3.0)));
    assert_eq!(d.user_value(&p("wallpaper.params.aurora.glow")), Some(&Value::Float(2.0)));
    assert_eq!(d.user_value(&p("general.resize_delta")), Some(&Value::Integer(31)));
    let out = d.render().unwrap();
    assert!(toml::from_str::<Table>(&out).is_ok(), "{out}");
    // Undo brings back the state before the merge.
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), loaded.replace("speed = 1.0", "speed = 3.0"));
}

// =============================================================================================
// P6-N15: special floats.
// =============================================================================================

/// `nan` equals itself, but other changes of special floats are still changes.
#[test]
fn ok_special_floats_are_compared_like_values() {
    let text = "[wallpaper.params.aurora]\nspeed = inf\nlist = [nan, 1.0]\n";
    let mut d = doc(text);
    assert!(!d.is_dirty());
    d.set(&p("wallpaper.params.aurora.speed"), Value::Float(f64::NEG_INFINITY)).unwrap();
    assert!(d.is_dirty());
    assert!(d.render().unwrap().contains("speed = -inf"));
    d.set(&p("wallpaper.params.aurora.speed"), Value::Float(f64::INFINITY)).unwrap();
    assert!(!d.is_dirty());
    d.set(&p("wallpaper.params.aurora.list"), Value::Array(vec![Value::Float(f64::NAN), Value::Float(2.0)])).unwrap();
    assert!(d.is_dirty());
    assert!(d.render().unwrap().contains("list = [nan, 2.0]"));
}

// =============================================================================================
// The dirty check compares the working text with the file: encodings must not make a saved
// file look unsaved.
// =============================================================================================

#[test]
fn ok_saved_files_with_a_byte_order_mark_or_utf16_are_not_dirty() {
    let dir = tmpdir("bom");
    let path = dir.join("tessera.toml");
    let text = "[general]\r\nresize_delta = 30\r\n";
    let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    let utf8bom: Vec<u8> = "\u{feff}".bytes().chain(text.bytes()).collect();
    for bytes in [utf16, utf8bom] {
        std::fs::write(&path, &bytes).unwrap();
        let loaded = storage::read(&path).unwrap();
        assert!(loaded.bom);
        let mut d = Document::open(loaded, schema(), Arc::new(Layers::builtin_only()));
        assert!(!d.is_dirty());
        d.set(&p("general.resize_delta"), Value::Integer(31)).unwrap();
        let out = d.render().unwrap();
        d.begin_save();
        let written = storage::save(&path, &out, d.disk().bom, &d.disk().fingerprint).unwrap();
        d.saved(&out, written);
        assert!(!d.is_dirty(), "a saved file counts as unsaved");
        let reread = storage::read(&path).unwrap();
        assert_eq!(reread.text, out);
        assert!(std::fs::read(&path).unwrap().starts_with("\u{feff}".as_bytes()));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// =============================================================================================
// P6-N18: finishing the worker.
// =============================================================================================

/// `finish` (on exit) and the drop after it: the save sent before is written, a job sent after
/// it is not done and nothing panics or hangs.
#[test]
fn ok_worker_finish_then_drop() {
    let dir = tmpdir("finish");
    let path = dir.join("tessera.toml");
    let text = format!("[general]\nresize_delta = 30\n{}", "# padding\n".repeat(50_000));
    let mut worker = Worker::start(&path, Arc::new(|| {}));
    worker.send(Job::Save { path: path.clone(), text: text.clone(), bom: false, expected: Fingerprint::missing() });
    worker.finish();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    worker.send(Job::Read { path: path.clone(), reason: ReadReason::Reload });
    worker.finish();
    drop(worker);
    let _ = std::fs::remove_dir_all(&dir);
}
