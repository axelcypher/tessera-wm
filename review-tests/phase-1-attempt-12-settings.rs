// Review phase 1, attempt 12: the Columns/Rows choice of the custom layout editor (`05bdafa`).
//
// Included temporarily at the end of the `tests` module of
// `crates/settings/src/ui/custom_layout.rs`:
//     include!("../../../../review-tests/phase-1-attempt-12-settings.rs");
// Run: `cargo test -p tessera-settings --lib p1v12_ -- --nocapture`.
//
// On `e8c921e`: both tests pass. `p1v12_switch_with_both_lists_drops_the_rows` asserts the
// behaviour of finding P1v12-N3.

/// Switching is one undo step: undo brings back the columns (with the comment), redo the rows,
/// and switching back and forth keeps capacity, split and unknown keys.
#[test]
fn p1v12_switch_is_one_undo_step_and_loses_nothing() {
    let text = "[layouts.wide]\n# my layout\ncolumns = [{ kind = \"secondary\", width = 25, capacity = 2, split = \"vertical\" }, { kind = \"primary\" }, { kind = \"tertiary\" }]\n";
    let mut d = doc(text);
    let path = KeyPath::parse("layouts.wide");
    let live = Live::default();
    let _ = render(&mut d, &mut UiState::default(), &live, |_, ctx| switch(ctx, &path, Orientation::Rows));
    let rows = d.render().unwrap();
    assert!(rows.contains("height = 25") && rows.contains("capacity = 2") && rows.contains("\"horizontal\""), "{rows}");
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), text, "undo restores the file exactly");
    assert!(!d.is_dirty());
    assert!(d.redo());
    assert_eq!(d.render().unwrap(), rows);
    let _ = render(&mut d, &mut UiState::default(), &live, |_, ctx| switch(ctx, &path, Orientation::Columns));
    let back = d.render().unwrap();
    assert!(back.contains("width = 25") && back.contains("capacity = 2") && back.contains("\"vertical\""), "{back}");
}

/// P1v12-N3: in a (faulty) layout with both lists, choosing Rows replaces the existing rows with
/// the converted columns. Undo brings them back.
#[test]
fn p1v12_switch_with_both_lists_drops_the_rows() {
    let text = "[layouts.wide]\ncolumns = [{ kind = \"primary\", width = 60 }]\nrows = [{ kind = \"primary\", height = 33 }, { kind = \"tertiary\" }]\n";
    let mut d = doc(text);
    let path = KeyPath::parse("layouts.wide");
    let live = Live::default();
    let _ = render(&mut d, &mut UiState::default(), &live, |_, ctx| switch(ctx, &path, Orientation::Rows));
    let saved = d.render().unwrap();
    assert!(!saved.contains("height = 33") && saved.contains("height = 60"), "{saved}");
    assert!(d.undo());
    assert_eq!(d.render().unwrap(), text);
}
