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
use tessera_settings::storage::{DiskState, Fingerprint};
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
