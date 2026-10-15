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

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tessera_config::{LoadOptions, Sources};
use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::document::{Document, EditError};
use tessera_settings::keypath::{KeyPath, Seg};
use tessera_settings::raw_text::{PendingText, RawText, SavePlan, plan_save};
use tessera_settings::schema::Schema;
use tessera_settings::storage::{self, DiskState, Fingerprint, StorageError};
use tessera_settings::validation::Severity;
use tessera_settings::value;
use toml::{Table, Value};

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

fn errors(doc: &mut Document) -> Vec<String> {
    doc.refresh();
    doc.problems().all().iter().filter(|x| x.severity == Severity::Error).map(ToString::to_string).collect()
}

/// Machine files in a temporary directory: the layers as the settings app sees them and the
/// sources as the daemon's loader sees them.
fn machine(name: &str, defaults: Option<&str>, policy: Option<&str>) -> (Layers, Sources) {
    let dir = tmpdir(name);
    let write = |file: &str, text: Option<&str>| {
        text.map(|t| {
            let f = dir.join(file);
            std::fs::write(&f, t).unwrap();
            f
        })
    };
    let d = write("defaults.toml", defaults);
    let pol = write("policy.toml", policy);
    let layers = adapter::layers_from(d.clone(), pol.clone(), &LoadOptions::unverified());
    (layers, Sources { machine_defaults: d, user: dir.join("tessera.toml"), policy: pol })
}

/// A value tree as the configuration types write it (all defaults filled in), to compare the
/// editor's effective configuration with the loader's.
fn normalize(t: &Table) -> Table {
    let config: tessera_config::Config = t.clone().try_into().unwrap();
    Table::try_from(&config).unwrap()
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
// P6-N13: the policy is merged like the loader merges it; differential tests.
// =============================================================================================

/// A policy that neutralises a hotkey with an empty per-application table
/// (`[hotkeys.bindings."alt+h"]` with `apps = {}`): the loader merges the empty binding over
/// the user's binding, and the settings show the binding the daemon uses (locked).
#[test]
fn empty_binding_table_of_the_policy_is_shown() {
    let user = "[hotkeys.bindings]\n\"alt+h\" = \"close\"\n";
    let (layers, sources) = machine("empty-binding", None, Some("[hotkeys.bindings.\"alt+h\"]\napps = {}\n"));
    let loaded = tessera_config::load_from_str(&sources, user, &LoadOptions::unverified()).unwrap();
    let daemon = Table::try_from(&loaded.config).unwrap();
    assert!(daemon["hotkeys"]["bindings"]["alt+h"].is_table(), "precondition: the daemon uses the policy's table");
    let mut d = doc_with(user, layers);
    let _ = std::fs::remove_dir_all(sources.user.parent().unwrap());
    assert_eq!(
        normalize(d.effective())["hotkeys"]["bindings"].get("alt+h"),
        daemon["hotkeys"]["bindings"].get("alt+h"),
        "the settings show a binding the daemon does not use"
    );
    assert!(matches!(
        d.set(&p("hotkeys.bindings.\"alt+h\""), Value::String("retile".into())),
        Err(EditError::Locked(_))
    ));
}

/// An empty table of the policy that is not a binding sets no locked value, but the loader's
/// merge creates its key (here the parameters of a wallpaper); the editor's effective
/// configuration is the loader's.
#[test]
fn empty_table_of_the_policy_is_merged_like_the_loader() {
    let user = "[general]\nresize_delta = 30\n\n[wallpaper.params.aurora]\nspeed = 2.0\n";
    for policy in ["[wallpaper.params.aurora]\n", "[wallpaper.params.plasma]\n", "[general]\n[unknown_section]\n"] {
        let (layers, sources) = machine("empty-table", None, Some(policy));
        assert_eq!(layers.error, None);
        let loaded = tessera_config::load_from_str(&sources, user, &LoadOptions::unverified()).unwrap();
        let d = doc_with(user, layers);
        let _ = std::fs::remove_dir_all(sources.user.parent().unwrap());
        assert_eq!(normalize(d.effective()), Table::try_from(&loaded.config).unwrap(), "{policy}");
    }
}

/// Every ```toml example of the documentation that the loader accepts as a user file: the
/// settings app shows the loader's effective configuration and reports no error (an error would
/// block saving a file the daemon accepts), and a save without edits writes nothing.
#[test]
fn documentation_examples_like_the_loader() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    let dir = tmpdir("docs");
    let sources = Sources { machine_defaults: None, user: dir.join("tessera.toml"), policy: None };
    let mut compared = 0;
    let mut failures = Vec::new();
    for entry in std::fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let md = std::fs::read_to_string(&path).unwrap();
        for (n, block) in md.split("```toml").skip(1).enumerate() {
            let Some(block) = block.split("```").next() else { continue };
            let Ok(loaded) = tessera_config::load_from_str(&sources, block, &LoadOptions::unverified()) else {
                continue;
            };
            let mut d = doc(block);
            let found = errors(&mut d);
            let name = format!("{}#{n}", path.file_name().unwrap().to_string_lossy());
            if !found.is_empty() {
                failures.push(format!("{name}: the loader accepts it, the settings report {found:?}"));
                continue;
            }
            if normalize(d.effective()) != Table::try_from(&loaded.config).unwrap() {
                failures.push(format!("{name}: the effective configuration differs"));
            }
            let mut raw = RawText::default();
            raw.sync(&d);
            assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::Unchanged, "{name}");
            compared += 1;
        }
    }
    let mut d = doc(adapter::default_template());
    if !errors(&mut d).is_empty() {
        failures.push("the default template has errors".into());
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(compared > 20, "{compared}");
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Random combinations of machine defaults, user files and policies built from fragments
/// (hotkeys in several spellings, per-application bindings, modes, locks, appended arrays and
/// empty tables): effective configuration and errors like the loader, and every key the loader
/// reports as locked is read-only in the editor.
#[test]
fn random_layers_like_the_loader() {
    let defaults: &[&str] = &[
        "",
        "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n",
        "[hotkeys.bindings.\"ctrl+alt+q\"]\ndefault = \"close\"\napps = { \"code.exe\" = \"pass\" }\n",
        "[general]\nresize_delta = 12\n",
        "[[rules]]\nexe = \"m.exe\"\naction = \"float\"\n",
        "[hotkeys.modes.resize]\nenter = \"alt+r\"\nexit = [\"escape\"]\n[hotkeys.modes.resize.bindings]\nh = \"resize-edge left increase\"\n",
        "[wallpaper.params.plasma]\n",
    ];
    let users: &[&str] = &[
        "",
        "[hotkeys.bindings]\n\"Alt + H\" = \"focus right\"\n",
        "[hotkeys.bindings]\n\"ALT+CTRL+Q\" = \"retile\"\n",
        "[hotkeys.bindings.\"Ctrl + Alt + Q\"]\napps = { \"WindowsTerminal.exe\" = \"pass\" }\n",
        "[general]\nresize_delta = 20\nfocus_follows_mouse = true\n",
        "[[rules]]\nexe = \"u.exe\"\naction = \"tile\"\n",
        "[hotkeys.modes.resize.bindings]\n\"Shift + H\" = \"retile\"\nH = \"close\"\n",
        "[hotkeys.modes.move]\nenter = \"alt+m\"\n[hotkeys.modes.move.bindings]\n\"Alt+H\" = \"move left\"\n",
        "[layout]\ncontainer_padding = 7\n",
        "[wallpaper.params.aurora]\nspeed = 2.0\n",
    ];
    let policies: &[&str] = &[
        "",
        "[hotkeys.bindings]\n\"Alt+H\" = \"close\"\n",
        "[hotkeys.bindings.\"alt+ctrl+q\"]\napps = { \"code.exe\" = \"close\" }\n",
        "[hotkeys.modes.resize.bindings]\nh = \"retile\"\n",
        "[layout]\ncontainer_padding = 0\n",
        "[policy]\nappend = [\"rules\"]\n[[rules]]\nexe = \"p.exe\"\naction = \"ignore\"\n",
        "[general]\nfocus_follows_mouse = false\n",
        "[hotkeys.bindings.\"alt+h\"]\napps = {}\n",
        "[wallpaper.params.aurora]\n",
        "[wallpaper.params.lava]\n",
        "[general]\n",
    ];
    let mut seed: u64 = 0xD1B5_4A32_D192_ED03;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    // Combine up to three fragments per layer; fragments that collide (the same table twice)
    // are skipped by checking that the text parses.
    let mut pick = |pool: &[&str]| -> String {
        let mut out = String::new();
        for _ in 0..rnd(3) + 1 {
            let candidate = format!("{out}{}", pool[rnd(pool.len())]);
            if toml::from_str::<Table>(&candidate).is_ok() {
                out = candidate;
            }
        }
        out
    };
    let mut compared = 0;
    let mut failures = Vec::new();
    for round in 0..300 {
        let (d, u, pol) = (pick(defaults), pick(users), pick(policies));
        let (layers, sources) = machine(&format!("rand-{round}"), Some(&d), Some(&pol));
        if layers.error.is_some() {
            let _ = std::fs::remove_dir_all(sources.user.parent().unwrap());
            continue;
        }
        let mut docu = doc_with(&u, layers.clone());
        let found = errors(&mut docu);
        match tessera_config::load_from_str(&sources, &u, &LoadOptions::unverified()) {
            Ok(loaded) => {
                if !found.is_empty() {
                    failures.push(format!("round {round}: false errors {found:?}\n--d\n{d}--u\n{u}--p\n{pol}"));
                } else if normalize(docu.effective()) != Table::try_from(&loaded.config).unwrap() {
                    failures.push(format!("round {round}: effective differs\n--d\n{d}--u\n{u}--p\n{pol}"));
                }
                // Every locked key is read-only.
                for key in &loaded.locked_keys {
                    let ok = docu.layers().locked.iter().any(|k| {
                        let joined: Vec<String> = k
                            .segments()
                            .iter()
                            .map(|s| match s {
                                Seg::Key(k) => k.clone(),
                                Seg::Index(i) => i.to_string(),
                            })
                            .collect();
                        joined.join(".") == *key
                    });
                    if !ok {
                        failures.push(format!("round {round}: lock {key} not recognised"));
                    }
                }
                compared += 1;
            }
            Err(e) => {
                if found.is_empty() {
                    failures.push(format!("round {round}: the loader refuses ({e}), the settings do not"));
                }
            }
        }
        let _ = std::fs::remove_dir_all(sources.user.parent().unwrap());
    }
    assert!(compared > 100, "{compared}");
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures[..failures.len().min(4)].join("\n\n"));
}

/// A binding in a mode that the policy sets is locked as a whole (the loader merges a binding as
/// one value): neither it nor an application entry inside it can be changed. A binding of the
/// user in that mode alone is not a complete layer (a mode needs `enter`, which the policy
/// locks): the loader refuses the file and the settings report an error, so it is never saved.
///
/// The reviewer's `ok_partly_locked_mode_binding` checked the opposite for the application
/// entry; the loader has locked policy bindings as a whole since then.
#[test]
fn policy_binding_of_a_mode_is_locked_as_a_whole() {
    // Every layer must be a complete configuration on its own (a mode needs `enter`).
    let policy = "[hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings.h]\ndefault = \"retile\"\napps = { \"x.exe\" = \"pass\" }\n";
    let (layers, sources) = machine("mode-lock", None, Some(policy));
    assert_eq!(layers.error, None);
    let mut d = doc_with("", layers);
    let b = p("hotkeys.modes.resize.bindings.h");
    assert!(matches!(d.set(&b, Value::String("close".into())), Err(EditError::Locked(_))));
    assert!(matches!(d.reset(&p("hotkeys.modes.resize")), Err(EditError::Locked(_))));
    assert!(matches!(d.set(&b.key("apps").key("y.exe"), Value::String("pass".into())), Err(EditError::Locked(_))));
    d.set(&p("hotkeys.modes.resize.bindings.j"), Value::String("close".into())).unwrap();
    let out = d.render().unwrap();
    let loaded = tessera_config::load_from_str(&sources, &out, &LoadOptions::unverified());
    let found = errors(&mut d);
    let _ = std::fs::remove_dir_all(sources.user.parent().unwrap());
    assert!(loaded.is_err() && !found.is_empty(), "loader: {loaded:?}, settings: {found:?}");
}

// =============================================================================================
// P6-N14: line endings in the text editor.
// =============================================================================================

/// Lines typed into the TOML editor of a CRLF file: the editor shows plain line breaks (the
/// text field inserts `\n` for Enter), and the saved file gets the file's line endings.
#[test]
fn lines_typed_in_the_text_editor_of_a_crlf_file_get_crlf() {
    let text = "[general]\r\nresize_delta = 5\r\n";
    let mut d = doc(text);
    let mut raw = RawText::default();
    raw.sync(&d);
    assert!(!raw.text().contains('\r'), "no invisible carriage returns in the editor: {:?}", raw.text());
    raw.type_text(&format!("{}focus_follows_mouse = true\n", raw.text()));
    let SavePlan::Write(out) = plan_save(&mut d, &mut raw, PendingText::Include) else { panic!() };
    assert!(
        !out.replace("\r\n", "").contains('\n'),
        "a line typed into the text editor of a CRLF file is written with LF: {out:?}"
    );
}

/// Pseudo random files with mixed line endings and tricky strings (quotes, `#`, multi-line
/// basic and literal strings with quotes before the delimiter, escapes), edited through the
/// document API: rendering never fails and lines that were not edited keep their endings.
#[test]
fn random_mixed_line_endings_and_tricky_strings() {
    let fragments: &[&str] = &[
        "# comment with \"quotes\" and 'single' and \"\"\" and '''",
        "[general]",
        "resize_delta = 30 # px \"x\"",
        "[layout]",
        "default = \"bsp\" # '#'",
        "[[rules]]",
        "exe = \"a#b.exe\"",
        "name = \"\"\"multi\nline with \"\" quotes\"\"\"\"",
        "[[rules]]",
        "exe = 'c:\\path\\x.exe'",
        "name = '''lit\n''line'''''",
        "title = { contains = \"x\\\"y\" }",
        "[bar]",
        "right = [\n    \"cpu\", # c\n    \"memory\",\n]",
        "[hotkeys.bindings]",
        "\"alt+h\" = \"focus left\" # h",
        "\"Alt + J\" = [\"focus down\", \"retile\"]",
        "",
    ];
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    type Edit = dyn Fn(&mut Document) -> Result<(), EditError>;
    let edits: [&Edit; 6] = [
        &|d| d.set(&p("general.resize_delta"), Value::Integer(31)),
        &|d| d.set(&p("general.focus_follows_mouse"), Value::Boolean(true)),
        &|d| d.set(&p("rules[0].name"), Value::String("new\r\nname \"q\"".into())),
        &|d| d.insert_element(&p("bar.right"), 0, Value::String("clock".into())),
        &|d| d.reset(&p("layout.default")),
        &|d| d.set(&p("hotkeys.bindings.\"alt+k\""), Value::String("close".into())),
    ];
    let mut failures = Vec::new();
    let mut rounds = 0;
    for round in 0..1500 {
        // Fragments in their fixed order (sections stay valid), each line ending chosen at random.
        let mut text = String::new();
        for f in fragments {
            if rnd(5) == 0 && !f.starts_with('[') {
                continue;
            }
            for (i, line) in f.split('\n').enumerate() {
                if i > 0 {
                    // Line breaks inside the fragment (arrays; strings keep LF).
                    if rnd(2) == 0 && !f.contains("\"\"\"") && !f.contains("'''") {
                        text.push_str("\r\n");
                    } else {
                        text.push('\n');
                    }
                }
                text.push_str(line);
            }
            text.push_str(if rnd(2) == 0 { "\r\n" } else { "\n" });
        }
        if text.parse::<toml_edit::DocumentMut>().is_err() || toml::from_str::<Table>(&text).is_err() {
            continue;
        }
        rounds += 1;
        let mut d = doc(&text);
        for _ in 0..(1 + rnd(3)) {
            let _ = edits[rnd(edits.len())](&mut d);
        }
        match d.render() {
            Ok(out) => {
                let back: Table = toml::from_str(&out).unwrap();
                if value::normalized(&back) != value::normalized(d.user()) {
                    failures.push(format!("round {round}: values differ"));
                }
                // A line that occurs exactly once in both texts keeps its line ending.
                let raw_lines = |t: &str| -> Vec<(String, bool)> {
                    t.split('\n').map(|l| (l.trim_end_matches('\r').to_owned(), l.ends_with('\r'))).collect()
                };
                let (a, b) = (raw_lines(&text), raw_lines(&out));
                for (line, crlf) in &a {
                    let once = |v: &Vec<(String, bool)>| v.iter().filter(|(l, _)| l == line).count() == 1;
                    if line.is_empty() || !once(&a) || !once(&b) {
                        continue;
                    }
                    let other = b.iter().find(|(l, _)| l == line).map(|(_, c)| *c);
                    if other != Some(*crlf) {
                        failures.push(format!("round {round}: line {line:?} changed its ending\n{text:?}\n{out:?}"));
                    }
                }
            }
            Err(e) => failures.push(format!("round {round}: {e}\n{text:?}")),
        }
    }
    assert!(rounds > 500, "{rounds}");
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures[..failures.len().min(5)].join("\n"));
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

// =============================================================================================
// P6-N16: a folder without write permission (the documentation now says what happens).
// =============================================================================================

/// docs/settings.md ("Links"): in a folder without write permission no backup can be kept, so
/// saving fails and the file stays as it was. Needs an unprivileged user: run with
/// `setpriv --reuid=65534 --regid=65534 --clear-groups <test binary> --ignored --exact <name>`.
#[cfg(unix)]
#[test]
#[ignore = "needs an unprivileged user (see the documentation)"]
fn read_only_folder_fails_to_save_and_keeps_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("tessera-settings-p6a2-ro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tessera.toml");
    std::fs::write(&path, "a = 1\n").unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let state = storage::read(&path).unwrap();
    let result = storage::save(&path, "a = 2\n", false, &state.fingerprint);
    let now = std::fs::read_to_string(&path).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(result.as_ref().is_err_and(|e| e.to_string().contains("back up")), "{result:?}");
    assert_eq!(now, "a = 1\n");
}

// =============================================================================================
// P6-N17: "Reload from disk" (and "Discard changes") can be undone.
// =============================================================================================

/// Reloading drops the unsaved changes as one undo step: Undo brings them back (with the text
/// they were made on), unsaved; the history from before stays.
#[test]
fn reload_with_unsaved_changes_can_be_undone() {
    let mut d = doc(COMMENTED);
    d.replace_text(&COMMENTED.replace("# chat apps\n", "")).unwrap();
    d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
    assert!(d.is_dirty());
    d.reload(disk(COMMENTED));
    assert!(!d.is_dirty());
    assert_eq!(d.user_value(&p("general.resize_delta")), Some(&Value::Integer(80)));
    assert!(d.undo(), "the reload is an undo step");
    assert!(d.is_dirty(), "the changes are back and unsaved");
    assert_eq!(d.user_value(&p("general.resize_delta")), Some(&Value::Integer(5)));
    assert!(!d.render().unwrap().contains("# chat apps"), "with the text they were made on");
    assert!(d.undo() && d.undo(), "the history from before the reload stays");
    assert!(d.render().unwrap().contains("# chat apps"));
    assert!(d.redo() && d.redo());
    assert!(d.redo(), "redo the reload");
    assert!(!d.is_dirty());
    // Reloading without unsaved changes adds no step.
    let mut d = doc(COMMENTED);
    d.reload(disk(COMMENTED));
    assert_eq!(d.history(), (false, false));
}

/// Reloading a version that another program wrote, then Undo: the dropped changes come back on
/// top of the text they were made on and are unsaved against the new file.
#[test]
fn undo_of_a_reload_of_a_changed_file_is_unsaved() {
    let mut d = doc(COMMENTED);
    d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
    let theirs = COMMENTED.replace("\"columns\"", "\"bsp\"");
    d.reload(disk(&theirs));
    assert_eq!(d.user_value(&p("layout.default")).and_then(Value::as_str), Some("bsp"));
    assert!(d.undo());
    assert!(d.is_dirty());
    assert_eq!(d.render().unwrap(), COMMENTED.replace("resize_delta = 80", "resize_delta = 5"));
}

// =============================================================================================
// Storage (the reviewer's checks of risky paths).
// =============================================================================================

#[cfg(unix)]
#[test]
fn symbolic_link_loop_is_refused() {
    let dir = tmpdir("loop");
    let a = dir.join("a.toml");
    let b = dir.join("b.toml");
    std::os::unix::fs::symlink(&b, &a).unwrap();
    std::os::unix::fs::symlink(&a, &b).unwrap();
    let err = storage::save(&a, "x = 1\n", false, &Fingerprint::missing());
    assert!(err.is_err(), "{err:?}");
    assert!(std::fs::symlink_metadata(&a).unwrap().file_type().is_symlink());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hard link (written in place): a write that fails half way restores the previous content.
/// Needs a file size limit of 16 KiB with SIGXFSZ ignored, e.g. with this Python runner:
/// `import os, resource, signal, sys; signal.signal(signal.SIGXFSZ, signal.SIG_IGN);
/// resource.setrlimit(resource.RLIMIT_FSIZE, (16384, 16384)); os.execv(sys.argv[1], sys.argv[1:])`
/// followed by `<test binary> --ignored --exact <name>`.
#[cfg(unix)]
#[test]
#[ignore = "needs a 16 KiB file size limit (see the documentation)"]
fn in_place_write_failure_restores_the_previous_content() {
    let dir = tmpdir("inplace-fail");
    let path = dir.join("tessera.toml");
    let original = format!("# original\n{}", "a = 1\n".repeat(300));
    std::fs::write(&path, &original).unwrap();
    std::fs::hard_link(&path, dir.join("other-name.toml")).unwrap();
    let state = storage::read(&path).unwrap();
    let big = format!("# new\n{}", "b = 2\n".repeat(6000)); // 36 KiB > the 16 KiB limit
    let err = storage::save(&path, &big, false, &state.fingerprint).unwrap_err();
    let now = std::fs::read_to_string(&path).unwrap();
    let other = std::fs::read_to_string(dir.join("other-name.toml")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(err.to_string().contains("written back"), "{err}");
    assert_eq!(now, original, "the previous content was not restored");
    assert_eq!(other, original);
}

/// Normal file: the temporary file cannot be written completely; the file stays as it was and
/// no temporary file is left. Same environment as above.
#[cfg(unix)]
#[test]
#[ignore = "needs a 16 KiB file size limit (see the documentation)"]
fn failed_temporary_file_leaves_the_file_alone() {
    let dir = tmpdir("tmp-fail");
    let path = dir.join("tessera.toml");
    let original = "# original\na = 1\n";
    std::fs::write(&path, original).unwrap();
    let state = storage::read(&path).unwrap();
    let big = format!("# new\n{}", "b = 2\n".repeat(6000));
    let err = storage::save(&path, &big, false, &state.fingerprint);
    let now = std::fs::read_to_string(&path).unwrap();
    let leftovers: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with('.'))
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(err.is_err());
    assert_eq!(now, original);
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

/// Backups rotate through five generations, also when the file is a symbolic link (backups
/// next to the link), and an unchanged save writes no backup.
#[cfg(unix)]
#[test]
fn backups_of_a_linked_file_rotate_next_to_the_link() {
    let dir = tmpdir("rotate-link");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("tessera.toml"), "v = 0\n").unwrap();
    let link = dir.join("tessera.toml");
    std::os::unix::fs::symlink("repo/tessera.toml", &link).unwrap();
    let mut state = storage::read(&link).unwrap();
    for v in 1..=7 {
        state = storage::save(&link, &format!("v = {v}\n"), false, &state.fingerprint).unwrap();
    }
    let again = storage::save(&link, "v = 7\n", false, &state.fingerprint).unwrap();
    assert_eq!(again, state);
    let kept: Vec<String> = storage::backup_paths(&link).iter().map(|p| std::fs::read_to_string(p).unwrap()).collect();
    assert_eq!(kept, ["v = 6\n", "v = 5\n", "v = 4\n", "v = 3\n", "v = 2\n"]);
    assert_eq!(std::fs::read_dir(&repo).unwrap().count(), 1, "only the file in the repository");
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A conflict is detected also when the other program wrote the same length (the fingerprint
/// hashes the content).
#[test]
fn conflict_with_same_length() {
    let dir = tmpdir("same-len");
    let path = dir.join("tessera.toml");
    std::fs::write(&path, "a = 1\n").unwrap();
    let state = storage::read(&path).unwrap();
    std::fs::write(&path, "a = 2\n").unwrap();
    assert!(matches!(storage::save(&path, "a = 3\n", false, &state.fingerprint), Err(StorageError::Conflict(_))));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "a = 2\n");
    let _ = std::fs::remove_dir_all(&dir);
}

// =============================================================================================
// Saving with text in the TOML editor.
// =============================================================================================

/// Typed text that equals the file is "unchanged": nothing is written.
#[test]
fn typed_text_equal_to_the_file_is_unchanged() {
    let mut d = doc(COMMENTED);
    let mut raw = RawText::default();
    raw.sync(&d);
    raw.type_text(COMMENTED);
    assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::Unchanged);
    assert!(!raw.has_unapplied());
}

/// Invalid typed text blocks saving even when the values are dirty (nothing is dropped).
#[test]
fn invalid_text_blocks_saving_of_other_changes() {
    let mut d = doc(COMMENTED);
    let mut raw = RawText::default();
    raw.sync(&d);
    raw.type_text("[general\n");
    d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
    assert!(matches!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::InvalidText(_)));
    assert_eq!(raw.text(), "[general\n");
}
