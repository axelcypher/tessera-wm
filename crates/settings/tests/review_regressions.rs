//! Regression tests for the findings of the phase 6 review (`docs/reviews/phase-6-attempt-1.md`).
//!
//! The reviewer's confirmation tests (`review-tests/phase-6-attempt-1.rs`) are kept here: the
//! former `bug_*` tests are named after the behaviour they check and name their finding; the
//! former `ok_*` tests check risky paths. Further tests cover the findings that were reproduced
//! in the user interface (P6-H1, P6-N3: the logic behind them) and compare the effective
//! configuration of the editor with the daemon's loader.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use tessera_config::{LoadOptions, Sources};
use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::document::{Document, EditError, Source};
use tessera_settings::hotkeys::{AppEntry, BindingForm, binding_value};
use tessera_settings::keypath::KeyPath;
use tessera_settings::patch::{self, Style};
use tessera_settings::raw_text::{PendingText, RawText, SavePlan, plan_save};
use tessera_settings::schema::Schema;
use tessera_settings::storage::{self, DiskState, Fingerprint};
use tessera_settings::validation::Severity;
use tessera_settings::value;
use toml::{Table, Value};

fn p(s: &str) -> KeyPath {
    KeyPath::parse(s)
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tessera-settings-p6-{}-{name}", std::process::id()));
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

fn missing() -> DiskState {
    DiskState { path: "tessera.toml".into(), text: String::new(), bom: false, fingerprint: Fingerprint::missing() }
}

fn schema() -> Arc<Schema> {
    Arc::new(Schema::new(adapter::schema_json()))
}

fn doc_with(text: &str, layers: Layers) -> Document {
    Document::open(disk(text), schema(), Arc::new(layers))
}

/// Machine files in a temporary directory: the layers as the settings app sees them and the
/// sources as the daemon's loader sees them.
fn machine(name: &str, defaults: Option<&str>, policy: Option<&str>) -> (Layers, Sources) {
    let dir = tmpdir(name);
    let d = defaults.map(|t| {
        let f = dir.join("defaults.toml");
        std::fs::write(&f, t).unwrap();
        f
    });
    let pol = policy.map(|t| {
        let f = dir.join("policy.toml");
        std::fs::write(&f, t).unwrap();
        f
    });
    let layers = adapter::layers_from(d.clone(), pol.clone(), &LoadOptions::unverified());
    assert_eq!(layers.error, None);
    (layers, Sources { machine_defaults: d, user: dir.join("tessera.toml"), policy: pol })
}

/// The effective configuration of the daemon's loader as a value tree.
fn loader_effective(sources: &Sources, user_text: &str) -> Table {
    let loaded = tessera_config::load_from_str(sources, user_text, &LoadOptions::unverified())
        .unwrap_or_else(|e| panic!("the daemon's loader refuses the file: {e}"));
    Table::try_from(&loaded.config).unwrap()
}

fn errors(doc: &mut Document) -> Vec<String> {
    doc.refresh();
    doc.problems().all().iter().filter(|x| x.severity == Severity::Error).map(ToString::to_string).collect()
}

// ---------------------------------------------------------------------------------------------
// P6-H1: saving with text in the TOML editor that was not applied.
// ---------------------------------------------------------------------------------------------

/// The GUI reproduction `gui_ctrl_s_discards_unapplied_text`: a line typed into the text editor
/// and Ctrl+S without "Apply text". The text is saved; a second save has nothing to write.
#[test]
fn ctrl_s_saves_unapplied_text_of_the_toml_editor() {
    let dir = tmpdir("raw-save");
    let path = dir.join("tessera.toml");
    let original = "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n";
    std::fs::write(&path, original).unwrap();
    let state = storage::read(&path).unwrap();
    let mut doc = Document::open(state, schema(), Arc::new(Layers::builtin_only()));
    let mut raw = RawText::default();
    raw.sync(&doc);
    raw.type_text(&format!("{original}\"alt+j\" = \"focus down\"\n"));
    let SavePlan::Write(text) = plan_save(&mut doc, &mut raw, PendingText::Include) else { panic!("nothing to write") };
    let saved = storage::save(&path, &text, false, &doc.disk().fingerprint).unwrap();
    doc.saved(&text, saved);
    raw.sync(&doc);
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert!(on_disk.contains("\"alt+j\" = \"focus down\""), "{on_disk}");
    assert!(raw.text().contains("\"alt+j\""), "the editor shows the saved text");
    // Ctrl+S again: nothing to write, no new backup generation.
    assert_eq!(plan_save(&mut doc, &mut raw, PendingText::Include), SavePlan::Unchanged);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------
// P6-M1: hotkeys are compared by key combination, like the loader does.
// ---------------------------------------------------------------------------------------------

/// Machine defaults bind `alt+h`, the user file binds the same combination spelled `Alt + H`.
/// The daemon loads this (the user's binding wins); the settings app must not report a
/// duplicate.
#[test]
fn hotkey_spelled_differently_than_in_the_machine_defaults_is_the_same_binding() {
    let (layers, sources) =
        machine("spelling-defaults", Some("[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n"), None);
    let user = "[hotkeys.bindings]\n\"Alt + H\" = \"focus right\"\n";
    let effective = loader_effective(&sources, user);
    assert_eq!(effective["hotkeys"]["bindings"]["alt+h"].as_str(), Some("focus right"), "the daemon accepts it");
    let mut doc = doc_with(user, layers);
    let errors = errors(&mut doc);
    assert!(errors.is_empty(), "the settings app reports errors the daemon does not have: {errors:?}");
    assert!(doc.can_save());
    assert_eq!(doc.effective_value(&p("hotkeys.bindings.\"alt+h\"")).and_then(Value::as_str), Some("focus right"));
}

/// The same with a policy that locks `alt+h` (the example of docs/configuration.md): the
/// daemon loads the file and warns about the override; saving is not blocked.
#[test]
fn hotkey_spelled_differently_than_in_the_policy_does_not_block_saving() {
    let (layers, sources) = machine("spelling-policy", None, Some("[hotkeys.bindings]\n\"alt+h\" = \"close\"\n"));
    let user = "[general]\nresize_delta = 40\n\n[hotkeys.bindings]\n\"Alt + H\" = \"focus right\"\n";
    let effective = loader_effective(&sources, user);
    assert_eq!(effective["hotkeys"]["bindings"]["alt+h"].as_str(), Some("close"), "the policy wins in the daemon");
    let mut doc = doc_with(user, layers);
    doc.set(&p("general.resize_delta"), Value::Integer(60)).unwrap();
    let errors = errors(&mut doc);
    assert!(errors.is_empty(), "saving is blocked by an error the daemon does not have: {errors:?}");
    let binding = p("hotkeys.bindings.\"alt+h\"");
    assert_eq!(doc.source(&binding), Source::Policy);
    assert_eq!(doc.effective_value(&binding).and_then(Value::as_str), Some("close"));
    assert_eq!(doc.user_value(&binding).and_then(Value::as_str), Some("focus right"), "shown as ignored");
    assert!(matches!(doc.set(&binding, Value::String("retile".into())), Err(EditError::Locked(_))));
}

/// Editing a binding the file spells differently changes that key (no second key is added).
#[test]
fn binding_spelled_differently_is_edited_in_place() {
    let (layers, sources) = machine("spelling-edit", Some("[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n"), None);
    let user = "[hotkeys.bindings]\n\"Alt + H\" = \"focus right\"   # mine\n";
    let mut doc = doc_with(user, layers);
    let binding = p("hotkeys.bindings.\"alt+h\"");
    assert_eq!(doc.source(&binding), Source::User);
    assert_eq!(doc.user_path(&binding), p("hotkeys.bindings.\"Alt + H\""));
    doc.set(&binding, Value::String("close".into())).unwrap();
    let out = doc.render().unwrap();
    assert_eq!(out, "[hotkeys.bindings]\n\"Alt + H\" = \"close\"   # mine\n");
    assert_eq!(loader_effective(&sources, &out)["hotkeys"]["bindings"]["alt+h"].as_str(), Some("close"));
    doc.saved(&out, disk(&out));
    // Respelling the key is a rename, not a duplicate.
    doc.rename_key(&p("hotkeys.bindings"), "Alt + H", "alt+h").unwrap();
    assert!(doc.render().unwrap().contains("\"alt+h\" = \"close\"   # mine"));
    // Removing it brings back the machine default.
    doc.reset(&binding).unwrap();
    assert_eq!(doc.effective_value(&binding).and_then(Value::as_str), Some("focus left"));
}

// ---------------------------------------------------------------------------------------------
// P6-M2: policy locks below a hotkey binding (per-application bindings).
// ---------------------------------------------------------------------------------------------

const PER_APP_POLICY: &str =
    "[hotkeys.bindings.\"alt+h\"]\ndefault = \"focus left\"\napps = { \"WindowsTerminal.exe\" = \"pass\" }\n";

#[test]
fn partly_locked_binding_cannot_be_replaced() {
    let (layers, sources) = machine("per-app-policy", None, Some(PER_APP_POLICY));
    let user = "[general]\nresize_delta = 40\n";
    let mut doc = doc_with(user, layers);
    let binding = p("hotkeys.bindings.\"alt+h\"");
    // The binding is (partly) locked, so the editor must not replace it as a whole ...
    let replaced = doc.set(&binding, Value::String("close".into()));
    assert!(matches!(replaced, Err(EditError::Locked(_))), "replacing a locked binding was accepted: {replaced:?}");
    assert!(matches!(doc.reset(&binding), Err(EditError::Locked(_))));
    assert!(matches!(doc.rename_key(&p("hotkeys.bindings"), "alt+h", "alt+k"), Err(EditError::Locked(_))));
    assert!(doc.has_locks_inside(&binding));
    // ... and the daemon would ignore the value anyway.
    let effective = loader_effective(&sources, &doc.render().unwrap());
    assert!(effective["hotkeys"]["bindings"]["alt+h"].is_table());
}

#[test]
fn policy_lock_of_an_exe_entry_is_recognised() {
    let (layers, _) = machine("per-app-exe", None, Some(PER_APP_POLICY));
    let doc = doc_with("", layers);
    // The loader locks the policy's binding as a whole (`hotkeys.bindings.alt+h`); its
    // application entries are locked with it.
    let entry = p("hotkeys.bindings.\"alt+h\".apps.\"WindowsTerminal.exe\"");
    assert!(doc.locked_by(&entry).is_some(), "locked keys: {:?}", doc.layers().locked);
    assert_eq!(doc.source(&entry), Source::Policy);
}

#[test]
fn per_app_binding_of_the_policy_has_the_daemons_effective_value() {
    let (layers, sources) = machine("per-app-effective", None, Some(PER_APP_POLICY));
    let user = "[hotkeys.bindings]\n\"alt+h\" = \"focus right\"\n";
    let daemon = loader_effective(&sources, user);
    let doc = doc_with(user, layers);
    assert_eq!(
        doc.effective_value(&p("hotkeys.bindings.\"alt+h\"")),
        daemon["hotkeys"]["bindings"].get("alt+h"),
        "the settings app shows a different binding than the daemon uses"
    );
}

/// A binding the policy sets is locked as a whole, like the loader merges it: the user can
/// neither add application entries nor change its own, and the editor shows the daemon's value.
#[test]
fn a_binding_of_the_policy_is_locked_as_a_whole() {
    let (layers, sources) = machine("per-app-edit", None, Some(PER_APP_POLICY));
    let mut doc = doc_with("", layers);
    let binding = p("hotkeys.bindings.\"alt+h\"");
    let apps = binding.key("apps");
    assert!(doc.locked_by(&binding).is_some(), "locked keys: {:?}", doc.layers().locked);
    for (entry, value) in [("code.exe", "pass"), ("WindowsTerminal.exe", "retile")] {
        assert!(matches!(doc.set(&apps.key(entry), Value::String(value.into())), Err(EditError::Locked(_))), "{entry}");
    }
    // Other bindings stay editable.
    doc.set(&p("hotkeys.bindings.\"alt+j\""), Value::String("focus down".into())).unwrap();
    assert!(errors(&mut doc).is_empty());
    let daemon = loader_effective(&sources, &doc.render().unwrap());
    let theirs = &daemon["hotkeys"]["bindings"]["alt+h"]["apps"];
    assert_eq!(theirs.get("WindowsTerminal.exe").and_then(Value::as_str), Some("pass"));
    assert!(theirs.get("code.exe").is_none());
    assert_eq!(doc.effective_value(&binding), daemon["hotkeys"]["bindings"].get("alt+h"));
}

/// The effective configuration of the editor is the daemon's: every combination of a few
/// machine defaults, user files and policies (including spellings, per-application bindings,
/// locks and appended arrays) gives the same configuration as the loader, and the editor finds
/// errors exactly when the loader refuses the file.
#[test]
fn effective_configuration_matches_the_daemons_loader() {
    let defaults = [
        None,
        Some("[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\"alt+j\" = \"focus down\"\n"),
        Some(
            "[general]\nresize_delta = 10\n[layout]\ncontainer_padding = 4\n[[rules]]\nexe = \"a.exe\"\naction = \"float\"\n",
        ),
        Some("[hotkeys.bindings.\"alt+q\"]\ndefault = \"close\"\napps = { \"code.exe\" = \"pass\" }\n"),
    ];
    let users = [
        "",
        "[hotkeys.bindings]\n\"Alt + H\" = \"focus right\"\n",
        "[hotkeys.bindings]\n\"alt+h\" = [\"focus left\", \"retile\"]\n\"Win+Enter\" = \"retile\"\n",
        "[hotkeys.bindings.\"ALT+Q\"]\napps = { \"WindowsTerminal.exe\" = \"pass\" }\n",
        "[general]\nresize_delta = 20\n[[rules]]\nexe = \"b.exe\"\naction = \"tile\"\n",
        "[hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\n\"Shift + H\" = \"retile\"\n",
        "[hotkeys.bindings]\n\"alt+h\" = \"close\"\n\"Alt+H\" = \"retile\"\n",
    ];
    let policies = [
        None,
        Some("[hotkeys.bindings]\n\"ALT + H\" = \"close\"\n"),
        Some(PER_APP_POLICY),
        Some("[layout]\ncontainer_padding = 0\n[general]\nfocus_follows_mouse = true\n"),
        Some("[policy]\nappend = [\"rules\"]\n[[rules]]\nexe = \"admin.exe\"\naction = \"ignore\"\n"),
    ];
    let normalize = |t: &Table| -> Table {
        let config: tessera_config::Config = t.clone().try_into().unwrap();
        Table::try_from(&config).unwrap()
    };
    let mut compared = 0;
    for (di, d) in defaults.iter().enumerate() {
        for (pi, pol) in policies.iter().enumerate() {
            let (layers, sources) = machine(&format!("diff-{di}-{pi}"), *d, *pol);
            for user in users {
                let mut doc = doc_with(user, layers.clone());
                let found = errors(&mut doc);
                match tessera_config::load_from_str(&sources, user, &LoadOptions::unverified()) {
                    Ok(loaded) => {
                        assert!(found.is_empty(), "defaults {di}, policy {pi}, user {user:?}: {found:?}");
                        let daemon = Table::try_from(&loaded.config).unwrap();
                        assert_eq!(
                            normalize(doc.effective()),
                            daemon,
                            "defaults {di}, policy {pi}, user {user:?}: the effective configuration differs"
                        );
                        compared += 1;
                    }
                    Err(e) => assert!(!found.is_empty(), "defaults {di}, policy {pi}, user {user:?}: loader: {e}"),
                }
            }
        }
    }
    assert!(compared > 100, "{compared}");
}

// ---------------------------------------------------------------------------------------------
// P6-M3, P6-N1: line endings.
// ---------------------------------------------------------------------------------------------

/// A value with a line break written into a CRLF file must keep exactly that value, and the
/// file stays CRLF.
#[test]
fn crlf_conversion_never_changes_values() {
    let text = "[general]\r\nresize_delta = 5\r\n\r\n[[rules]]\r\nexe = \"a.exe\"\r\n";
    let mut doc = doc_with(text, Layers::builtin_only());
    doc.set(&p("rules[0].name"), Value::String("two\nlines".into())).unwrap();
    let out = doc.render().unwrap();
    let back: Table = toml::from_str(&out).unwrap();
    assert_eq!(back["rules"][0]["name"].as_str(), Some("two\nlines"), "{out:?}");
    assert!(!out.replace("\r\n", "").contains('\n'));
    // The fallback writes the same line endings (a multi-line string keeps its value).
    let reformatted = doc.render_reformatted().unwrap();
    let back: Table = toml::from_str(&reformatted).unwrap();
    assert_eq!(back["rules"][0]["name"].as_str(), Some("two\nlines"));
    let outside_strings = reformatted.replace("\"\"\"\ntwo\nlines\"\"\"", "");
    assert!(!outside_strings.replace("\r\n", "").contains('\n'), "{reformatted:?}");
}

/// docs/settings.md: "Line endings (CRLF or LF) ... are kept". A file with mixed line endings
/// (one CRLF line, e.g. a line pasted from a Windows tool) keeps them.
#[test]
fn mixed_line_endings_are_kept() {
    let text =
        "# pasted header\r\n[general]\nresize_delta = 5\nfocus_follows_mouse = false\n\n[layout]\ndefault = \"bsp\"\n";
    let mut doc = doc_with(text, Layers::builtin_only());
    doc.set(&p("general.resize_delta"), Value::Integer(6)).unwrap();
    let out = doc.render().unwrap();
    // `str::lines` would hide the carriage returns; compare the raw lines.
    let changed_lines = text.split('\n').zip(out.split('\n')).filter(|(a, b)| a != b).count();
    assert!(changed_lines <= 1, "{changed_lines} lines differ for one changed value: {out:?}");
}

// ---------------------------------------------------------------------------------------------
// P6-M4: merging with a file that another program created.
// ---------------------------------------------------------------------------------------------

#[test]
fn merge_from_template_keeps_the_values_of_the_other_program() {
    let mut doc = Document::open(missing(), schema(), Arc::new(Layers::builtin_only()));
    doc.set(&p("general.resize_delta"), Value::Integer(77)).unwrap();
    // Meanwhile another program (e.g. `tesserac migrate`, a dotfiles sync) created the file.
    let theirs =
        "[layout]\ndefault = \"rows\"\ncontainer_padding = 2\n\n[hotkeys.bindings]\n\"alt+h\" = \"focus down\"\n";
    let conflicts = doc.rebase(disk(theirs)).unwrap();
    assert!(conflicts.is_empty(), "{conflicts:?}");
    // Only the one value changed in the editor is a change of the user.
    assert_eq!(doc.user_value(&p("general.resize_delta")), Some(&Value::Integer(77)));
    assert_eq!(
        doc.user_value(&p("layout.default")).and_then(Value::as_str),
        Some("rows"),
        "the other program's value was overwritten by the template"
    );
    assert_eq!(doc.user_value(&p("hotkeys.bindings.\"alt+h\"")).and_then(Value::as_str), Some("focus down"));
    let out = doc.render().unwrap();
    assert!(out.starts_with(theirs), "their text is the base: {out}");
}

/// Text applied in the TOML editor (or an import) counts as the user's change relative to the
/// file that was loaded; values changed on both sides keep the user's value and are listed.
#[test]
fn merge_of_replaced_text_is_three_way() {
    let loaded = "[general]\nresize_delta = 10\n\n[layout]\ndefault = \"bsp\"\n";
    let mut doc = doc_with(loaded, Layers::builtin_only());
    doc.replace_text("[general]\nresize_delta = 20\n\n[layout]\ndefault = \"bsp\"\n").unwrap();
    let theirs = "[general]\nresize_delta = 30\n\n[layout]\ndefault = \"rows\"\n";
    let conflicts = doc.rebase(disk(theirs)).unwrap();
    assert_eq!(conflicts, vec![p("general.resize_delta")]);
    assert_eq!(doc.user_value(&p("general.resize_delta")), Some(&Value::Integer(20)));
    assert_eq!(doc.user_value(&p("layout.default")).and_then(Value::as_str), Some("rows"));
}

// ---------------------------------------------------------------------------------------------
// P6-M6: symbolic links (dotfiles).
// ---------------------------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn save_keeps_a_symlinked_configuration() {
    let dir = tmpdir("symlink");
    let repo = dir.join("dotfiles");
    std::fs::create_dir_all(&repo).unwrap();
    let target = repo.join("tessera.toml");
    std::fs::write(&target, "[general]\nresize_delta = 10\n").unwrap();
    let link = dir.join("tessera.toml");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let state = storage::read(&link).unwrap();
    storage::save(&link, "[general]\nresize_delta = 20\n", false, &state.fingerprint).unwrap();
    let still_link = std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink();
    let target_text = std::fs::read_to_string(&target).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(still_link, "the symbolic link was replaced by a regular file");
    assert!(target_text.contains("20"), "the linked file was not updated: {target_text}");
}

// ---------------------------------------------------------------------------------------------
// P6-N2: comments of array elements.
// ---------------------------------------------------------------------------------------------

/// A comment after the last element of a multi-line array stays with that element.
#[test]
fn comment_of_last_array_element_stays_with_it() {
    let text = "[bar]\nright = [\n    \"cpu\",\n    \"memory\", # RAM usage\n]\n";
    let mut doc = doc_with(text, Layers::builtin_only());
    doc.insert_element(&p("bar.right"), 2, Value::String("clock".into())).unwrap();
    let out = doc.render().unwrap();
    assert!(out.contains("\"memory\", # RAM usage\n    \"clock\",\n]"), "the comment moved: {out}");
    // Moved to the front, the element takes its comment along; a removed element takes it away.
    let mut doc = doc_with(text, Layers::builtin_only());
    doc.move_element(&p("bar.right"), 1, 0).unwrap();
    let out = doc.render().unwrap();
    assert!(out.contains("\"memory\", # RAM usage\n    \"cpu\",\n]"), "{out}");
    let mut doc = doc_with(text, Layers::builtin_only());
    doc.remove_element(&p("bar.right"), 1).unwrap();
    let out = doc.render().unwrap();
    assert!(!out.contains("RAM usage"), "{out}");
}

// ---------------------------------------------------------------------------------------------
// P6-N3: a new binding never replaces an existing one.
// ---------------------------------------------------------------------------------------------

/// The GUI reproduction `gui_new_binding_overwrites_existing`: typing `Alt+H` into "New
/// binding" while `alt+h` is bound.
#[test]
fn new_binding_with_a_bound_combination_is_refused() {
    let (layers, _) = machine("new-binding", Some("[hotkeys.bindings]\n\"alt+j\" = \"focus down\"\n"), None);
    let mut doc = doc_with("[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\"Alt + K\" = \"close\"\n", layers);
    let table = p("hotkeys.bindings");
    for combo in ["alt+h", "alt+j", "alt+k"] {
        assert!(matches!(doc.add_binding(&table, combo, "close".into()), Err(EditError::Exists(_))), "{combo}");
    }
    assert_eq!(doc.user_value(&p("hotkeys.bindings.\"alt+h\"")).and_then(Value::as_str), Some("focus left"));
    // Renaming onto a bound combination is refused as well.
    assert!(matches!(doc.rename_key(&table, "alt+h", "alt+j"), Err(EditError::Exists(_))));
    doc.add_binding(&table, "alt+l", "retile".into()).unwrap();
    assert_eq!(doc.user_value(&p("hotkeys.bindings.\"alt+l\"")).and_then(Value::as_str), Some("retile"));
}

// ---------------------------------------------------------------------------------------------
// P6-N4: backups.
// ---------------------------------------------------------------------------------------------

/// After a komorebi import is saved, the next saves keep the file the user had before.
#[test]
fn backup_of_the_pre_import_file_survives_the_next_save() {
    let dir = tmpdir("backup");
    let path = dir.join("tessera.toml");
    let original = "# my hand written file\n[general]\nresize_delta = 1\n";
    std::fs::write(&path, original).unwrap();
    let s0 = storage::read(&path).unwrap();
    let s1 = storage::save(&path, "# migrated from komorebi\n[general]\nresize_delta = 2\n", false, &s0.fingerprint)
        .unwrap();
    let _s2 = storage::save(&path, "# migrated from komorebi\n[general]\nresize_delta = 3\n", false, &s1.fingerprint)
        .unwrap();
    let backups: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(backups.iter().any(|b| b == original), "the user's original file is gone: {backups:?}");
}

// ---------------------------------------------------------------------------------------------
// P6-N8: edits made while the file is written.
// ---------------------------------------------------------------------------------------------

#[test]
fn edits_made_while_saving_are_kept() {
    let mut doc = doc_with("[general]\nresize_delta = 10\n", Layers::builtin_only());
    doc.set(&p("general.resize_delta"), Value::Integer(20)).unwrap();
    let text = doc.render().unwrap();
    // The save runs in the background; meanwhile another value is changed.
    doc.set(&p("general.focus_follows_mouse"), Value::Boolean(true)).unwrap();
    doc.saved(&text, disk(&text));
    assert_eq!(doc.user_value(&p("general.focus_follows_mouse")), Some(&Value::Boolean(true)));
    assert!(doc.is_dirty(), "the later change is not saved yet");
    assert_eq!(doc.changes(), vec![p("general.focus_follows_mouse")]);
    let next = doc.render().unwrap();
    assert!(next.contains("resize_delta = 20") && next.contains("focus_follows_mouse = true"), "{next}");
}

// ---------------------------------------------------------------------------------------------
// Risky paths that work (evidence for the strengths of the report).
// ---------------------------------------------------------------------------------------------

#[test]
fn bom_and_utf16_roundtrip() {
    let dir = tmpdir("utf16");
    let path = dir.join("tessera.toml");
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend("# ä comment\r\n[general]\r\nresize_delta = 5\r\n".encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::write(&path, &bytes).unwrap();
    let state = storage::read(&path).unwrap();
    let mut doc = Document::open(state.clone(), schema(), Arc::new(Layers::builtin_only()));
    doc.set(&p("general.resize_delta"), Value::Integer(6)).unwrap();
    let text = doc.render().unwrap();
    storage::save(&path, &text, state.bom, &state.fingerprint).unwrap();
    let written = std::fs::read(&path).unwrap();
    assert!(written.starts_with(&[0xEF, 0xBB, 0xBF]));
    let s = String::from_utf8(written[3..].to_vec()).unwrap();
    assert_eq!(s, "# ä comment\r\n[general]\r\nresize_delta = 6\r\n");
    assert_eq!(std::fs::read(storage::backup_path(&path)).unwrap(), bytes, "backup is the original bytes");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dotted_inline_and_interleaved_forms() {
    let text = r#"general.resize_delta = 5   # dotted at the root
hotkeys = { bindings = { "alt+h" = "focus left" } }

[[rules]]
# first
exe = "a.exe"

[layout]
default = "bsp"

[[rules]]
# second
exe = "b.exe"
[rules.geometry]
width = 100
height = 100

[bar]
widgets.clock.format = "%H:%M"
"#;
    let mut doc = doc_with(text, Layers::builtin_only());
    doc.set(&p("general.focus_follows_mouse"), Value::Boolean(true)).unwrap();
    doc.set(&p("hotkeys.bindings.\"alt+l\""), Value::String("focus right".into())).unwrap();
    doc.move_element(&p("rules"), 1, 0).unwrap();
    doc.set(&p("bar.widgets.weather.type"), Value::String("custom".into())).unwrap();
    doc.set(&p("bar.widgets.weather.command"), Value::String("curl wttr.in".into())).unwrap();
    doc.set(&p("layout.smart_gaps"), Value::Boolean(true)).unwrap();
    let out = doc.render().expect("render");
    let back: Table = toml::from_str(&out).unwrap();
    assert_eq!(value::normalized(&back), value::normalized(doc.user()));
    for c in ["# dotted at the root", "# first", "# second"] {
        assert!(out.contains(c), "{c} lost:\n{out}");
    }
    assert_eq!(back["rules"][0]["geometry"]["width"].as_integer(), Some(100));
}

#[test]
fn per_app_binding_written_and_loaded() {
    let user = "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"   # vim\n\"alt+l\" = \"focus right\"\n";
    let mut doc = doc_with(user, Layers::builtin_only());
    let form = BindingForm::PerApp {
        default: Some(vec!["focus left".into()]),
        apps: vec![
            ("WindowsTerminal.exe".into(), AppEntry::Pass),
            ("code.exe".into(), AppEntry::Run(vec!["retile".into()])),
        ],
    };
    doc.set(&p("hotkeys.bindings.\"alt+h\""), binding_value(&form)).unwrap();
    let out = doc.render().unwrap();
    let dir = tmpdir("per-app-load");
    let sources = Sources { machine_defaults: None, user: dir.join("tessera.toml"), policy: None };
    let effective = loader_effective(&sources, &out);
    assert!(effective["hotkeys"]["bindings"]["alt+h"]["apps"].get("WindowsTerminal.exe").is_some(), "{out}");
    assert!(out.contains("\"alt+l\" = \"focus right\""));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pseudo random edits on a richly formatted file (LF and CRLF): every rendered result must
/// parse to the intended values (render verifies it) and must not fail.
#[test]
fn random_edits_never_fail_or_corrupt() {
    const RICH: &str = r#"#:schema ./tessera.schema.json
# Tessera  (my file)

[daemon]
log_level = "info"   # comment
watch_config = true

[general]
# steps
resize_delta = 50
default_workspaces = [
    "1",   # one
    "2",
    "3", # three
]
work_area_offset = { top = 0, bottom = 0, left = 0, right = 0 }

[layout]
default = "bsp"
cycle = ["bsp", "rows"]

[hotkeys]
enabled = true
[hotkeys.bindings]
"alt+h" = "focus left"   # vim
"alt+l" = ["focus right", "retile"]
[hotkeys.bindings."alt+q"]
default = "close"
apps = { "code.exe" = "pass" }
[hotkeys.modes.resize]
enter = "alt+r"
bindings = { h = "resize-edge left increase" }

# rules
[[rules]]
exe = "a.exe"   # A
workspace = "1"
name = """multi
line"""

[[rules]]
# B
exe = "b.exe"
title = { contains = "x" }
[rules.geometry]
width = 10
height = 10

[[monitors]]
name = "main"
match = { name = "DELL" }
[[monitors.workspaces]]
name = "code"
[[monitors.workspaces]]
name = "web"   # browser

[bar]
right = ["cpu", "memory"]
widgets.clock.format = "%H"
"#;
    let crlf = RICH.replace('\n', "\r\n");
    let base: Table = toml::from_str(RICH).unwrap();
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    let hint = |_: &KeyPath| -> Option<Style> { None };
    let mut failures = Vec::new();
    for round in 0..3000 {
        let mut to = base.clone();
        for _ in 0..(1 + rnd(4)) {
            let leaves: Vec<KeyPath> = value::leaves(&to).into_iter().map(|(k, _)| k).collect();
            if leaves.is_empty() {
                break;
            }
            let path = leaves[rnd(leaves.len())].clone();
            match rnd(7) {
                0 => {
                    value::remove(&mut to, &path);
                }
                1 => {
                    let _ = value::set(&mut to, &path, Value::Integer(rnd(1000) as i64));
                }
                2 => {
                    let key = format!("new{}", rnd(9));
                    let _ = value::set(&mut to, &path.parent().unwrap_or_default().key(key), Value::String("n".into()));
                }
                3 => {
                    if let Some(Value::Array(a)) = value::get_mut(&mut to, &path)
                        && a.len() > 1
                    {
                        let i = rnd(a.len());
                        let v = a.remove(i);
                        let j = rnd(a.len() + 1);
                        a.insert(j, v);
                    }
                }
                4 => {
                    if let Some(Value::Array(a)) = value::get_mut(&mut to, &path)
                        && !a.is_empty()
                    {
                        let v = a[rnd(a.len())].clone();
                        let j = rnd(a.len() + 1);
                        a.insert(j, v);
                    }
                }
                5 => {
                    // Strings with line breaks and quotes.
                    let _ = value::set(&mut to, &path, Value::String("a\nb \"c\"\r\n\\d".into()));
                }
                _ => {
                    // Edit inside an array of tables (rules / monitors / workspaces).
                    let arrays = ["rules", "monitors", "monitors[0].workspaces"];
                    let ap = p(arrays[rnd(arrays.len())]);
                    if let Some(Value::Array(a)) = value::get_mut(&mut to, &ap) {
                        match rnd(3) {
                            0 if !a.is_empty() => {
                                a.remove(rnd(a.len()));
                            }
                            1 => {
                                let mut t = Table::new();
                                t.insert("name".into(), Value::String(format!("n{}", rnd(50))));
                                let j = rnd(a.len() + 1);
                                a.insert(j, Value::Table(t));
                            }
                            _ if a.len() > 1 => {
                                let i = rnd(a.len());
                                let v = a.remove(i);
                                a.push(v);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        let original = if round % 2 == 0 { RICH } else { crlf.as_str() };
        match patch::render(original, &to, &hint) {
            Ok(out) if round % 2 == 1 && out.replace("\r\n", "").replace("\"\"\"multi\nline", "").contains('\n') => {
                failures.push(format!("round {round}: a line break outside strings is not CRLF"));
            }
            Ok(_) => {}
            Err(e) => failures.push(format!("round {round}: {e}")),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of 3000 random edits cannot be saved in place:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}

#[test]
fn conflict_detection_and_atomic_save() {
    let dir = tmpdir("conflict");
    let path = dir.join("tessera.toml");
    std::fs::write(&path, "[general]\nresize_delta = 1\n").unwrap();
    let state = storage::read(&path).unwrap();
    std::fs::write(&path, "[general]\nresize_delta = 2\n").unwrap();
    assert!(matches!(
        storage::save(&path, "[general]\nresize_delta = 3\n", false, &state.fingerprint),
        Err(storage::StorageError::Conflict(_))
    ));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[general]\nresize_delta = 2\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Cost of the per-frame and per-edit work for a large file (2000 rules): prints the timings and
/// fails only if an edit plus rendering takes longer than a second.
#[test]
fn large_file_costs() {
    let mut text = String::from("[general]\nresize_delta = 50\n");
    for i in 0..2000 {
        text.push_str(&format!(
            "\n# rule {i}\n[[rules]]\nexe = \"app{i}.exe\"\nworkspace = \"{}\"\naction = \"float\"\n",
            1 + i % 5
        ));
    }
    let mut doc = doc_with(&text, Layers::builtin_only());
    let t = std::time::Instant::now();
    doc.refresh();
    let first = t.elapsed();
    let t = std::time::Instant::now();
    let dirty = doc.is_dirty();
    let is_dirty = t.elapsed();
    doc.set(&p("rules[1000].workspace"), Value::String("2".into())).unwrap();
    let t = std::time::Instant::now();
    doc.refresh();
    let edit = t.elapsed();
    let t = std::time::Instant::now();
    let out = doc.render().unwrap();
    let render = t.elapsed();
    println!(
        "{} bytes: refresh {first:?}, is_dirty {is_dirty:?} ({dirty}), refresh after edit {edit:?}, render {render:?}",
        text.len()
    );
    assert!(out.contains("# rule 1000"));
    assert!(edit + render < std::time::Duration::from_secs(1));
}
