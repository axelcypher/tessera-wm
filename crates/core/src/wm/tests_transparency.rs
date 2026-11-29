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

// Tests of the phase 1 review, attempt 15 (`review-tests/phase-1-attempt-15.rs`); the tests of
// the findings P1v15-N1 and N2 are turned around to check the fixes.

/// Shows a window like `Harness::spawn_with`, but without giving it the focus (a window that is
/// already open when Tessera starts, or one an application opens in the background).
fn p1v15_show_unfocused(h: &mut Harness, id: u64, exe: &str, rect: Rect) -> WindowId {
    let wid = w(id);
    let info = WindowInfo {
        id: wid,
        pid: id as u32,
        title: format!("{exe} window {id}"),
        class: "AppClass".into(),
        exe: exe.into(),
        path: format!("C:\\Apps\\{exe}"),
        rect,
        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
        process_started: 0,
    };
    h.os.insert(wid, OsWindow { info, visible: true, minimized: false });
    h.event(Event::WindowShown(h.info(wid)));
    wid
}

// --------------------------------------------------------------------------------------------
// Regression tests (pass, behaviour as documented)
// --------------------------------------------------------------------------------------------

#[test]
fn p1v15_windows_on_another_monitor_do_not_overlap() {
    let s = transparency_settings(TransparencyMode::Overlap);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("focus-monitor 1").unwrap();
    let b = h.spawn(2, "b.exe");
    let f = h.spawn_with(3, "float.exe", |i| i.rect = Rect::new(1100, 100, 400, 300));
    h.click(a);
    assert_eq!(alpha(&h, f), None, "f lies in front of b on monitor B");
    assert_eq!(alpha(&h, b), Some(200));
    h.assert_consistent();
}

#[test]
fn p1v15_hidden_stack_windows_and_monocle_do_not_count() {
    let mut s = transparency_settings(TransparencyMode::Overlap);
    s.transparency.front_border = true;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    // b joins a's container: a is hidden behind it. c takes the right half.
    h.cmd("stack left").unwrap();
    let c = h.spawn(4, "c.exe");
    let f = h.spawn_with(3, "float.exe", |i| i.rect = Rect::new(100, 100, 300, 300));
    h.click(c);
    assert!(!h.os_visible(a));
    assert_eq!(h.rect(c), Rect::new(500, 0, 500, 800));
    assert_eq!(alpha(&h, f), None, "f covers the stack front b");
    assert_eq!(border(&h, f), Some(BorderKind::Front));
    assert_eq!(alpha(&h, b), Some(200));
    // Monocle: only c is shown among the tiled windows and covers the monitor; c had the focus
    // after f, so f lies behind c now.
    h.cmd("toggle-monocle").unwrap();
    h.settle();
    assert!(!h.os_visible(b));
    assert_eq!(alpha(&h, f), Some(200), "f lies behind c");
    assert_eq!(border(&h, f), Some(BorderKind::Unfocused));
    assert_eq!(alpha(&h, b), None, "hidden by monocle");
    assert_eq!(alpha(&h, a), None, "hidden windows are never transparent");
    h.assert_consistent();
}

#[test]
fn p1v15_floating_mode_covers_sticky_scratchpad_and_untiled_workspaces() {
    let mut s = transparency_settings(TransparencyMode::Floating);
    s.transparency.floating_alpha = 120;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let st = h.spawn(2, "float.exe");
    h.cmd("toggle-sticky").unwrap();
    assert!(matches!(h.wm.locate(st), Some(Location::Sticky(_))));
    let term = h.spawn(3, "term.exe");
    h.cmd("send-to-scratchpad").unwrap();
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term));
    h.click(a);
    assert_eq!(alpha(&h, st), Some(120), "sticky windows are untiled");
    assert_eq!(alpha(&h, term), Some(120), "the scratchpad is untiled");
    assert_eq!(alpha(&h, a), None);
    // A workspace without tiling: its windows count as untiled.
    let b = h.spawn(4, "b.exe");
    h.cmd("toggle-tiling").unwrap();
    h.click(b);
    assert_eq!(alpha(&h, a), Some(120), "a lies on a workspace without tiling now");
    h.cmd("toggle-tiling").unwrap();
    h.settle();
    assert_eq!(alpha(&h, a), Some(200), "tiled again: alpha");
    h.assert_consistent();
}

#[test]
fn p1v15_toggle_float_reevaluates_the_floating_mode() {
    let mut s = transparency_settings(TransparencyMode::Floating);
    s.transparency.floating_alpha = 120;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.cmd("toggle-float").unwrap();
    h.click(a);
    assert_eq!(alpha(&h, b), Some(120));
    h.click(b);
    h.cmd("toggle-float").unwrap();
    h.click(a);
    assert_eq!(alpha(&h, b), Some(200), "tiled again");
}

#[test]
fn p1v15_always_on_top_windows_rank_by_focus_among_themselves() {
    let s = transparency_settings(TransparencyMode::Overlap);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let p = h.spawn_with(2, "float.exe", |i| i.flags.topmost = true);
    let q = h.spawn_with(3, "float.exe", |i| {
        i.flags.topmost = true;
        i.rect = Rect::new(300, 200, 400, 300);
    });
    h.click(a);
    assert_eq!(alpha(&h, q), None, "q was focused after p");
    assert_eq!(alpha(&h, p), None, "p still covers a");
    h.click(p);
    h.click(a);
    assert_eq!(alpha(&h, p), None);
    assert_eq!(alpha(&h, q), None, "q still covers a");
    h.assert_consistent();
}

#[test]
fn p1v15_shutdown_restores_front_borders() {
    let mut s = transparency_settings(TransparencyMode::Overlap);
    s.transparency.front_border = true;
    let (mut h, _, b, f) = tiled_pair_and_float(s);
    h.click(b);
    assert_eq!(border(&h, f), Some(BorderKind::Front));
    let shutdown = h.wm.shutdown_effects();
    assert!(shutdown.contains(&Effect::SetBorder { window: f, kind: None }));
}

#[test]
fn p1v15_turning_overlap_off_restores_uniform_alpha() {
    let (mut h, a, b, f) = tiled_pair_and_float(transparency_settings(TransparencyMode::Overlap));
    h.click(b);
    assert_eq!(alpha(&h, f), None);
    h.wm.update_settings(transparency_settings(TransparencyMode::Uniform), h.now).unwrap();
    h.settle();
    assert_eq!((alpha(&h, a), alpha(&h, f)), (Some(200), Some(200)));
    let mut off = transparency_settings(TransparencyMode::Overlap);
    off.transparency.enabled = false;
    h.wm.update_settings(off, h.now).unwrap();
    h.settle();
    assert_eq!((alpha(&h, a), alpha(&h, f)), (None, None));
}

// --------------------------------------------------------------------------------------------
// Fixed findings (P1v15-N1, N2)
// --------------------------------------------------------------------------------------------

/// P1v15-N1 (fixed): a natively maximized tiled window counts at the monitor it covers, not at its
/// tile.
#[test]
fn p1v15_native_maximized_tiled_window_counts_at_the_monitor() {
    let mut s = transparency_settings(TransparencyMode::Overlap);
    s.transparency.front_border = true;
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.click(a);
    // The user maximizes a (double click on its title bar): it covers the whole monitor, b too.
    {
        let o = h.os.get_mut(&a).unwrap();
        o.info.flags.maximized = true;
        o.info.rect = Rect::new(0, 0, 1000, 800);
    }
    let info = h.info(a);
    h.event(Event::WindowStateChanged(info));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(a));
    assert_eq!(h.wm.window_info(a).map(|i| i.rect), Some(Rect::new(0, 0, 1000, 800)));
    assert!(h.os_visible(b), "b stays shown behind the maximized a");
    // A floating window opens in front of a (z-order f > a > b).
    let f = h.spawn(3, "float.exe");
    assert_eq!(h.focused(), Some(f));
    // a covers b completely: the estimate uses the monitor a covers, not its tile.
    assert_eq!(alpha(&h, a), None, "a lies in front of b and stays opaque");
    assert_eq!(border(&h, a), Some(BorderKind::Front), "a gets the front border");
    assert_eq!(alpha(&h, b), Some(200), "b lies behind a");
}

/// P1v15-N2 (fixed): overlapping untiled windows that never had the focus are told apart by the
/// order in which Tessera began to manage them (Windows shows a new window on top).
#[test]
fn p1v15_never_focused_floating_windows_rank_by_management_order() {
    let s = transparency_settings(TransparencyMode::Overlap);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let t = h.spawn(1, "a.exe");
    let f = p1v15_show_unfocused(&mut h, 2, "float.exe", Rect::new(100, 100, 400, 300));
    let g = p1v15_show_unfocused(&mut h, 3, "float.exe", Rect::new(300, 200, 400, 300));
    assert!(matches!(h.wm.locate(f), Some(Location::Floating { .. })));
    assert!(matches!(h.wm.locate(g), Some(Location::Floating { .. })));
    h.click(t);
    assert_eq!(h.focused(), Some(t));
    // t was focused last and counts as above both. g was managed after f and lies in front of it.
    assert_eq!(alpha(&h, g), None, "g lies in front of f");
    assert_eq!(alpha(&h, f), Some(200), "f lies behind g");
    h.click(f);
    h.click(t);
    assert_eq!(alpha(&h, f), None, "f had the focus more recently than g");
    assert_eq!(alpha(&h, g), Some(200));
    // Once one of them had the focus, the estimate separates them.
    h.click(g);
    h.click(t);
    assert_eq!(alpha(&h, g), None, "g lies in front of f");
    assert_eq!(alpha(&h, f), Some(200));
}

// Code review of the pull request (28.11.2026): rectangles of scratchpad and fullscreen windows,
// and windows taken over within one millisecond.

/// Monitor A with nothing yet, monitor B with the tiled window `other` (its focus takes the focus
/// away from monitor A without bringing a window of A to the front).
fn two_monitors(s: WmSettings) -> (Harness, WindowId) {
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    h.cmd("focus-monitor 1").unwrap();
    let other = h.spawn(9, "other.exe");
    assert!(matches!(h.wm.locate(other), Some(Location::Tiled { monitor: 1, .. })), "{:?}", h.wm.locate(other));
    h.cmd("focus-monitor 0").unwrap();
    (h, other)
}

#[test]
fn review_scratchpad_windows_count_where_they_are_shown() {
    let (mut h, other) = two_monitors(transparency_settings(TransparencyMode::Overlap));
    let s = h.spawn(1, "term.exe");
    assert_eq!(h.rect(s), Rect::new(0, 0, 1000, 800), "s fills monitor A");
    h.cmd("send-to-scratchpad").unwrap();
    // A floating window in the corner, outside of where the scratchpad is shown.
    let f = h.spawn_with(2, "float.exe", |i| i.rect = Rect::new(850, 650, 100, 100));
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.rect(s), Rect::new(200, 160, 600, 480));
    assert_eq!(h.foreground, Some(s));
    h.click(other);
    // s does not cover f (its old tile would): it lies in front of nothing.
    assert_eq!(alpha(&h, s), Some(200), "s overlaps nothing where it is shown");
    assert_eq!(alpha(&h, f), Some(200));
    h.assert_consistent();
}

#[test]
fn review_fullscreen_tiled_windows_count_with_the_monitor() {
    let (mut h, other) = two_monitors(transparency_settings(TransparencyMode::Overlap));
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    h.click(a);
    h.toggle_fullscreen(a);
    assert_eq!(h.rect(a), Rect::new(0, 0, 1000, 800));
    // b leaves the screen: only the fullscreen a is left behind f.
    h.user_minimize(b);
    // A floating window over the right half, outside of a's tile.
    let f = h.spawn_with(3, "float.exe", |i| i.rect = Rect::new(600, 100, 300, 300));
    h.click(other);
    assert_eq!(alpha(&h, f), None, "f lies in front of the fullscreen a and stays opaque");
    h.assert_consistent();
}

#[test]
fn review_windows_taken_over_within_one_millisecond_are_ordered() {
    let s = transparency_settings(TransparencyMode::Overlap);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let t = h.spawn(1, "a.exe");
    let mut shown = Vec::new();
    for (id, rect) in [(2, Rect::new(100, 100, 400, 300)), (3, Rect::new(300, 200, 400, 300))] {
        let wid = w(id);
        let info = WindowInfo {
            id: wid,
            pid: id as u32,
            title: format!("float.exe window {id}"),
            class: "AppClass".into(),
            exe: "float.exe".into(),
            path: "C:\\Apps\\float.exe".into(),
            rect,
            flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
            process_started: 0,
        };
        h.os.insert(wid, OsWindow { info, visible: true, minimized: false });
        shown.push(wid);
    }
    // Taken over in the same millisecond (the start-up scan), without the focus.
    for wid in &shown {
        let info = h.info(*wid);
        h.wm.handle_event(Event::WindowShown(info), h.now);
    }
    h.settle();
    h.click(t);
    let (f, g) = (shown[0], shown[1]);
    assert_eq!(alpha(&h, g), None, "g was taken over after f and lies in front of it");
    assert_eq!(alpha(&h, f), Some(200));
}
