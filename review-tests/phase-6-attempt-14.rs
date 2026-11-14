// Review tests of phase 6, attempt 14 (lyrics quick-add, name suggestion, music rows).
// Ran temporarily as `crates/settings/src/ui/review_p6a14.rs` (`include!` of this file) with
// `#[cfg(test)] mod review_p6a14;` in `ui/mod.rs`.
// (no unwrap needed)

use toml::Value;

use crate::keypath::KeyPath;
use crate::ui::bar::{add_lyrics, free_name};
use crate::ui::test_support::{doc, render, shows};
use crate::ui::widget_editor::{MusicRow, music_rows};
use crate::ui::widgets::{Ctx, Live, UiState};
use tessera_config::bar::WidgetKind;
use tessera_config::widget::TraceMode;

fn s(v: &str) -> Value {
    Value::String(v.to_owned())
}

/// `add_widget` says "one undo step": one undo after **Add lyrics** should bring back the file.
#[test]
fn add_lyrics_is_one_undo_step() {
    let mut d = doc("[bar]\ncenter = [\"title\"]\n");
    let mut state = UiState::default();
    let live = Live::default();
    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
    add_lyrics(&mut ctx);
    assert!(d.user_value(&KeyPath::parse("bar.widgets.lyrics")).is_some());
    assert!(d.undo());
    let defined = d.user_value(&KeyPath::parse("bar.widgets.lyrics")).is_some();
    let center = d.user_value(&KeyPath::parse("bar.center")).cloned();
    assert!(!defined && !d.is_dirty(), "after one undo: defined = {defined}, center = {center:?}");
}

/// With the default sections (no `[bar]` in the file) **Add lyrics** keeps the default center
/// widget and appends the lyrics.
#[test]
fn add_lyrics_keeps_the_default_center() {
    let mut d = doc("");
    let mut state = UiState::default();
    let live = Live::default();
    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
    add_lyrics(&mut ctx);
    assert_eq!(d.user_value(&KeyPath::parse("bar.center")).cloned(), Some(Value::Array(vec![s("clock"), s("lyrics")])));
}

/// The suggested name should be free: not a built-in widget that is already in the bar (the
/// default sections place `clock` in the center without a `[bar.widgets.clock]` table).
#[test]
fn suggested_name_is_not_a_placed_builtin() {
    let mut d = doc("");
    let mut state = UiState::default();
    let live = Live::default();
    let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
    assert_eq!(free_name(&ctx, WidgetKind::Clock), "clock2", "`clock` is in the center section already");
}

/// An unplaced lyrics widget is reused even when its name is not `lyrics`; nothing else is defined.
#[test]
fn add_lyrics_reuses_an_unplaced_widget_without_a_new_table() {
    let mut d = doc("[bar]\ncenter = []\n[bar.widgets.words]\ntype = \"lyrics\"\noffset_ms = 300\n");
    let mut state = UiState::default();
    let live = Live::default();
    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
    add_lyrics(&mut ctx);
    assert!(d.user_value(&KeyPath::parse("bar.widgets.lyrics")).is_none());
    assert_eq!(d.user_value(&KeyPath::parse("bar.widgets.words.offset_ms")).cloned(), Some(Value::Integer(300)));
    assert!(d.undo());
    assert!(!d.is_dirty(), "placing alone is one undo step");
}

/// Hidden music values stay: a set smoothing with jitter 0 in beat mode keeps its row, and the
/// loudness mode shows every slider.
#[test]
fn music_rows_keep_set_values_visible() {
    assert!(music_rows(TraceMode::Beat, 0.0, true).contains(&MusicRow::Smoothing));
    assert_eq!(music_rows(TraceMode::Level, 0.0, false).len(), 3);
    let mut d = doc("[[wallpaper.widgets]]\nkind = \"audio-trace\"\nmode = \"level\"\nband = \"treble\"\nsensitivity = 0.7\n");
    let texts = render(&mut d, &mut UiState::default(), &Live::default(), crate::ui::widget_editor::editor);
    assert!(shows(&texts, "the treble") && shows(&texts, "Output device"), "{texts:?}");
    assert!(!d.is_dirty());
}
