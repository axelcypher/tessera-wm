//! Regression tests for the findings of the follow-up review of phase 6
//! (`docs/reviews/phase-6-attempt-4.md`, tests from `review-tests/phase-6-attempt-4.rs`): a merge
//! after Undo past an automatic reload (P6v4-N1), the add-binding validation and comments kept by
//! scene edits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::path::PathBuf;
use std::sync::Arc;

use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::document::{Document, EditError};
use tessera_settings::keypath::KeyPath;
use tessera_settings::schema::Schema;
use tessera_settings::storage::{self, StorageError};
use toml::Value;

const FILE: &str = "# My configuration\n\n[general]\n# keep this comment\nresize_delta = 80   # trailing comment\n\n\
                    [layout]\ndefault = \"columns\"\n\n[hotkeys.bindings]\n\"alt+h\" = \"focus left\"   # binding comment\n";

fn p(s: &str) -> KeyPath {
    KeyPath::parse(s)
}

fn schema() -> Arc<Schema> {
    Arc::new(Schema::new(adapter::schema_json()))
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tessera-settings-p6a4-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open(path: &std::path::Path) -> Document {
    Document::open(storage::read(path).unwrap(), schema(), Arc::new(Layers::builtin_only()))
}

/// Saves like the application does (the version the state was edited against is expected).
fn save(d: &mut Document, path: &std::path::Path) -> Result<(), StorageError> {
    let text = d.render().unwrap();
    d.begin_save();
    let saved = storage::save(path, &text, false, &d.edited_against())?;
    d.saved(&text, saved);
    Ok(())
}

/// Undo past the automatic reload of another program's version, then Save: the conflict dialog
/// offers "Merge: apply my changes to the new file". The merge compares the undone state with
/// the version it was edited against (from before the reload), so the other program's change is
/// kept (P6v4-N1: it counted as "my change" and was reverted without being listed).
#[test]
fn merge_after_undo_past_an_automatic_reload_keeps_or_lists_their_change() {
    let dir = tmpdir("merge");
    let path = dir.join("tessera.toml");
    std::fs::write(&path, FILE).unwrap();
    let mut d = open(&path);
    d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
    save(&mut d, &path).unwrap();
    // Another program changes the layout; nothing is unsaved, so the settings reload it.
    let theirs = std::fs::read_to_string(&path)
        .unwrap()
        .replace("default = \"columns\"", "default = \"bsp\"   # changed by another program");
    std::fs::write(&path, &theirs).unwrap();
    d.reload(storage::read(&path).unwrap());
    // Undo goes back to the version before; saving it is a conflict.
    assert!(d.undo());
    let Err(StorageError::Conflict(current)) = save(&mut d, &path) else { panic!("saving must be a conflict") };
    // "Merge" in the conflict dialog.
    let conflicts = d.rebase(*current).unwrap();
    let layout = d.effective_value(&p("layout.default")).cloned();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        layout == Some(Value::String("bsp".into())) || conflicts.contains(&p("layout.default")),
        "the merge reverted the other program's change without listing it: layout.default = {layout:?}, \
         conflicts {conflicts:?}"
    );
}

/// Like above, with changes of the user after the Undo: the merge keeps the other program's
/// change and its comment, adds the user's changes, and lists a value changed on both sides.
#[test]
fn merge_after_undo_past_an_automatic_reload_adds_my_changes_to_theirs() {
    let dir = tmpdir("merge-mine");
    let path = dir.join("tessera.toml");
    std::fs::write(&path, FILE).unwrap();
    let mut d = open(&path);
    d.set(&p("general.resize_delta"), Value::Integer(5)).unwrap();
    save(&mut d, &path).unwrap();
    let theirs = std::fs::read_to_string(&path)
        .unwrap()
        .replace("default = \"columns\"", "default = \"bsp\"   # changed by another program")
        .replace("resize_delta = 5", "resize_delta = 40");
    std::fs::write(&path, &theirs).unwrap();
    d.reload(storage::read(&path).unwrap());
    assert!(d.undo());
    d.set(&p("general.resize_delta"), Value::Integer(7)).unwrap();
    d.end_edit();
    d.set(&p("hotkeys.bindings").key("alt+j"), Value::String("focus down".into())).unwrap();
    let Err(StorageError::Conflict(current)) = save(&mut d, &path) else { panic!("saving must be a conflict") };
    let conflicts = d.rebase(*current).unwrap();
    assert_eq!(conflicts, vec![p("general.resize_delta")], "changed on both sides");
    assert_eq!(d.effective_value(&p("layout.default")), Some(&Value::String("bsp".into())));
    assert_eq!(d.effective_value(&p("general.resize_delta")), Some(&Value::Integer(7)), "my value wins");
    save(&mut d, &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    for line in ["default = \"bsp\"   # changed by another program", "resize_delta = 7", "\"alt+j\" = \"focus down\""] {
        assert!(text.contains(line), "{line} missing:\n{text}");
    }
    // Undo takes back the merge: the user's state from before it comes back.
    assert!(d.undo());
    assert_eq!(d.effective_value(&p("layout.default")), Some(&Value::String("columns".into())));
}

/// The add-binding row: a combination already bound in another spelling is refused, a new one
/// is one undo step, and the file keeps its comments.
#[test]
fn ok_add_binding_refuses_other_spellings_and_keeps_comments() {
    let dir = tmpdir("bind");
    let path = dir.join("tessera.toml");
    std::fs::write(&path, FILE).unwrap();
    let mut d = open(&path);
    let table = p("hotkeys.bindings");
    for spelling in ["alt+h", "Alt+H", "ALT + h"] {
        let r = d.add_binding(&table, spelling, Value::String("focus right".into()));
        assert!(matches!(r, Err(EditError::Exists(_))), "{spelling}: {r:?}");
    }
    assert!(!d.is_dirty(), "a refused binding changes nothing");
    d.add_binding(&table, "alt+j", Value::String("focus down".into())).unwrap();
    let text = d.render().unwrap();
    for comment in ["# My configuration", "# keep this comment", "# trailing comment", "# binding comment"] {
        assert!(text.contains(comment), "{comment} lost:\n{text}");
    }
    assert!(text.contains("\"alt+j\" = \"focus down\""), "{text}");
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), FILE, "one Undo takes the new binding back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the scene editor writes (a scene with a layer, parallax values) keeps the comments of
/// the file, and undoing every step brings back the file exactly.
#[test]
fn ok_scene_edits_keep_comments_and_undo_exactly() {
    let dir = tmpdir("scene");
    let path = dir.join("tessera.toml");
    std::fs::write(&path, FILE).unwrap();
    let mut d = open(&path);
    let scene = p("wallpaper.scenes.lake");
    let mut layer = toml::Table::new();
    layer.insert("image".into(), Value::String("hills.png".into()));
    let mut t = toml::Table::new();
    t.insert("background".into(), Value::String("aurora".into()));
    t.insert("layers".into(), Value::Array(vec![Value::Table(layer)]));
    d.set(&scene, Value::Table(t)).unwrap();
    d.end_edit();
    d.set(&scene.key("parallax").key("strength"), Value::Float(0.05)).unwrap();
    d.end_edit();
    d.set(&scene.key("layers").index(0).key("depth"), Value::Float(0.4)).unwrap();
    d.end_edit();
    let text = d.render().unwrap();
    for comment in ["# My configuration", "# keep this comment", "# trailing comment", "# binding comment"] {
        assert!(text.contains(comment), "{comment} lost:\n{text}");
    }
    let parsed: toml::Table = text.parse().unwrap();
    let lake = &parsed["wallpaper"]["scenes"]["lake"];
    assert_eq!(lake["layers"][0]["depth"].as_float(), Some(0.4), "{text}");
    assert_eq!(lake["parallax"]["strength"].as_float(), Some(0.05), "{text}");
    while d.undo() {}
    assert_eq!(d.render().unwrap(), FILE);
    assert!(!d.is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}
