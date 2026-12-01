// Review tests of phase 16, attempt 2 (`always_on_top` on the current dev state, app groups and
// the `[scratchpad]` options `monitor`, `always_on_top` and `hide_on_focus_loss`).
//
// To run them, include this file at the end of `crates/core/src/wm/tests.rs` (after
// `tests_scratchpad_options.rs`, whose helpers it uses):
//     include!("../../../../review-tests/phase-16-attempt-2.rs");
// and run `cargo test -p tessera-core p16v2`.
//
// `p16v2_bug_*` show findings and fail on the reviewed state (commit 0340d49); the others pass.

fn p16v2_hide_harness() -> Harness {
    scratchpad_options_harness(|s| s.scratchpad.hide_on_focus_loss = true)
}

/// P16v2-M1: Windows Terminal, Explorer, browsers and Electron apps keep all their top-level
/// windows in one process. A second window of the same program, tiled on the workspace, takes
/// the focus: the scratchpad window should hide, it stays shown.
#[test]
fn p16v2_bug_another_window_of_the_same_process_keeps_it_shown() {
    let mut h = p16v2_hide_harness();
    let term = h.spawn(2, "term.exe");
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))));
    // A second, ordinary (not owned) window of the same process: not a scratchpad window.
    let other = h.spawn_with(3, "term-tiled.exe", |i| i.pid = 2);
    assert!(matches!(h.wm.locate(other), Some(Location::Tiled { .. })));
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.foreground, Some(term));
    h.click(other);
    assert_eq!(h.foreground, Some(other));
    assert!(
        !h.os_visible(term),
        "a second managed top-level window of the same process took the focus; the scratchpad window stays shown"
    );
}

/// P16v2-N1: a focus report without window information (a window of Tessera itself, a window
/// that is already gone when the report is read) clears the stored foreground. The next real focus
/// change has no "previous" window any more and does not hide the scratchpad window.
#[test]
fn p16v2_bug_focus_without_information_in_between() {
    let mut h = p16v2_hide_harness();
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.foreground, Some(term));
    // E.g. the tray menu of Tessera (its own process: `window_info` returns None).
    h.event(Event::WindowFocused(None));
    h.click(editor);
    assert_eq!(h.foreground, Some(editor));
    assert!(!h.os_visible(term), "the scratchpad window lost the focus to another app but stays shown");
}

/// P16v2-N2: `toggle-scratchpad` twice in quick succession (hide, show) while the focus report of
/// the window that got the focus after hiding is still queued: the stale report hides the window
/// that was just shown again.
#[test]
fn p16v2_bug_quick_double_toggle_with_a_queued_focus_report() {
    let mut h = p16v2_hide_harness();
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.foreground, Some(term));
    // First press: hidden, the focus goes to the editor (its report is read only later).
    h.tick();
    h.wm.execute(&Command::parse("toggle-scratchpad").unwrap(), h.now).unwrap();
    // Second press before the report: shown again.
    h.tick();
    h.wm.execute(&Command::parse("toggle-scratchpad").unwrap(), h.now).unwrap();
    // Now the editor's activation of the first press arrives.
    let info = h.info(editor);
    h.wm.handle_event(Event::WindowFocused(Some(info)), h.now);
    assert!(
        h.wm.is_desired_visible(term),
        "the user's last action showed the scratchpad window; a stale report hid it again"
    );
}

/// Minimizing the shown scratchpad window, with the focus report before or after the minimize
/// report: restoring it from the taskbar shows it again (in both orders).
#[test]
fn p16v2_minimize_and_restore_in_both_orders() {
    for focus_first in [false, true] {
        let mut h = p16v2_hide_harness();
        let editor = h.spawn(1, "editor.exe");
        let term = h.spawn(2, "term.exe");
        h.cmd("toggle-scratchpad").unwrap();
        assert_eq!(h.foreground, Some(term));
        if focus_first {
            h.os.get_mut(&term).unwrap().minimized = true;
            h.user_minimized.insert(term);
            h.foreground = Some(editor);
            h.event(Event::WindowFocused(Some(h.info(editor))));
            h.event(Event::WindowMinimized(h.info(term)));
        } else {
            h.user_minimize(term);
            h.click(editor);
        }
        assert!(!h.os_visible(term));
        h.user_restore(term);
        assert!(h.os_visible(term), "restored from the taskbar: shown (focus first: {focus_first})");
        assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))));
        h.assert_consistent();
    }
}

/// `focus-window` on a hidden scratchpad window shows it (also with the setting); `focus-app` of
/// another program hides it.
#[test]
fn p16v2_focus_commands() {
    let mut h = p16v2_hide_harness();
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd(&format!("focus-window {}", term.0)).unwrap();
    assert!(h.os_visible(term));
    assert_eq!(h.foreground, Some(term));
    h.cmd("focus-app editor.exe").unwrap();
    assert_eq!(h.foreground, Some(editor));
    assert!(!h.os_visible(term));
    h.assert_consistent();
}

/// Two scratchpad windows of different programs: showing the second with `focus-window` while
/// the first is shown and focused hides the first (only one is shown) and does not hide the second.
#[test]
fn p16v2_two_scratchpad_windows() {
    let mut h = scratchpad_options_harness(|s| {
        s.scratchpad.hide_on_focus_loss = true;
        s.rules.push(scratchpad_rule("notes.exe"));
    });
    h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    let notes = h.spawn(3, "notes.exe");
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term));
    h.cmd(&format!("focus-window {}", notes.0)).unwrap();
    assert!(h.os_visible(notes) && !h.os_visible(term));
    assert_eq!(h.foreground, Some(notes));
    h.assert_consistent();
}

/// `scratchpad.monitor`: while the pinned monitor is disconnected the focused monitor is used;
/// once it is back, the scratchpad window is shown there again.
#[test]
fn p16v2_pinned_monitor_disconnect_and_reconnect() {
    let mut h = scratchpad_options_harness(|s| {
        s.monitors = vec![MonitorSettings::default(), MonitorSettings { name: Some("Right".into()), ..MonitorSettings::default() }];
        s.scratchpad.monitor = Some(MonitorRef::Name("Right".into()));
    });
    h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800)]));
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.rect(term), scratchpad_rect(&h, 0), "B is gone: the focused monitor");
    h.cmd("toggle-scratchpad").unwrap();
    h.event(Event::MonitorsChanged(vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]));
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.rect(term), scratchpad_rect(&h, 1), "B is back: pinned again");
    h.assert_consistent();
}

/// `scratchpad.always_on_top`: a minimized scratchpad window stays on top (it returns to the
/// scratchpad); `toggle-sticky` takes it out of the scratchpad and gives its own state back; a
/// window that was always on top by itself keeps that when it leaves.
#[test]
fn p16v2_always_on_top_minimize_and_leaving() {
    let mut h = scratchpad_options_harness(|s| {
        s.scratchpad.always_on_top = true;
        s.rules.push(scratchpad_rule("pinned.exe"));
    });
    h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    let pinned = h.spawn_with(3, "pinned.exe", |i| i.flags.topmost = true);
    assert!(os_topmost(&h, term) && os_topmost(&h, pinned));
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term));
    h.user_minimize(term);
    assert!(os_topmost(&h, term), "minimized from the scratchpad: still in it");
    h.user_restore(term);
    assert!(h.os_visible(term) && os_topmost(&h, term));
    h.click(term);
    h.cmd("toggle-sticky").unwrap();
    assert!(matches!(h.wm.locate(term), Some(Location::Sticky(_))));
    assert!(!os_topmost(&h, term), "left the scratchpad: its own state back");
    let shutdown = h.wm.shutdown_effects();
    assert!(topmost_requests(&shutdown, pinned).is_empty(), "nothing to give back: {shutdown:?}");
    h.assert_consistent();
}

/// Turning `always_on_top` on with a reload: the windows already in the scratchpad get it.
#[test]
fn p16v2_always_on_top_turned_on_by_reload() {
    let mut h = scratchpad_options_harness(|_| {});
    let term = h.spawn(2, "term.exe");
    assert!(!os_topmost(&h, term));
    let mut s = h.wm.settings.clone();
    s.scratchpad.always_on_top = true;
    let effects = effects_of(&mut h, |wm, now| wm.update_settings(s, now).unwrap());
    assert_eq!(topmost_requests(&effects, term), [true], "{effects:?}");
}

/// The estimate of the windows in front (transparency mode `overlap`) sees a scratchpad window
/// that became always on top in the same pass: it is in front of the tiled window it overlaps.
#[test]
fn p16v2_estimate_in_front_reads_the_new_state() {
    let mut h = scratchpad_options_harness(|s| s.scratchpad.always_on_top = true);
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    h.click(editor);
    let visible: BTreeSet<WindowId> = [editor, term].into_iter().collect();
    let front = h.wm.windows_in_front(&visible);
    assert!(front.contains(&term), "always on top: in front although the editor has the focus: {front:?}");
    assert!(!front.contains(&editor), "{front:?}");
}

// Randomised sessions with the scratchpad options. Oracle (simulated OS and settings only):
// * every managed window in the scratchpad (also minimized from there) is always on top while the
//   setting is on; no other window ever is (none starts always on top);
// * right after another program's window was clicked while the shown scratchpad window had the
//   focus, no scratchpad window is shown (with `hide_on_focus_loss`);
// * after the stop no window is always on top; the invariants hold throughout.

#[derive(Debug, Clone)]
enum P16v2Op {
    Toggle,
    Click(usize),
    SendToScratchpad(usize),
    Minimize(usize),
    Restore(usize),
    Sticky(usize),
    Reload(bool, bool),
    FocusWindow(usize),
}

fn p16v2_op() -> impl Strategy<Value = P16v2Op> {
    let i = 0usize..4;
    prop_oneof![
        3 => Just(P16v2Op::Toggle),
        3 => i.clone().prop_map(P16v2Op::Click),
        1 => i.clone().prop_map(P16v2Op::SendToScratchpad),
        1 => i.clone().prop_map(P16v2Op::Minimize),
        1 => i.clone().prop_map(P16v2Op::Restore),
        1 => i.clone().prop_map(P16v2Op::Sticky),
        1 => (any::<bool>(), any::<bool>()).prop_map(|(a, b)| P16v2Op::Reload(a, b)),
        2 => i.prop_map(P16v2Op::FocusWindow),
    ]
}

fn p16v2_run(ops: &[P16v2Op]) {
    let (mut on_top, mut hide) = (true, true);
    let mut h = scratchpad_options_harness(|s| {
        s.scratchpad.always_on_top = on_top;
        s.scratchpad.hide_on_focus_loss = hide;
        s.rules.push(scratchpad_rule("notes.exe"));
    });
    let ids = [h.spawn(1, "editor.exe"), h.spawn(2, "term.exe"), h.spawn(3, "notes.exe"), h.spawn(4, "browser.exe")];
    for op in ops {
        h.now += 1_000;
        let mut clicked_other = false;
        match *op {
            P16v2Op::Toggle => {
                let _ = h.cmd("toggle-scratchpad");
            }
            P16v2Op::Click(i) => {
                if h.os_visible(ids[i]) {
                    // Only a loss when the shown scratchpad window had the focus.
                    let had_focus = h.wm.scratchpad_visible.is_some() && h.wm.scratchpad_visible == h.foreground;
                    h.click(ids[i]);
                    clicked_other = had_focus && !h.wm.scratchpad.contains(&ids[i]);
                }
            }
            P16v2Op::SendToScratchpad(i) => {
                if h.os_visible(ids[i]) {
                    h.click(ids[i]);
                    let _ = h.cmd("send-to-scratchpad");
                }
            }
            P16v2Op::Minimize(i) => {
                if h.os_visible(ids[i]) {
                    h.user_minimize(ids[i]);
                }
            }
            P16v2Op::Restore(i) => {
                if h.os.get(&ids[i]).is_some_and(|o| o.minimized) && h.user_minimized.contains(&ids[i]) {
                    h.user_restore(ids[i]);
                }
            }
            P16v2Op::Sticky(i) => {
                if h.os_visible(ids[i]) {
                    h.click(ids[i]);
                    let _ = h.cmd("toggle-sticky");
                }
            }
            P16v2Op::Reload(a, b) => {
                on_top = a;
                hide = b;
                let mut s = h.wm.settings.clone();
                s.scratchpad.always_on_top = a;
                s.scratchpad.hide_on_focus_loss = b;
                let _ = effects_of(&mut h, |wm, now| wm.update_settings(s, now).unwrap());
            }
            P16v2Op::FocusWindow(i) => {
                let _ = h.cmd(&format!("focus-window {}", ids[i].0));
            }
        }
        h.flush();
        for &id in &ids {
            let in_pad = h.wm.in_scratchpad(id) && h.wm.is_managed(id);
            let top = os_topmost(&h, id);
            assert_eq!(top, on_top && in_pad, "window {id} after {op:?} (in scratchpad: {in_pad})");
        }
        if hide && clicked_other {
            for &id in &ids {
                if h.wm.scratchpad.contains(&id) {
                    assert!(!h.os_visible(id), "scratchpad window {id} still shown after {op:?}");
                }
            }
        }
        h.assert_consistent();
    }
    for e in h.wm.shutdown_effects() {
        if let Effect::SetTopmost { window, topmost } = e
            && let Some(o) = h.os.get_mut(&window)
        {
            o.info.flags.topmost = topmost;
        }
    }
    let left: Vec<WindowId> = ids.iter().copied().filter(|id| os_topmost(&h, *id)).collect();
    assert!(left.is_empty(), "still always on top after the stop: {left:?}");
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn p16v2_random_scratchpad_sessions(ops in proptest::collection::vec(p16v2_op(), 1..40)) {
        p16v2_run(&ops);
    }
}
