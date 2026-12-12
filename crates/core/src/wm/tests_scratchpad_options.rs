// `[scratchpad]`: `always_on_top`, `monitor` and `hide_on_focus_loss` (user request of
// 2026-12-01), and `always_on_top` in app groups. Included by tests.rs (the tests use its private
// Harness). Run them with `cargo test -p tessera-core scratchpad_options`.

fn scratchpad_options_harness(f: impl FnOnce(&mut WmSettings)) -> Harness {
    let mut s = settings();
    s.rules = vec![scratchpad_rule("term.exe")];
    f(&mut s);
    Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)])
}

/// The rectangle of a scratchpad window without a geometry on monitor `mi`.
fn scratchpad_rect(h: &Harness, mi: usize) -> Rect {
    let area = h.wm.monitor_area(mi);
    let s = &h.wm.settings.scratchpad;
    area.centered(s.width.resolve(area.width), s.height.resolve(area.height))
}

/// `scratchpad.always_on_top`: the windows of the scratchpad are always on top while they are in
/// it (shown or hidden); turning the setting off gives them their own state back, and other
/// windows are never touched.
#[test]
fn scratchpad_options_always_on_top_while_in_the_scratchpad() {
    let mut h = scratchpad_options_harness(|s| s.scratchpad.always_on_top = true);
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))));
    assert!(os_topmost(&h, term), "set while hidden, so that it is on top when shown");
    assert!(!os_topmost(&h, editor));
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term) && os_topmost(&h, term));
    h.click(editor);
    assert!(h.os_visible(term) && os_topmost(&h, term), "stays on top of the focused window");
    assert!(!os_topmost(&h, editor));

    // A window sent to the scratchpad by command gets it too.
    h.click(editor);
    h.cmd("send-to-scratchpad").unwrap();
    assert!(os_topmost(&h, editor));

    let mut s = h.wm.settings.clone();
    s.scratchpad.always_on_top = false;
    let effects = effects_of(&mut h, |wm, now| wm.update_settings(s, now).unwrap());
    assert_eq!(topmost_requests(&effects, term), [false], "{effects:?}");
    assert_eq!(topmost_requests(&effects, editor), [false], "{effects:?}");
    assert!(!os_topmost(&h, term) && !os_topmost(&h, editor));
    h.assert_consistent();
}

/// A window that leaves the scratchpad (here: Tessera releases it) gets its own state back; an
/// `always_on_top = false` rule of the window wins over the setting.
#[test]
fn scratchpad_options_always_on_top_gives_back_and_loses_to_the_rule() {
    let mut h = scratchpad_options_harness(|s| {
        s.scratchpad.always_on_top = true;
        s.rules.push(Rule { always_on_top: Some(false), ..scratchpad_rule("quiet.exe") });
    });
    let term = h.spawn(1, "term.exe");
    let quiet = h.spawn(2, "quiet.exe");
    assert!(matches!(h.wm.locate(quiet), Some(Location::Scratchpad(_))));
    assert!(os_topmost(&h, term));
    assert!(!os_topmost(&h, quiet), "the window's rule wins");
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term));
    let effects = effects_of(&mut h, |wm, now| wm.execute(&Command::parse("unmanage").unwrap(), now).unwrap());
    assert!(!h.wm.is_managed(term));
    assert_eq!(topmost_requests(&effects, term), [false], "released: its own state is back: {effects:?}");
    assert!(!os_topmost(&h, term));
    assert!(topmost_requests(&h.wm.shutdown_effects(), term).is_empty(), "nothing left to give back");
}

/// Stopping Tessera gives the windows of the scratchpad their own state back.
#[test]
fn scratchpad_options_always_on_top_is_given_back_at_shutdown() {
    let mut h = scratchpad_options_harness(|s| s.scratchpad.always_on_top = true);
    let term = h.spawn(1, "term.exe");
    assert!(os_topmost(&h, term));
    assert_eq!(topmost_requests(&h.wm.shutdown_effects(), term), [false]);
}

/// `scratchpad.monitor` shows the scratchpad window on that monitor (by name or index), whichever
/// monitor has the focus; a monitor that does not exist falls back to the focused one.
#[test]
fn scratchpad_options_monitor_pins_the_window() {
    let named = |s: &mut WmSettings| {
        s.monitors = vec![MonitorSettings::default(), MonitorSettings { name: Some("Right".into()), ..MonitorSettings::default() }];
        s.scratchpad.monitor = Some(MonitorRef::Name("right".into()));
    };
    let mut h = scratchpad_options_harness(named);
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    assert_eq!(h.wm.focused_monitor, 0);
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.rect(term), scratchpad_rect(&h, 1), "on the pinned monitor, not the focused one");
    assert_eq!(h.foreground, Some(term));
    h.cmd("toggle-scratchpad").unwrap();
    h.click(editor);
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.rect(term), scratchpad_rect(&h, 1), "shown there again");
    h.assert_consistent();

    let mut h = scratchpad_options_harness(|s| s.scratchpad.monitor = Some(MonitorRef::Index(1)));
    h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.rect(term), scratchpad_rect(&h, 1));

    let mut h = scratchpad_options_harness(|s| s.scratchpad.monitor = Some(MonitorRef::Index(5)));
    h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.rect(term), scratchpad_rect(&h, 0), "no monitor 5: the focused monitor");

    // Without the setting the focused monitor, as before.
    let mut h = scratchpad_options_harness(|_| {});
    h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.rect(term), scratchpad_rect(&h, 0));
}

/// `scratchpad.hide_on_focus_loss`: the shown scratchpad window hides when a window of another
/// application gets the focus; it keeps its place, so `toggle-scratchpad` shows it again.
#[test]
fn scratchpad_options_hide_on_focus_loss() {
    let mut h = scratchpad_options_harness(|s| s.scratchpad.hide_on_focus_loss = true);
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term));
    assert_eq!(h.foreground, Some(term));
    h.click(editor);
    assert!(!h.os_visible(term), "hidden when another app got the focus");
    assert!(matches!(h.wm.locate(term), Some(Location::Scratchpad(_))), "still in the scratchpad");
    assert_eq!(h.focused(), Some(editor), "the focus stays with the window that took it");
    assert!(h.os_visible(editor));
    h.assert_consistent();
    h.cmd("toggle-scratchpad").unwrap();
    assert!(h.os_visible(term), "toggle-scratchpad shows it again");
    assert_eq!(h.foreground, Some(term));
    // Hiding it with toggle-scratchpad still works.
    h.cmd("toggle-scratchpad").unwrap();
    assert!(!h.os_visible(term));
    h.assert_consistent();
}

/// A window of the scratchpad window's own application (a dialog) keeps it shown; so does a
/// focus report that arrives before the scratchpad window had the focus.
#[test]
fn scratchpad_options_hide_on_focus_loss_spares_its_own_app_and_stale_reports() {
    let mut h = scratchpad_options_harness(|s| s.scratchpad.hide_on_focus_loss = true);
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    let dialog = h.spawn_with(3, "term.exe", |i| {
        i.pid = 2;
        i.flags.owned = true;
        i.title = "Settings".into();
    });
    h.click(dialog);
    assert_eq!(h.foreground, Some(dialog));
    assert!(h.os_visible(term), "a window of its own app keeps it shown");
    h.click(term);
    h.click(editor);
    assert!(!h.os_visible(term), "another app: hidden");

    // An activation of the editor that Windows reports after toggle-scratchpad showed the window
    // but before it had the focus is no loss.
    h.tick();
    h.wm.execute(&Command::parse("toggle-scratchpad").unwrap(), h.now).unwrap();
    let info = h.info(editor);
    h.wm.handle_event(Event::WindowFocused(Some(info)), h.now);
    h.settle();
    assert!(h.os_visible(term), "a stale report does not hide it");
    assert_eq!(h.foreground, Some(term));
    h.assert_consistent();
}

/// P16v2-M1: Explorer's desktop and taskbar belong to `explorer.exe` like its folder windows: a
/// click on them hides a folder window shown from the scratchpad. An unmanaged popup of the same
/// process (a flyout, not owned) keeps it shown.
#[test]
fn scratchpad_options_hide_on_focus_loss_desktop_and_popups_of_the_same_process() {
    let mut h = scratchpad_options_harness(|s| {
        s.scratchpad.hide_on_focus_loss = true;
        s.rules.push(scratchpad_rule("explorer.exe"));
    });
    h.spawn(1, "editor.exe");
    let folder = h.spawn(2, "explorer.exe");
    let flyout = h.spawn_with(3, "explorer.exe", |i| {
        i.pid = 2;
        i.flags.tool_window = true;
        i.class = "FlyoutClass".into();
    });
    assert!(!h.wm.is_managed(flyout), "a tool window is not managed");
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.foreground, Some(folder));
    h.click(flyout);
    assert!(h.os_visible(folder), "an unmanaged popup of its own process keeps it shown");
    h.click(folder);
    let desktop = h.spawn_with(4, "explorer.exe", |i| {
        i.pid = 2;
        i.class = "Progman".into();
    });
    assert!(!h.wm.is_managed(desktop));
    h.click(desktop);
    assert!(!h.os_visible(folder), "a click on the desktop hides it");
    h.assert_consistent();
}

/// P16v2 re-check: Windows may report the activation of a scratchpad window restored from the
/// taskbar, or back from another virtual desktop, before the restore or uncloak report. It still
/// counts as focused since being shown: the next focus loss hides it.
#[test]
fn scratchpad_options_hide_on_focus_loss_with_the_focus_report_first() {
    // Restored from the taskbar.
    let mut h = scratchpad_options_harness(|s| s.scratchpad.hide_on_focus_loss = true);
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    h.user_minimize(term);
    h.click(editor);
    assert!(!h.os_visible(term));
    h.os.get_mut(&term).unwrap().minimized = false;
    h.user_minimized.remove(&term);
    h.foreground = Some(term);
    h.event(Event::WindowFocused(Some(h.info(term))));
    h.event(Event::WindowRestored(h.info(term)));
    assert!(h.os_visible(term), "restored from the taskbar: shown");
    assert_eq!(h.foreground, Some(term));
    h.click(editor);
    assert!(!h.os_visible(term), "restored: hidden at the next focus loss");
    h.assert_consistent();

    // Back from another virtual desktop.
    h.cmd("toggle-scratchpad").unwrap();
    assert_eq!(h.foreground, Some(term));
    rv4_cloak(&mut h, term);
    assert!(h.wm.windows.get(&term).is_some_and(|m| m.parked.is_some()), "parked on the other desktop");
    h.os.get_mut(&term).unwrap().info.flags.cloaked = false;
    h.foreground = Some(term);
    h.event(Event::WindowFocused(Some(h.info(term))));
    rv4_uncloak(&mut h, term);
    assert!(h.os_visible(term), "back from the other desktop: shown");
    assert_eq!(h.foreground, Some(term));
    h.click(editor);
    assert!(!h.os_visible(term), "back from the other desktop: hidden at the next focus loss");
    h.assert_consistent();
}

/// Without `hide_on_focus_loss` the scratchpad window stays shown behind the focused window (the
/// behaviour so far).
#[test]
fn scratchpad_options_stay_shown_without_hide_on_focus_loss() {
    let mut h = scratchpad_options_harness(|_| {});
    let editor = h.spawn(1, "editor.exe");
    let term = h.spawn(2, "term.exe");
    h.cmd("toggle-scratchpad").unwrap();
    h.click(editor);
    assert!(h.os_visible(term));
    assert!(!os_topmost(&h, term), "not always on top without the setting");
    h.assert_consistent();
}

/// `always_on_top` in an app group: the windows of every app of the group; an app's own rule wins
/// over its group.
#[test]
fn scratchpad_options_always_on_top_in_app_groups() {
    let group = Rule {
        name: Some("Players".into()),
        apps: vec![AppMatch::Exe("mpv.exe".into()), AppMatch::Exe("vlc.exe".into())],
        always_on_top: Some(true),
        ..Rule::default()
    };
    let mut h = on_top_harness(vec![group, on_top_rule("vlc.exe", false)]);
    let (mpv, effects) = show_capturing(&mut h, 1, "mpv.exe", |_| {});
    assert_eq!(topmost_requests(&effects, mpv), [true], "{effects:?}");
    let (vlc, effects) = show_capturing(&mut h, 2, "vlc.exe", |i| i.flags.topmost = true);
    assert_eq!(topmost_requests(&effects, vlc), [false], "the app's own rule wins: {effects:?}");
    let (other, effects) = show_capturing(&mut h, 3, "other.exe", |_| {});
    assert!(topmost_requests(&effects, other).is_empty(), "{effects:?}");
    assert!(os_topmost(&h, mpv) && !os_topmost(&h, vlc) && !os_topmost(&h, other));
}
