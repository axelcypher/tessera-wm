// Tests of the phase 1 review, attempt 15 (addendum: transparency modes and the border of
// windows in front, commit e24ea76). To run them, append this file to the end of
// `crates/core/src/wm/tests_transparency.rs` (it uses its helpers `transparency_settings`,
// `tiled_pair_and_float`, `alpha` and `border`), e.g. with
// `include!("/path/to/review-tests/phase-1-attempt-15.rs");`.
//
// Tests named `p1v15_finding_*` pin the behaviour described in a finding of the report (they pass
// with the reviewed code and have to be turned around once the finding is fixed).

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
// Findings
// --------------------------------------------------------------------------------------------

/// P1v15-N1: a natively maximized tiled window counts at its tile, not at the monitor it covers.
#[test]
fn p1v15_finding_native_maximized_tiled_window_counts_at_its_tile() {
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
    // a covers b completely, but the estimate uses a's tile (0,0 500x800), which does not touch
    // b's tile: a counts as "in front of nothing" and becomes transparent, b shines through it.
    assert_eq!(alpha(&h, a), Some(200), "finding: a lies in front of b but is transparent");
    assert_eq!(border(&h, a), Some(BorderKind::Unfocused), "finding: no front border for a");
}

/// P1v15-N2: overlapping untiled windows that never had the focus have the same rank; neither
/// counts as in front, both become transparent (the original problem of the user report).
#[test]
fn p1v15_finding_never_focused_floating_windows_tie() {
    let s = transparency_settings(TransparencyMode::Overlap);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let t = h.spawn(1, "a.exe");
    let f = p1v15_show_unfocused(&mut h, 2, "float.exe", Rect::new(100, 100, 400, 300));
    let g = p1v15_show_unfocused(&mut h, 3, "float.exe", Rect::new(300, 200, 400, 300));
    assert!(matches!(h.wm.locate(f), Some(Location::Floating { .. })));
    assert!(matches!(h.wm.locate(g), Some(Location::Floating { .. })));
    h.click(t);
    assert_eq!(h.focused(), Some(t));
    // t was focused last and counts as above both. f and g overlap each other as well, and in
    // reality one of them lies in front of the other; with the same rank neither counts as in
    // front, so both get alpha where they overlap.
    assert_eq!(alpha(&h, f), Some(200), "finding: f and g overlap, neither counts as in front");
    assert_eq!(alpha(&h, g), Some(200), "finding: f and g overlap, neither counts as in front");
    // Once one of them had the focus, the estimate separates them.
    h.click(g);
    h.click(t);
    assert_eq!(alpha(&h, g), None, "g lies in front of f");
    assert_eq!(alpha(&h, f), Some(200));
}
