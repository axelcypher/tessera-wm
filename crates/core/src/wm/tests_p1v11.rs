// Tests of the phase 1 review, attempt 11 (`docs/reviews/phase-1-attempt-11.md`) and of the
// core part of the phase 3 review, attempt 10, adopted from `review-tests/phase-1-attempt-11.rs`
// (included at the end of `tests.rs`, after `tests_drag.rs`, whose helpers they use).
//
// The reviewer's `p1v11_bug_*` tests failed on `c863fe7` (P1v11-N2: a short-lived window gave
// the focus to a tiled window instead of the floating one that had it; P3v10-N1: a focused
// floating window left the accent on the stack); they are named after what they check now.

/// A short-lived window (`SHORT_LIVED_MS`) gives back the front of its stack and the focus,
/// whichever window of the stack was in front and wherever the focus was.
#[test]
fn p1v11_ok_short_lived_windows_keep_front_and_focus_in_all_variants() {
    // (front window of the stack, focus on the stack or on the other container)
    for (front_main, focus_in_stack) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut h = Harness::new(code_settings(), vec![monitor("A", 0, 1000, 800)]);
        let main = h.spawn(1, "Code.exe");
        let second = h.spawn(2, "Code.exe");
        let other = h.spawn(3, "other.exe");
        h.cmd("move-to-workspace 1").unwrap();
        h.cmd("focus-workspace 1").unwrap();
        h.flush();
        h.click(if front_main { main } else { second });
        h.flush();
        if !focus_in_stack {
            h.click(other);
            h.flush();
        }
        // Long after the windows were managed: they are not short-lived themselves.
        h.now += 5_000;
        let before = code_arrangement(&h);
        let focus = h.focused();
        for k in 0..5u64 {
            let flash = h.spawn(10 + k, "Code.exe");
            assert!(h.wm.is_managed(flash));
            h.destroy(flash);
            h.flush();
            assert_eq!(
                code_arrangement(&h),
                before,
                "front_main {front_main}, focus_in_stack {focus_in_stack}, short-lived window {k}"
            );
            assert_eq!(h.focused(), focus, "front_main {front_main}, focus_in_stack {focus_in_stack}");
        }
    }
}

/// A window the user opens and closes again at once (a new terminal, a tiled dialog of the
/// user's `tile` rule): the focus goes back to the window that had it. A window that lived longer
/// than 1.5 s leaves the focus to the usual neighbour rule (no history lookup).
#[test]
fn p1v11_ok_a_window_closed_at_once_gives_the_focus_back() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(a);
    h.flush();
    h.now += 5_000;
    let d = h.spawn(4, "d.exe");
    assert_eq!(h.focused(), Some(d), "a new window has the focus");
    h.destroy(d);
    h.flush();
    assert_eq!(h.focused(), Some(a), "closed within 1.5 s: back to the window that had the focus");
    let _ = (b, c);
}

/// A window shown at a nonzero position with a 0 x 0 rectangle (sized right after showing) is
/// ignored as "too small", and managed once it is focused or retitled with its real size.
#[test]
fn p1v11_ok_a_window_sized_after_showing_is_managed_on_its_next_activation() {
    let mut h = Harness::single();
    let w = h.spawn_with(1, "late.exe", |i| i.rect = Rect::new(200, 200, 0, 0));
    assert!(!h.wm.is_managed(w), "0 x 0 at (200, 200) is too small");
    h.os.get_mut(&w).unwrap().info.rect = Rect::new(200, 200, 640, 480);
    h.click(w);
    h.flush();
    assert!(h.wm.is_managed(w), "managed on its next activation");
}

/// The rectangle of a minimized window (the iconic rectangle, 160 x 28 at -32000) and an unknown
/// rectangle (all zero) are not "too small": a window hidden by a previous instance with
/// minimize-hiding is judged with them when the session is restored (`adopt`).
#[test]
fn p1v11_ok_iconic_and_unknown_rectangles_are_not_too_small() {
    use crate::rules::{ClassifyOptions, Eligibility, RuleOutcome, classify};
    let opts = ClassifyOptions::default();
    let mut info = h_info("app.exe", Rect::new(-32000, -32000, 160, 28));
    assert_eq!(classify(&info, &RuleOutcome::default(), opts), Eligibility::Tile);
    info.rect = Rect::default();
    assert_eq!(classify(&info, &RuleOutcome::default(), opts), Eligibility::Tile);
    info.rect = Rect::new(-32000, -32000, 7, 28);
    assert!(matches!(classify(&info, &RuleOutcome::default(), opts), Eligibility::Ignore("too small")));
}

fn h_info(exe: &str, rect: Rect) -> WindowInfo {
    WindowInfo {
        id: w(1),
        pid: 1,
        title: format!("{exe} window"),
        class: "AppClass".into(),
        exe: exe.into(),
        path: format!("C:\\Apps\\{exe}"),
        rect,
        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
        process_started: 0,
    }
}

/// Behaviour change of `f5be433` that the changelog does not list: a `tile` rule no longer takes
/// a layered main window (`WS_EX_LAYERED`, e.g. an Electron window with `transparent: true`)
/// without the option `layered`; before, `tile` forced it into the layout.
#[test]
fn p1v11_ok_tile_no_longer_takes_a_layered_window() {
    use crate::rules::{ClassifyOptions, Eligibility, RuleAction, RuleOutcome, classify};
    let mut info = h_info("glass.exe", Rect::new(0, 0, 800, 600));
    info.flags.layered = true;
    let tile = RuleOutcome { action: Some(RuleAction::Tile), ..RuleOutcome::default() };
    assert!(matches!(classify(&info, &tile, ClassifyOptions::default()), Eligibility::Ignore("layered window")));
    let manage = RuleOutcome { action: Some(RuleAction::Manage), ..RuleOutcome::default() };
    assert_eq!(classify(&info, &manage, ClassifyOptions::default()), Eligibility::Tile);
}

/// P3v10-N1: the accent (`active`) stayed on a stack while a floating window of the same
/// workspace had the focus (`Workspace::focused_window` prefers `focused_floating`, the
/// stackbar did not). Two accents looked "focused": the stack's tab and the floating window's
/// border. Now only the floating window shows the focus.
#[test]
fn p1v11_a_focused_floating_window_takes_the_accent_from_the_stack() {
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let _b = h.spawn(2, "b.exe");
    let _c = h.spawn(3, "c.exe");
    h.cmd("stack left").unwrap();
    assert_eq!(h.wm.stackbars().len(), 1);
    assert!(h.wm.stackbars()[0].active);
    let f = h.spawn(4, "f.exe");
    h.cmd("toggle-float").unwrap();
    h.click(f);
    h.flush();
    assert!(matches!(h.wm.locate(f), Some(Location::Floating { .. })), "f floats");
    assert_eq!(h.focused(), Some(f), "the floating window has the focus");
    let _ = a;
    assert!(
        !h.wm.stackbars()[0].active,
        "the stack shows the accent of the focused stack although a floating window has the focus"
    );
}

/// P1v11-N2: a short-lived tiled window that took the focus from a floating window: when it
/// goes away, the focus goes back to the floating window that had it (before, the history lookup
/// of `detach` only looked at tiled windows, as without the short-lived handling, the comparison
/// below).
#[test]
fn p1v11_a_short_lived_window_gives_the_focus_back_to_a_floating_window() {
    // Comparison: the same window, closed after 5 s (no short-lived handling).
    let mut h = Harness::single();
    let _a = h.spawn(1, "a.exe");
    let f = h.spawn(2, "f.exe");
    h.cmd("toggle-float").unwrap();
    h.click(f);
    h.flush();
    h.now += 5_000;
    let d = h.spawn(3, "d.exe");
    h.now += 5_000;
    h.destroy(d);
    h.flush();
    println!("focus after a long-lived window: {:?}", h.focused());
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    let f = h.spawn(2, "f.exe");
    h.cmd("toggle-float").unwrap();
    h.click(f);
    h.flush();
    assert!(matches!(h.wm.locate(f), Some(Location::Floating { .. })));
    h.now += 5_000;
    let d = h.spawn(3, "d.exe");
    assert_eq!(h.focused(), Some(d));
    h.destroy(d);
    h.flush();
    println!("focus after the short-lived window: {:?} (a = {a:?}, f = {f:?})", h.focused());
    assert_eq!(h.focused(), Some(f), "the floating window had the focus before");
}

/// P1v11-N1: the `manage` command names why it does not take a click-through window, a drag
/// image or a window too small to arrange.
#[test]
fn p1v11_the_manage_command_names_why_a_window_is_never_managed() {
    let mut h = Harness::single();
    let _a = h.spawn(1, "a.exe");
    type Case = (u64, fn(&mut WindowInfo), &'static str);
    let cases: [Case; 3] = [
        (2, |i| i.flags.transparent = true, "click-through"),
        (3, |i| i.class = "SysDragImage".into(), "drag image"),
        (4, |i| i.rect = Rect::new(10, 10, 4, 4), "too small"),
    ];
    for (id, set, reason) in cases {
        let x = h.spawn_with(id, "x.exe", set);
        assert!(!h.wm.is_managed(x));
        h.click(x);
        h.flush();
        let err = h.cmd("manage").expect_err("never managed");
        assert!(err.to_string().contains(reason), "{err}");
        assert!(!h.wm.is_managed(x));
    }
}
