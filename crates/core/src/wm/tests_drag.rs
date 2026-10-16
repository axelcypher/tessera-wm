// VS Code's stack flickered while a tab was dragged (user report of 2026-10-17): the rule of the
// user (`exe = "Code.exe"`, `workspace = "Code"`, `action = "tile"`, `stack = "Code"` on a
// workspace with the scrolling layout) forced management, so the drag image of the shell
// (`SysDragImage`: layered, click-through, a tool window without a title) was tiled into the
// stack and taken out again many times per second. Included at the end of `tests.rs`.

/// The settings of the report: the workspace "Code" (scrolling) next to "main".
fn code_settings() -> WmSettings {
    let mut s = settings();
    s.monitors = vec![MonitorSettings {
        workspaces: vec![
            WorkspaceSettings::named("main"),
            WorkspaceSettings { layout: Some(Layout::Scrolling), ..WorkspaceSettings::named("Code") },
        ],
        ..MonitorSettings::default()
    }];
    s.rules = vec![Rule {
        workspace: Some(WorkspaceRef::Name("Code".into())),
        action: Some(RuleAction::Tile),
        ..stack_rule("Code.exe", "Code")
    }];
    s
}

/// The drag image of an OLE drag (the shell's drag-image manager).
fn drag_image(i: &mut WindowInfo) {
    i.class = "SysDragImage".into();
    i.title = String::new();
    i.rect = Rect::new(300, 200, 240, 36);
    (i.flags.layered, i.flags.transparent, i.flags.tool_window, i.flags.topmost) = (true, true, true, true);
    (i.flags.caption, i.flags.resizable, i.flags.popup) = (false, false, true);
}

/// The arrangement of the "Code" workspace: its stacks with their front windows, the focused
/// container and the rectangles of the windows.
type Arrangement = (Vec<(Vec<WindowId>, WindowId)>, usize, Vec<Rect>);

fn code_arrangement(h: &Harness) -> Arrangement {
    let ws = &h.wm.monitors()[0].workspaces[1];
    let stacks = ws.containers().iter().map(|c| (c.windows().to_vec(), c.focused_window())).collect();
    let rects = ws.containers().iter().flat_map(|c| c.windows().to_vec()).map(|w| h.rect(w)).collect();
    (stacks, ws.focused_index(), rects)
}

/// The user's rule: VS Code's windows join their stack on "Code"; its drag image stays
/// unmanaged, also when it appears and goes away 20 times during a drag, and the stack, its
/// front window and the layout stay as they were.
#[test]
fn the_drag_image_of_vs_code_stays_out_of_its_stack() {
    let mut h = Harness::new(code_settings(), vec![monitor("A", 0, 1000, 800)]);
    let main = h.spawn(1, "Code.exe");
    let second = h.spawn(2, "Code.exe");
    let terminal = h.spawn(3, "terminal.exe");
    assert_eq!(h.workspace_of(main), Some((0, 1)));
    assert_eq!(h.workspace_of(second), Some((0, 1)));
    assert_eq!(containers(&h, 0, 1), [vec![main, second]], "the group's stack");
    h.cmd("focus-workspace 1").unwrap();
    h.flush();
    h.click(second);
    h.flush();
    assert_eq!(h.focused(), Some(second), "the front window of the stack");
    let before = code_arrangement(&h);
    let _ = terminal;
    for k in 0..20u64 {
        let image = h.spawn_with(10 + k, "Code.exe", drag_image);
        assert!(!h.wm.is_managed(image), "drag image {k} is managed");
        assert_eq!(h.rect(image), Rect::new(300, 200, 240, 36), "drag image {k} was moved");
        h.destroy(image);
    }
    h.flush();
    assert_eq!(code_arrangement(&h), before, "the drag changed the stack or the layout");
    assert_eq!(h.focused(), Some(second));
}

/// A short-lived window that the heuristics do take (an ordinary window of VS Code that goes
/// away at once, 20 times): it joins the stack in front for a moment, and when it goes away the
/// stack shows the window it showed before, with the same focus and layout.
#[test]
fn short_lived_windows_do_not_reorder_the_stack() {
    let mut h = Harness::new(code_settings(), vec![monitor("A", 0, 1000, 800)]);
    let main = h.spawn(1, "Code.exe");
    let second = h.spawn(2, "Code.exe");
    let other = h.spawn(3, "other.exe");
    h.cmd("move-to-workspace 1").unwrap();
    h.cmd("focus-workspace 1").unwrap();
    h.flush();
    h.click(other);
    h.flush();
    assert_eq!(h.workspace_of(other), Some((0, 1)));
    assert_eq!(h.focused(), Some(other), "focus outside the stack");
    let before = code_arrangement(&h);
    for k in 0..20u64 {
        let flash = h.spawn(10 + k, "Code.exe");
        assert!(h.wm.is_managed(flash));
        h.destroy(flash);
        h.flush();
        assert_eq!(code_arrangement(&h), before, "after short-lived window {k}");
    }
    assert_eq!(h.focused(), Some(other));
    assert_eq!(containers(&h, 0, 1)[0], [main, second], "the group's stack");
}

/// `tile` does not force management, `manage` does, but never for a click-through window, a
/// drag image or a window too small to arrange.
#[test]
fn manage_forces_but_never_click_through_windows() {
    let manage = |exe: &str| Rule { exe: Some(Matcher::Equals(exe.into())), action: Some(RuleAction::Manage), ..Rule::default() };
    let mut s = settings();
    s.rules = vec![manage("tool.exe"), manage("overlay.exe"), manage("Code.exe"), manage("tiny.exe")];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let tool = h.spawn_with(1, "tool.exe", |i| i.flags.tool_window = true);
    assert!(h.wm.is_managed(tool), "manage takes a tool window");
    let overlay = h.spawn_with(2, "overlay.exe", |i| (i.flags.layered, i.flags.transparent) = (true, true));
    assert!(!h.wm.is_managed(overlay), "a click-through overlay");
    let only_transparent = h.spawn_with(3, "overlay.exe", |i| i.flags.transparent = true);
    assert!(!h.wm.is_managed(only_transparent), "WS_EX_TRANSPARENT alone");
    let image = h.spawn_with(4, "Code.exe", drag_image);
    assert!(!h.wm.is_managed(image), "the drag image");
    let tiny = h.spawn_with(5, "tiny.exe", |i| i.rect = Rect::new(10, 10, 4, 4));
    assert!(!h.wm.is_managed(tiny), "a window of 4 x 4 pixels");
    // `tile` alone: the tool window stays unmanaged, an ordinary window is tiled.
    let mut s = settings();
    s.rules = vec![Rule { exe: Some(Matcher::Equals("tool.exe".into())), action: Some(RuleAction::Tile), ..Rule::default() }];
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let tool = h.spawn_with(1, "tool.exe", |i| i.flags.tool_window = true);
    assert!(!h.wm.is_managed(tool), "tile does not force management");
    let main = h.spawn(2, "tool.exe");
    assert!(matches!(h.wm.locate(main), Some(Location::Tiled { .. })));
}
