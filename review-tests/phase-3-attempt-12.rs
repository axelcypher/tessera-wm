// Review phase 3, attempt 12 (re-check of P3v11-N1 to N3: the reload reports the foreground window
// as focused after offering the unmanaged windows again).
//
// To run: append `include!("../../../../review-tests/phase-3-attempt-12.rs");` to
// `crates/daemon/src/manager/tests.rs` and run
// `cargo test -p tessera-daemon --lib p3v12_`.

const P3V12_LAYERED: &str = "[[rules]]\nexe = \"app.exe\"\noptions = [\"layered\"]\n";

fn p3v12_focus_effects(m: &Manager<Desktop>) -> Vec<Effect> {
    m.platform.applied.iter().filter(|e| matches!(e, Effect::Focus { .. })).cloned().collect()
}

/// The foreground window is on the other monitor than the newly managed window: the focused
/// monitor stays the one of the foreground window, no focus request, `close` acts on the editor.
#[test]
fn p3v12_ok_foreground_on_the_other_monitor() {
    let env = Env::new("p3v12-monitor");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(2);
    let app = d.add(1, "app.exe");
    d.windows.get_mut(&app).unwrap().info.flags.layered = true;
    let x = d.add(2, "x.exe");
    let editor = d.add(3, "editor.exe");
    d.foreground = Some(editor);
    let mut m = env.manager(d);
    m.start();
    raw(&mut m, RawKind::Foreground, editor);
    command(&mut m, "move-to-monitor 1");
    m.platform.foreground = Some(editor);
    raw(&mut m, RawKind::Foreground, editor);
    assert!(m.wm().is_managed(x) && m.wm().is_managed(editor));
    assert_eq!(m.wm().focused_monitor_index(), 1);
    m.platform.applied.clear();
    env.write_config(&format!("{BASE_CONFIG}{P3V12_LAYERED}"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(m.wm().is_managed(app));
    assert!(p3v12_focus_effects(&m).is_empty(), "no focus request: {:?}", p3v12_focus_effects(&m));
    assert_eq!(m.platform.foreground, Some(editor));
    assert_eq!(m.wm().focused_monitor_index(), 1, "the monitor of the foreground window stays focused");
    assert_eq!(m.wm().focused_window(), Some(editor));
    m.platform.applied.clear();
    command(&mut m, "close");
    let closed: Vec<_> = m.platform.applied.iter().filter(|e| matches!(e, Effect::Close(_))).collect();
    assert_eq!(closed, vec![&Effect::Close(editor)]);
}

/// The foreground window is one the user unmanaged. With the default `no-op` window commands are
/// refused; with `unmanaged_window_operation = "op"` they act on "the last managed window", which
/// should stay `x` (the tile the user worked in before) and not become the newly managed window.
/// No focus request either way, the unmanaged window stays unmanaged.
#[test]
fn p3v12_unmanaged_foreground_keeps_the_last_managed_window() {
    let env = Env::new("p3v12-unmanaged");
    let config = format!("{BASE_CONFIG}[general]\nunmanaged_window_operation = \"op\"\n");
    env.write_config(&config);
    let mut d = Desktop::with_monitors(1);
    let app = d.add(1, "app.exe");
    d.windows.get_mut(&app).unwrap().info.flags.layered = true;
    let x = d.add(2, "x.exe");
    let editor = d.add(3, "editor.exe");
    d.foreground = Some(x);
    let mut m = env.manager(d);
    m.start();
    raw(&mut m, RawKind::Foreground, x);
    m.platform.foreground = Some(editor);
    raw(&mut m, RawKind::Foreground, editor);
    command(&mut m, "unmanage");
    // unmanage hands the focus to the next managed window; the user clicks the editor again.
    m.platform.foreground = Some(editor);
    raw(&mut m, RawKind::Foreground, editor);
    assert!(!m.wm().is_managed(editor));
    assert_eq!(m.wm().focused_window(), Some(x), "last managed window before the reload");
    m.platform.applied.clear();
    env.write_config(&format!("{config}{P3V12_LAYERED}"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(m.wm().is_managed(app));
    assert!(!m.wm().is_managed(editor), "unmanaged by the user: stays unmanaged");
    assert!(p3v12_focus_effects(&m).is_empty(), "no focus request: {:?}", p3v12_focus_effects(&m));
    assert_eq!(m.platform.foreground, Some(editor));
    assert_eq!(m.wm().focused_window(), Some(x), "the last managed window stays x");
}

/// The foreground window is itself the newly managed one, and the new rule puts it on workspace 2:
/// it is hidden, and the focus goes to the focused window of the visible workspace (as for a new
/// window a rule moves away), once.
#[test]
fn p3v12_ok_foreground_window_moved_away_by_the_new_rule() {
    let env = Env::new("p3v12-moved");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let editor = d.add(1, "editor.exe");
    let app = d.add(2, "app.exe");
    d.windows.get_mut(&app).unwrap().info.flags.layered = true;
    d.foreground = Some(app);
    let mut m = env.manager(d);
    m.start();
    raw(&mut m, RawKind::Foreground, app);
    assert!(m.wm().is_managed(editor) && !m.wm().is_managed(app));
    m.platform.applied.clear();
    let rules = "[[rules]]\nexe = \"app.exe\"\noptions = [\"layered\"]\nworkspace = \"2\"\n";
    env.write_config(&format!("{BASE_CONFIG}{rules}"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(m.wm().is_managed(app));
    assert!(!m.platform.visible(app), "hidden on workspace 2");
    let focus = p3v12_focus_effects(&m);
    eprintln!("focus effects: {focus:?}");
    assert!(focus.len() <= 1, "at most one focus request: {focus:?}");
    assert_eq!(m.wm().focused_window(), Some(editor));
}
