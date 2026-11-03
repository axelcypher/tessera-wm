//! Tests of the review of phase 3, attempt 11 (`docs/reviews/phase-3-attempt-11.md`), adopted from
//! `review-tests/phase-3-attempt-11.rs`: changed `[[rules]]` apply to open windows. This is a child
//! module of `manager::tests`.

use super::*;

/// Desktop with a managed editor (foreground) and an open layered window the heuristics ignore.
fn p3v11_desktop() -> (Desktop, WindowId, WindowId) {
    let mut d = Desktop::with_monitors(1);
    let app = d.add(1, "app.exe");
    d.windows.get_mut(&app).unwrap().info.flags.layered = true;
    let editor = d.add(2, "editor.exe");
    d.foreground = Some(editor);
    (d, app, editor)
}

const P3V11_LAYERED: &str = "[[rules]]\nexe = \"app.exe\"\noptions = [\"layered\"]\n";

/// P3v11-N1: the reload manages the open window without a focus request (the foreground window
/// stays the editor). The focus in the tree moved to the newly managed window, so the next window
/// command (`close`, `move`, ...) acted on it instead of on the editor; now it stays on the editor.
#[test]
fn p3v11_reload_keeps_the_focus_of_commands_on_the_foreground_window() {
    let env = Env::new("p3v11-focus");
    env.write_config(BASE_CONFIG);
    let (d, app, editor) = p3v11_desktop();
    let mut m = env.manager(d);
    m.start();
    raw(&mut m, RawKind::Foreground, editor);
    assert!(m.wm().is_managed(editor) && !m.wm().is_managed(app));
    assert_eq!(m.wm().focused_window(), Some(editor));
    m.platform.applied.clear();
    env.write_config(&format!("{BASE_CONFIG}{P3V11_LAYERED}"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(m.wm().is_managed(app));
    let focus: Vec<_> = m.platform.applied.iter().filter(|e| matches!(e, Effect::Focus { .. })).collect();
    assert!(focus.is_empty(), "no focus change: {focus:?}");
    assert_eq!(m.platform.foreground, Some(editor));
    m.platform.applied.clear();
    command(&mut m, "close");
    let closed: Vec<_> = m.platform.applied.iter().filter(|e| matches!(e, Effect::Close(_))).collect();
    assert_eq!(closed, vec![&Effect::Close(editor)], "close acts on the window the user works in");
    assert_eq!(m.wm().focused_window(), Some(editor), "the tree keeps the focus on the editor");
}

/// Minimized and cloaked (other virtual desktop) windows are not offered by the reload; they are
/// managed when they come back (restore, uncloak).
#[test]
fn p3v11_ok_minimized_and_cloaked_windows_wait_until_they_come_back() {
    let env = Env::new("p3v11-min-cloak");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    let min = d.add(1, "app.exe");
    let cloaked = d.add(2, "app.exe");
    for (w, minimized) in [(min, true), (cloaked, false)] {
        let f = &mut d.windows.get_mut(&w).unwrap().info.flags;
        f.layered = true;
        f.minimized = minimized;
        f.cloaked = !minimized;
    }
    let editor = d.add(3, "editor.exe");
    d.foreground = Some(editor);
    let mut m = env.manager(d);
    m.start();
    env.write_config(&format!("{BASE_CONFIG}{P3V11_LAYERED}"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(!m.wm().is_managed(min), "minimized: waits for the restore");
    assert!(!m.wm().is_managed(cloaked), "cloaked: waits for its return");
    m.platform.windows.get_mut(&min).unwrap().info.flags.minimized = false;
    raw(&mut m, RawKind::MinimizeEnd, min);
    assert!(m.wm().is_managed(min));
    m.platform.windows.get_mut(&cloaked).unwrap().info.flags.cloaked = false;
    raw(&mut m, RawKind::Uncloaked, cloaked);
    assert!(m.wm().is_managed(cloaked));
}

/// A new rule with a workspace moves the open window there (hidden) and leaves the focus alone.
#[test]
fn p3v11_ok_rule_with_a_workspace_moves_the_open_window_without_the_focus() {
    let env = Env::new("p3v11-workspace");
    env.write_config(BASE_CONFIG);
    let (d, app, editor) = p3v11_desktop();
    let mut m = env.manager(d);
    m.start();
    raw(&mut m, RawKind::Foreground, editor);
    let rules = "[[rules]]\nexe = \"app.exe\"\noptions = [\"layered\"]\nworkspace = \"2\"\n";
    env.write_config(&format!("{BASE_CONFIG}{rules}"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(m.wm().is_managed(app));
    assert!(!m.platform.visible(app), "hidden on workspace 2");
    assert_eq!(m.platform.foreground, Some(editor));
    assert!(m.platform.visible(editor));
}

/// The rescan runs only when the rules changed: a reload with other changes does not look at the
/// unmanaged windows. A new `ignore` rule for an unmanaged window does not manage it either.
#[test]
fn p3v11_ok_rescan_only_after_changed_rules() {
    let env = Env::new("p3v11-cost");
    env.write_config(BASE_CONFIG);
    let (d, app, _editor) = p3v11_desktop();
    let mut m = env.manager(d);
    m.start();
    // The window loses the style without an event Tessera listens to.
    m.platform.windows.get_mut(&app).unwrap().info.flags.layered = false;
    env.write_config(&format!("{BASE_CONFIG}[general]\nfloat_non_resizable = true\n"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(!m.wm().is_managed(app), "rules unchanged: no rescan");
    env.write_config(&format!(
        "{BASE_CONFIG}[general]\nfloat_non_resizable = true\n[[rules]]\nexe = \"app.exe\"\naction = \"ignore\"\n"
    ));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(!m.wm().is_managed(app), "an ignore rule keeps it unmanaged");
    env.write_config(&format!("{BASE_CONFIG}[general]\nfloat_non_resizable = true\n"));
    m.handle(Msg::ConfigChanged);
    m.flush();
    assert!(m.wm().is_managed(app), "removing the ignore rule manages it");
}

/// P3v11-N2 (documented): the runtime rule `identify-layered-application` (and `manage-rule`) does not manage
/// the open window, unlike the same rule in the configuration; it is managed only at its next
/// activation. A window the user unmanaged stays unmanaged on that way as well.
#[test]
fn p3v11_finding_runtime_rule_does_not_manage_the_open_window() {
    let env = Env::new("p3v11-runtime");
    env.write_config(BASE_CONFIG);
    let (d, app, editor) = p3v11_desktop();
    let mut m = env.manager(d);
    m.start();
    raw(&mut m, RawKind::Foreground, editor);
    command(&mut m, "unmanage");
    assert!(!m.wm().is_managed(editor));
    command(&mut m, "identify-layered-application exe app.exe");
    command(&mut m, "manage-rule exe editor.exe");
    assert!(!m.wm().is_managed(app), "runtime rule: open window not offered again");
    m.platform.foreground = Some(app);
    raw(&mut m, RawKind::Foreground, app);
    assert!(m.wm().is_managed(app), "managed at its next activation");
    m.platform.foreground = Some(editor);
    raw(&mut m, RawKind::Foreground, editor);
    assert!(!m.wm().is_managed(editor), "unmanaged by the user: stays unmanaged");
}
