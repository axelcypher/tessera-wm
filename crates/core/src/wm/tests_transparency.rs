// Transparency of overlapping windows (user report of 2026-11-28): with transparent unfocused
// windows, overlapping windows were hard to read and it was not visible which one lies in
// front. `transparency.mode` chooses between `uniform` (as before), `overlap` and `floating`;
// `transparency.front_border` adds a border colour for windows in front. Included at the end of
// `tests.rs`.

use crate::settings::{TransparencyMode, TransparencySettings};

/// Windows of `float.exe` float (at their own rectangle, 100,100 400x300 in the harness).
fn transparency_settings(mode: TransparencyMode) -> WmSettings {
    let mut s = settings();
    s.border.enabled = true;
    s.transparency.enabled = true;
    s.transparency.alpha = 200;
    s.transparency.mode = mode;
    s.rules = vec![Rule {
        exe: Some(Matcher::Equals("float.exe".into())),
        action: Some(RuleAction::Float),
        ..Rule::default()
    }];
    s
}

/// Tiled `a` (left half) and `b` (right half), then a floating window `f` over `a` (it has the
/// focus, as every new window).
fn tiled_pair_and_float(s: WmSettings) -> (Harness, WindowId, WindowId, WindowId) {
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let f = h.spawn(3, "float.exe");
    assert!(matches!(h.wm.locate(f), Some(Location::Floating { .. })), "{:?}", h.wm.locate(f));
    assert_eq!(h.rect(a), Rect::new(0, 0, 500, 800));
    assert_eq!(h.rect(b), Rect::new(500, 0, 500, 800));
    assert_eq!(h.rect(f), Rect::new(100, 100, 400, 300), "f overlaps a, not b");
    (h, a, b, f)
}

fn alpha(h: &Harness, w: WindowId) -> Option<u8> {
    h.wm.alpha_state.get(&w).copied()
}

fn border(h: &Harness, w: WindowId) -> Option<BorderKind> {
    h.wm.border_state.get(&w).copied()
}

#[test]
fn the_default_mode_makes_every_unfocused_window_transparent() {
    assert_eq!(TransparencySettings::default().mode, TransparencyMode::Uniform);
    let (mut h, a, b, f) = tiled_pair_and_float(transparency_settings(TransparencyMode::Uniform));
    h.click(b);
    assert_eq!((alpha(&h, a), alpha(&h, b), alpha(&h, f)), (Some(200), None, Some(200)));
    assert_eq!(border(&h, f), Some(BorderKind::Unfocused), "no front border unless configured");
}

#[test]
fn overlap_keeps_the_window_in_front_opaque() {
    let (mut h, a, b, f) = tiled_pair_and_float(transparency_settings(TransparencyMode::Overlap));
    // Focus order b, f, a: f lies in front of a.
    h.click(b);
    assert_eq!(alpha(&h, f), None, "f covers a and stays opaque");
    assert_eq!(alpha(&h, a), Some(200), "a lies behind f");
    assert_eq!(alpha(&h, b), None, "b has the focus");
    // Windows brings a clicked window to the front: now a lies in front of f.
    h.click(a);
    assert_eq!(alpha(&h, f), Some(200), "f lies behind a");
    assert_eq!(alpha(&h, b), Some(200), "b overlaps nothing");
    assert_eq!(alpha(&h, a), None);
    // f is dragged onto b and gets the focus there, then b is clicked: b lies in front of f.
    let dropped = Rect::new(600, 100, 400, 300);
    h.os.get_mut(&f).unwrap().info.rect = dropped;
    h.event(Event::MoveResizeStarted(f));
    h.event(Event::MoveResizeEnded { window: f, rect: dropped, cursor: Point::new(700, 200) });
    assert_eq!(h.rect(f), dropped, "floating windows stay where they are dropped");
    h.click(f);
    h.click(b);
    assert_eq!(alpha(&h, a), Some(200), "a overlaps nothing any more");
    assert_eq!(alpha(&h, f), Some(200), "f lies behind b");
    // f gets the focus back and loses it to a: f lies in front of b now.
    h.click(f);
    h.click(a);
    assert_eq!(alpha(&h, f), None);
    assert_eq!(alpha(&h, b), Some(200));
    h.assert_consistent();
}

#[test]
fn overlap_ranks_always_on_top_windows_above_the_others() {
    let s = transparency_settings(TransparencyMode::Overlap);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let pip = h.spawn_with(2, "float.exe", |i| i.flags.topmost = true);
    let f = h.spawn_with(3, "float.exe", |i| i.rect = Rect::new(300, 200, 400, 300));
    // Clicking the tiled a brings it above f (not above the always-on-top window).
    h.click(a);
    assert_eq!(alpha(&h, pip), None, "the always-on-top window covers f and a");
    assert_eq!(alpha(&h, f), Some(200), "f lies behind a");
    assert_eq!(alpha(&h, a), None, "a has the focus");
    h.click(f);
    assert_eq!(alpha(&h, pip), None, "still above the focused f");
    assert_eq!(alpha(&h, a), Some(200), "a lies behind f and the always-on-top window");
}

#[test]
fn overlap_respects_rules_minimized_and_hidden_windows() {
    let mut s = transparency_settings(TransparencyMode::Overlap);
    s.rules.push(Rule { exe: Some(Matcher::Equals("b.exe".into())), transparency: Some(false), ..Rule::default() });
    let (mut h, a, b, f) = tiled_pair_and_float(s);
    h.click(b);
    assert_eq!(alpha(&h, b), None, "excluded by its rule (and focused)");
    h.click(a);
    assert_eq!(alpha(&h, b), None, "excluded by its rule");
    // Focus order b, f, a: f covers a. Once minimized, it covers nothing.
    h.click(f);
    h.click(b);
    assert_eq!(alpha(&h, f), None, "f covers a");
    assert_eq!(alpha(&h, a), Some(200));
    h.user_minimize(f);
    assert_eq!(alpha(&h, f), None, "minimized windows are never transparent");
    assert_eq!(alpha(&h, a), Some(200));
    // Restored, it lies in front again (it gets the focus and loses it to b).
    h.user_restore(f);
    h.click(b);
    assert_eq!(alpha(&h, f), None, "f covers a again");
    h.assert_consistent();
}

#[test]
fn floating_mode_gives_untiled_windows_their_own_opacity() {
    let (mut h, a, b, f) = tiled_pair_and_float(transparency_settings(TransparencyMode::Floating));
    h.click(b);
    assert_eq!(TransparencySettings::default().floating_alpha, 255);
    assert_eq!(alpha(&h, f), None, "floating_alpha 255 makes floating windows opaque (no layering)");
    assert_eq!(alpha(&h, a), Some(200), "tiled windows keep alpha");
    let mut s = transparency_settings(TransparencyMode::Floating);
    s.transparency.floating_alpha = 120;
    h.wm.update_settings(s, h.now).unwrap();
    h.settle();
    assert_eq!(alpha(&h, f), Some(120));
    assert_eq!(alpha(&h, a), Some(200));
    h.click(f);
    assert_eq!(alpha(&h, f), None, "the focused window stays opaque");
}

#[test]
fn front_border_marks_unfocused_windows_in_front() {
    let mut s = transparency_settings(TransparencyMode::Uniform);
    s.transparency.front_border = true;
    let (mut h, a, b, f) = tiled_pair_and_float(s.clone());
    h.click(b);
    assert_eq!(border(&h, f), Some(BorderKind::Front), "f lies in front of a");
    assert_eq!(border(&h, a), Some(BorderKind::Unfocused));
    assert_eq!(alpha(&h, f), Some(200), "the border does not change the opacity of the mode");
    h.click(a);
    assert_eq!(border(&h, f), Some(BorderKind::Unfocused), "f lies behind a now");
    assert_eq!(border(&h, a), Some(BorderKind::Single));

    // Overlay borders have one frame for the focused window only: no front border.
    let mut overlay = s.clone();
    overlay.border.implementation = BorderImplementation::Overlay;
    let (mut h, _, b, f) = tiled_pair_and_float(overlay);
    h.click(b);
    assert_eq!(border(&h, f), None);

    // Only with transparency enabled.
    let mut off = s;
    off.transparency.enabled = false;
    let (mut h, _, b, f) = tiled_pair_and_float(off);
    h.click(b);
    assert_eq!(border(&h, f), Some(BorderKind::Unfocused));
}

#[test]
fn changing_the_mode_updates_open_windows() {
    let (mut h, a, b, f) = tiled_pair_and_float(transparency_settings(TransparencyMode::Uniform));
    h.click(b);
    assert_eq!(alpha(&h, f), Some(200));
    h.wm.update_settings(transparency_settings(TransparencyMode::Overlap), h.now).unwrap();
    h.settle();
    assert_eq!(alpha(&h, f), None);
    assert_eq!(alpha(&h, a), Some(200));
    let shutdown = h.wm.shutdown_effects();
    assert!(shutdown.contains(&Effect::SetAlpha { window: a, alpha: None }));
}
