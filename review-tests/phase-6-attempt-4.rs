//! Tests of the follow-up review of phase 6 (`docs/reviews/phase-6-attempt-4.md`): conflict
//! handling after Undo past an automatic reload, the add-binding validation, comments kept by
//! scene edits, and the global search.
//!
//! The file has two parts, separated by the marker line `// ==== PART B ====`:
//!
//! * **Part A** uses the public API of `tessera-settings`:
//!
//!   ```text
//!   sed '/^\/\/ ==== PART B ====/,$d' review-tests/phase-6-attempt-4.rs > crates/settings/tests/review_p6a4.rs
//!   cargo test -p tessera-settings --test review_p6a4
//!   rm crates/settings/tests/review_p6a4.rs
//!   ```
//!
//! * **Part B** tests the (private) search module; it is appended to `ui/search.rs`:
//!
//!   ```text
//!   sed -n '/^\/\/ ==== PART B ====/,$p' review-tests/phase-6-attempt-4.rs >> crates/settings/src/ui/search.rs
//!   cargo test -p tessera-settings --lib review_p6a4
//!   git checkout crates/settings/src/ui/search.rs
//!   ```
//!
//! `ok_*` tests check behaviour the review relies on and pass. `bug_*` tests describe the
//! behaviour the review expects and fail while the finding they name is open.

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
/// the reloaded version, so the other program's change counts as "my change", is reverted and
/// not listed as a conflict (their comment stays next to the reverted value).
#[test]
fn bug_merge_after_undo_past_an_automatic_reload_keeps_or_lists_their_change() {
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

// ==== PART B ====
/// Part B of the tests of the follow-up review of phase 6: the search (see the header of
/// `review-tests/phase-6-attempt-4.rs`).
#[cfg(test)]
mod review_p6a4 {
    use super::*;

    fn index() -> Vec<Entry> {
        super::index(&Schema::new(crate::backend::config::schema_json()))
    }

    /// Every entry jumps to a page, and its target is the entry itself or a list or table that
    /// contains it (so the page can scroll there).
    #[test]
    fn ok_every_entry_has_a_reachable_target() {
        let index = index();
        assert!(index.len() > 200, "{}", index.len());
        for e in &index {
            if e.key.is_empty() {
                continue;
            }
            let key = KeyPath::parse(&e.key.replace("[]", "").replace(".<name>", ""));
            assert!(key.starts_with(&e.target), "{} jumps to {}", e.key, e.target);
            assert!(!e.label.trim().is_empty(), "{} has no label", e.key);
        }
    }

    /// "gaps" (the word of the page title "Layout & gaps") finds the two gap sizes, whose labels
    /// say "Gap" (singular).
    #[test]
    fn bug_search_for_gaps_finds_the_gap_sizes() {
        let index = index();
        let found: Vec<&str> = find(&index, "gaps").iter().map(|e| e.key.as_str()).collect();
        for key in ["layout.container_padding", "layout.workspace_padding"] {
            assert!(found.contains(&key), "'gaps' does not find {key}: {found:?}");
        }
    }

    /// Searching for a key name puts the global setting first, not a per-monitor or per-element
    /// field whose label happens to be derived from the same key.
    #[test]
    fn bug_key_search_puts_the_global_setting_first() {
        let index = index();
        let first = find(&index, "workspace padding").first().map(|e| e.key.clone());
        assert_eq!(first.as_deref(), Some("layout.workspace_padding"), "{:?}", find(&index, "workspace padding"));
    }
}
