//! The command language shared by the CLI (`tesserac`), hotkeys, the bar and the IPC protocol.
//!
//! Command names are komorebic compatible, so `komorebic focus left` becomes
//! `tesserac focus left`. Commands serialize to and from their textual form.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::geometry::{Direction, Sides};
use crate::layout::{FlipAxis, Layout};
use crate::settings::CrossMonitorMove;
use crate::window::WindowId;

/// Direction of a cycle operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cycle {
    /// Forward (towards higher indices).
    Next,
    /// Backward (towards lower indices).
    Previous,
}

impl Cycle {
    /// Applies the cycle to an index in `0..len`, wrapping around.
    #[must_use]
    pub const fn apply(self, index: usize, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        match self {
            Self::Next => (index + 1) % len,
            Self::Previous => (index + len - 1) % len,
        }
    }
}

/// The window property a runtime rule matches (komorebic identifier kinds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleField {
    /// Executable name, matched exactly (case-insensitive).
    Exe,
    /// Window class, matched at the start or the end (komorebi's legacy matching).
    Class,
    /// Window title, matched at the start or the end (komorebi's legacy matching).
    Title,
    /// Full executable path, matched exactly (case-insensitive).
    Path,
}

/// What a runtime rule does (see [`Command::AddRule`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RuntimeRule {
    /// Float matching windows.
    Float,
    /// Manage matching windows even if the heuristics would skip them.
    Manage,
    /// Never manage matching windows.
    Ignore,
    /// The application uses layered windows (komorebi `identify-layered-application`).
    Layered,
    /// The application hides to the tray (komorebi `identify-tray-application`; accepted for
    /// compatibility, Tessera handles such windows without a rule).
    Tray,
    /// Place matching windows on a workspace.
    Workspace {
        /// Monitor index.
        monitor: usize,
        /// Workspace index.
        workspace: usize,
        /// Only place new windows (`initial-workspace-rule`) instead of enforcing the place.
        initial: bool,
    },
    /// Place matching windows on a named workspace.
    NamedWorkspace {
        /// Workspace name.
        name: String,
        /// Only place new windows (`initial-named-workspace-rule`).
        initial: bool,
    },
}

/// Whether a size grows or shrinks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sizing {
    /// Grow.
    Increase,
    /// Shrink.
    Decrease,
}

impl Sizing {
    /// `1` for [`Sizing::Increase`], `-1` for [`Sizing::Decrease`].
    #[must_use]
    pub const fn sign(self) -> i32 {
        match self {
            Self::Increase => 1,
            Self::Decrease => -1,
        }
    }
}

/// Axis argument of `resize-axis`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResizeAxis {
    /// Resize the left and right edges (width).
    Horizontal,
    /// Resize the top and bottom edges (height).
    Vertical,
}

/// Every command understood by Tessera.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Command {
    // Focus and movement within a workspace.
    /// Focus the container in a direction (crosses monitors at the edge).
    Focus(Direction),
    /// Swap the focused container with its neighbour (moves to the next monitor at the edge).
    Move(Direction),
    /// Move the focused window into the stack of the neighbouring container.
    Stack(Direction),
    /// Move the focused window out of its stack into a new container.
    Unstack,
    /// Stack all windows of the workspace into one container.
    StackAll,
    /// Give every window of the focused stack its own container.
    UnstackAll,
    /// Cycle through the windows of the focused stack.
    CycleStack(Cycle),
    /// Focus a window of the focused stack by zero-based index.
    FocusStackWindow(usize),
    /// Focus the next/previous container.
    CycleFocus(Cycle),
    /// Swap the focused container with the next/previous one.
    CycleMove(Cycle),
    /// Move the focused container to the main position.
    Promote,
    /// Focus the container in the main position.
    PromoteFocus,
    // Sizing.
    /// Move an edge of the focused container by the resize delta.
    ResizeEdge(Direction, Sizing),
    /// Resize the focused container along an axis (both edges).
    ResizeAxis(ResizeAxis, Sizing),
    /// Reset all layout ratios of the focused workspace.
    Balance,
    // Window state.
    /// Toggle the focused window between tiled and floating.
    ToggleFloat,
    /// Show only the focused container, using the whole work area.
    ToggleMonocle,
    /// Toggle native maximisation of the focused window.
    ToggleMaximize,
    /// Enable/disable tiling on the focused workspace.
    ToggleTiling,
    /// Pause/resume all window management.
    TogglePause,
    /// Make the focused window visible on all workspaces (or undo it).
    ToggleSticky,
    /// Toggle focus follows mouse.
    ToggleFocusFollowsMouse,
    /// Toggle mouse follows focus.
    ToggleMouseFollowsFocus,
    /// Toggle between insert and swap when moving across monitors.
    ToggleCrossMonitorMoveBehaviour,
    /// Re-apply all window positions and decorations.
    Retile,
    /// Force the foreground window to be managed (never click-through windows, drag images and
    /// windows smaller than 8 px, see [`crate::rules::never_managed`]).
    Manage,
    /// Stop managing the focused window.
    Unmanage,
    /// Close the focused window.
    Close,
    /// Minimize the focused window.
    Minimize,
    // Workspaces.
    /// Focus a workspace (zero-based index) on the focused monitor.
    FocusWorkspace(usize),
    /// Focus the workspace with this zero-based index on every monitor.
    FocusWorkspaces(usize),
    /// Focus a workspace by name (on any monitor).
    FocusNamedWorkspace(String),
    /// Focus the previously focused workspace of the focused monitor.
    FocusLastWorkspace,
    /// Focus the next/previous workspace of the focused monitor.
    CycleWorkspace(Cycle),
    /// Move the focused window to a workspace of the focused monitor and follow it.
    MoveToWorkspace(usize),
    /// Send the focused window to a workspace of the focused monitor without following it.
    SendToWorkspace(usize),
    /// Move the focused window to a named workspace and follow it.
    MoveToNamedWorkspace(String),
    /// Send the focused window to a named workspace without following it.
    SendToNamedWorkspace(String),
    /// Move the focused window to the next/previous workspace and follow it.
    CycleMoveToWorkspace(Cycle),
    /// Send the focused window to the next/previous workspace without following it.
    CycleSendToWorkspace(Cycle),
    // Monitors.
    /// Focus a monitor by zero-based index.
    FocusMonitor(usize),
    /// Focus the next/previous monitor.
    CycleMonitor(Cycle),
    /// Move the focused window to a monitor and follow it.
    MoveToMonitor(usize),
    /// Send the focused window to a monitor without following it.
    SendToMonitor(usize),
    /// Move the focused window to the next/previous monitor and follow it.
    CycleMoveToMonitor(Cycle),
    /// Send the focused window to the next/previous monitor without following it.
    CycleSendToMonitor(Cycle),
    /// Focus a workspace (monitor index, workspace index) on a monitor.
    FocusMonitorWorkspace(usize, usize),
    /// Move the focused window to a workspace (monitor index, workspace index) and follow it.
    MoveToMonitorWorkspace(usize, usize),
    /// Send the focused window to a workspace (monitor index, workspace index) without following it.
    SendToMonitorWorkspace(usize, usize),
    /// Move the focused workspace to another monitor.
    MoveWorkspaceToMonitor(usize),
    /// Move the focused workspace to the next/previous monitor.
    CycleMoveWorkspaceToMonitor(Cycle),
    /// Swap the focused workspaces of the focused monitor and the given monitor.
    SwapWorkspacesWithMonitor(usize),
    /// Focus the monitor under the mouse cursor (resolved by the daemon).
    FocusMonitorAtCursor,
    /// Move the focused window to the previously focused workspace and follow it.
    MoveToLastWorkspace,
    /// Send the focused window to the previously focused workspace without following it.
    SendToLastWorkspace,
    /// Add a workspace to the focused monitor (empty name = next free number).
    NewWorkspace(String),
    /// Remove the focused workspace (its windows move to the previous workspace).
    CloseWorkspace,
    /// Rename a workspace.
    WorkspaceName(usize, usize, String),
    // Layouts.
    /// Change the layout of the focused workspace.
    ChangeLayout(Layout),
    /// Cycle through the configured layouts (all built-in layouts if none are configured).
    CycleLayout(Cycle),
    /// Mirror the layout of the focused workspace along an axis.
    FlipLayout(FlipAxis),
    /// Set the layout of any workspace (monitor index, workspace index, layout).
    WorkspaceLayout(usize, usize, Layout),
    /// Grow or shrink the container padding of the focused workspace by a number of pixels.
    AdjustContainerPadding(Sizing, i32),
    /// Grow or shrink the workspace padding of the focused workspace by a number of pixels.
    AdjustWorkspacePadding(Sizing, i32),
    /// Set the container padding of a workspace (monitor index, workspace index, pixels).
    ContainerPadding(usize, usize, i32),
    /// Set the workspace padding of a workspace (monitor index, workspace index, pixels).
    WorkspacePadding(usize, usize, i32),
    // Runtime settings.
    /// Set the number of pixels a resize command moves an edge.
    ResizeDelta(i32),
    /// Enable or disable focus follows mouse.
    FocusFollowsMouse(bool),
    /// Enable or disable mouse follows focus.
    MouseFollowsFocus(bool),
    /// Set what moving a window past a monitor edge does.
    CrossMonitorMoveBehaviour(CrossMonitorMove),
    /// Toggle whether new windows get their own container or are stacked onto the focused one.
    ToggleWindowContainerBehaviour,
    /// Keep the focused container at its position when other containers are added or removed.
    ToggleLock,
    /// Move focus between the tiling and the floating layer of the workspace.
    ToggleWorkspaceLayer,
    /// Toggle `general.float_override` (new windows float unless a rule says otherwise).
    ToggleFloatOverride,
    /// Switch the removal of title bars (rules with `titlebar = false`) off and on.
    ToggleTitleBars,
    /// Move the container in a direction (from the focused one) to the main position.
    PromoteWindow(Direction),
    /// Move the focused window forward/backward inside its stack.
    CycleStackIndex(Cycle),
    /// Set the layout of a workspace by name.
    NamedWorkspaceLayout(String, Layout),
    /// Set the workspace padding of a workspace by name.
    NamedWorkspacePadding(String, i32),
    /// Set the container padding of a workspace by name.
    NamedWorkspaceContainerPadding(String, i32),
    /// Enable or disable tiling on a workspace by name.
    NamedWorkspaceTiling(String, bool),
    /// Set the global work area offset (left, top, right, bottom) until the next reload.
    GlobalWorkAreaOffset(Sides),
    /// Set the work area offset of a monitor until the next reload or display change.
    MonitorWorkAreaOffset(usize, Sides),
    // Runtime rules (kept until the daemon restarts; configuration reloads keep them).
    /// Add a rule for windows whose `field` matches `id`.
    AddRule {
        /// What the rule does.
        rule: RuntimeRule,
        /// Matched window property.
        field: RuleField,
        /// Value to match.
        id: String,
    },
    /// Remove the runtime workspace rules that target a workspace (monitor, workspace index).
    ClearWorkspaceRules(usize, usize),
    /// Remove all runtime workspace rules.
    ClearAllWorkspaceRules,
    // Scratchpad and applications.
    /// Hide the focused window in the scratchpad.
    SendToScratchpad,
    /// Show/hide the scratchpad window (cycles through multiple).
    ToggleScratchpad,
    /// Focus the first window of an application (by executable name), switching workspace if needed.
    FocusApp(String),
    /// Focus a managed window by its handle, switching workspace (and showing it from the
    /// scratchpad or restoring it) if needed. The bar's taskbar sends it.
    FocusWindow(WindowId),
    /// Launch a program from a command line.
    Exec(String),
    // Daemon level commands (handled outside of the core state machine).
    /// Reload the configuration file (daemon command).
    ReloadConfiguration,
    /// Stop Tessera and restore all windows (daemon command).
    Stop,
    /// Save the layout state of all workspaces (daemon command).
    QuickSave,
    /// Restore the layout state saved by [`Command::QuickSave`] (daemon command).
    QuickLoad,
    /// Save the layout state to a file (daemon command).
    Save(String),
    /// Load the layout state from a file (daemon command).
    Load(String),
    /// Show the desktop icons hidden with [`Command::HideDesktopIcons`] (daemon command).
    ShowDesktopIcons,
    /// Hide the desktop icons without changing the shell's "Show desktop icons" setting (daemon
    /// command).
    HideDesktopIcons,
    /// Hide the desktop icons, or show them again (daemon command).
    ToggleDesktopIcons,
}

/// Help metadata for a command.
#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    /// Command name as typed on the command line, e.g. `focus-workspace`.
    pub name: &'static str,
    /// Usage string of the arguments, e.g. `<left|right|up|down>` (empty if none).
    pub args: &'static str,
    /// Help category the command is listed under, e.g. `Focus` or `Workspace`.
    pub category: &'static str,
    /// One line description of what the command does.
    pub description: &'static str,
}

/// Help table for all commands (used by `tesserac help`, the settings UI and the docs).
pub const COMMANDS: &[CommandSpec] = &[
    spec("focus", "<left|right|up|down>", "Focus", "Focus the container in a direction (crosses monitors at the edge)"),
    spec(
        "move",
        "<left|right|up|down>",
        "Focus",
        "Swap the focused container with its neighbour (moves to the next monitor at the edge)",
    ),
    spec(
        "stack",
        "<left|right|up|down>",
        "Stacks",
        "Move the focused window into the stack of the neighbouring container",
    ),
    spec("unstack", "", "Stacks", "Move the focused window out of its stack into a new container"),
    spec("stack-all", "", "Stacks", "Stack all windows of the workspace into one container"),
    spec("unstack-all", "", "Stacks", "Give every window of the focused stack its own container"),
    spec("cycle-stack", "<next|previous>", "Stacks", "Cycle through the windows of the focused stack"),
    spec("focus-stack-window", "<index>", "Stacks", "Focus a window of the focused stack by index"),
    spec("cycle-focus", "<next|previous>", "Focus", "Focus the next/previous container"),
    spec("cycle-move", "<next|previous>", "Focus", "Swap the focused container with the next/previous one"),
    spec("promote", "", "Focus", "Move the focused container to the main position"),
    spec("promote-focus", "", "Focus", "Focus the container in the main position"),
    spec("resize-edge", "<left|right|up|down> <increase|decrease>", "Sizing", "Move an edge of the focused container"),
    spec(
        "resize-axis",
        "<horizontal|vertical> <increase|decrease>",
        "Sizing",
        "Resize the focused container along an axis",
    ),
    spec("balance", "", "Sizing", "Reset all layout ratios of the workspace"),
    spec("toggle-float", "", "Window", "Toggle between tiled and floating"),
    spec("toggle-monocle", "", "Window", "Show only the focused container, using the whole work area"),
    spec("toggle-maximize", "", "Window", "Toggle native maximisation of the focused window"),
    spec("toggle-tiling", "", "Workspace", "Enable/disable tiling on the focused workspace"),
    spec("toggle-pause", "", "Global", "Pause/resume all window management"),
    spec("toggle-sticky", "", "Window", "Make the focused window visible on all workspaces"),
    spec("toggle-focus-follows-mouse", "", "Global", "Toggle focus follows mouse"),
    spec("toggle-mouse-follows-focus", "", "Global", "Toggle mouse follows focus"),
    spec(
        "toggle-cross-monitor-move-behaviour",
        "",
        "Global",
        "Toggle between insert and swap when moving across monitors",
    ),
    spec("retile", "", "Global", "Re-apply all window positions"),
    spec(
        "manage",
        "",
        "Window",
        "Force the foreground window to be managed, except click-through windows, drag images and windows smaller than 8 px (see the rule actions in configuration.md)",
    ),
    spec("unmanage", "", "Window", "Stop managing the focused window"),
    spec("close", "", "Window", "Close the focused window"),
    spec("minimize", "", "Window", "Minimize the focused window"),
    spec("focus-workspace", "<index>", "Workspace", "Focus a workspace on the focused monitor"),
    spec("focus-workspaces", "<index>", "Workspace", "Focus the workspace with this index on every monitor"),
    spec("focus-named-workspace", "<name>", "Workspace", "Focus a workspace by name (on any monitor)"),
    spec("focus-last-workspace", "", "Workspace", "Focus the previously focused workspace of the focused monitor"),
    spec("cycle-workspace", "<next|previous>", "Workspace", "Focus the next/previous workspace"),
    spec("move-to-workspace", "<index>", "Workspace", "Move the focused window to a workspace and follow it"),
    spec("send-to-workspace", "<index>", "Workspace", "Send the focused window to a workspace"),
    spec(
        "move-to-named-workspace",
        "<name>",
        "Workspace",
        "Move the focused window to a named workspace and follow it",
    ),
    spec("send-to-named-workspace", "<name>", "Workspace", "Send the focused window to a named workspace"),
    spec(
        "cycle-move-to-workspace",
        "<next|previous>",
        "Workspace",
        "Move the focused window to the next/previous workspace",
    ),
    spec(
        "cycle-send-to-workspace",
        "<next|previous>",
        "Workspace",
        "Send the focused window to the next/previous workspace",
    ),
    spec("focus-monitor", "<index>", "Monitor", "Focus a monitor"),
    spec("cycle-monitor", "<next|previous>", "Monitor", "Focus the next/previous monitor"),
    spec("move-to-monitor", "<index>", "Monitor", "Move the focused window to a monitor and follow it"),
    spec("send-to-monitor", "<index>", "Monitor", "Send the focused window to a monitor"),
    spec("cycle-move-to-monitor", "<next|previous>", "Monitor", "Move the focused window to the next/previous monitor"),
    spec("cycle-send-to-monitor", "<next|previous>", "Monitor", "Send the focused window to the next/previous monitor"),
    spec("focus-monitor-workspace", "<monitor> <workspace>", "Monitor", "Focus a workspace on a monitor"),
    spec(
        "move-to-monitor-workspace",
        "<monitor> <workspace>",
        "Monitor",
        "Move the focused window to a workspace on a monitor and follow it",
    ),
    spec(
        "send-to-monitor-workspace",
        "<monitor> <workspace>",
        "Monitor",
        "Send the focused window to a workspace on a monitor",
    ),
    spec("move-workspace-to-monitor", "<index>", "Monitor", "Move the focused workspace to another monitor"),
    spec(
        "cycle-move-workspace-to-monitor",
        "<next|previous>",
        "Monitor",
        "Move the focused workspace to the next/previous monitor",
    ),
    spec("focus-monitor-at-cursor", "", "Monitor", "Focus the monitor under the mouse cursor"),
    spec(
        "move-to-last-workspace",
        "",
        "Workspace",
        "Move the focused window to the previously focused workspace and follow it",
    ),
    spec("send-to-last-workspace", "", "Workspace", "Send the focused window to the previously focused workspace"),
    spec("new-workspace", "[name]", "Workspace", "Add a workspace to the focused monitor"),
    spec(
        "close-workspace",
        "",
        "Workspace",
        "Remove the focused workspace (its windows move to the previous workspace)",
    ),
    spec("workspace-name", "<monitor> <workspace> <name>", "Workspace", "Rename a workspace"),
    spec("swap-workspaces-with-monitor", "<index>", "Monitor", "Swap the focused workspaces of two monitors"),
    spec("change-layout", "<layout>", "Layout", "Change the layout of the focused workspace"),
    spec("cycle-layout", "<next|previous>", "Layout", "Cycle through the configured layouts"),
    spec("flip-layout", "<horizontal|vertical|horizontal-and-vertical>", "Layout", "Mirror the layout"),
    spec("workspace-layout", "<monitor> <workspace> <layout>", "Layout", "Set the layout of any workspace"),
    spec(
        "adjust-container-padding",
        "<increase|decrease> <px>",
        "Layout",
        "Change the container padding of the workspace",
    ),
    spec(
        "adjust-workspace-padding",
        "<increase|decrease> <px>",
        "Layout",
        "Change the workspace padding of the workspace",
    ),
    spec("container-padding", "<monitor> <workspace> <px>", "Layout", "Set the container padding of a workspace"),
    spec("workspace-padding", "<monitor> <workspace> <px>", "Layout", "Set the workspace padding of a workspace"),
    spec("resize-delta", "<px>", "Global", "Set the number of pixels a resize command moves an edge"),
    spec("focus-follows-mouse", "<enable|disable>", "Global", "Enable or disable focus follows mouse"),
    spec("mouse-follows-focus", "<enable|disable>", "Global", "Enable or disable mouse follows focus"),
    spec("cross-monitor-move-behaviour", "<insert|swap|no-op>", "Global", "Set what moving past a monitor edge does"),
    spec(
        "toggle-window-container-behaviour",
        "",
        "Global",
        "Toggle whether new windows get their own container or are stacked",
    ),
    spec("toggle-lock", "", "Window", "Keep the focused container at its position when others are added or removed"),
    spec("toggle-workspace-layer", "", "Window", "Move focus between the tiling and the floating layer"),
    spec("toggle-float-override", "", "Global", "Toggle whether new windows float unless a rule says otherwise"),
    spec(
        "toggle-title-bars",
        "",
        "Global",
        "Switch the removal of title bars (rules with titlebar = false) off and on",
    ),
    spec(
        "promote-window",
        "<left|right|up|down>",
        "Focus",
        "Move the container in a direction to the main position and focus it",
    ),
    spec("cycle-stack-index", "<next|previous>", "Stacks", "Move the focused window forward/backward in its stack"),
    spec("named-workspace-layout", "<name> <layout>", "Layout", "Set the layout of a workspace by name"),
    spec("named-workspace-padding", "<name> <pixels>", "Layout", "Set the workspace padding of a workspace by name"),
    spec(
        "named-workspace-container-padding",
        "<name> <pixels>",
        "Layout",
        "Set the container padding of a workspace by name",
    ),
    spec(
        "named-workspace-tiling",
        "<name> <enable|disable>",
        "Workspace",
        "Enable/disable tiling on a named workspace",
    ),
    spec(
        "global-work-area-offset",
        "<left> <top> <right> <bottom>",
        "Global",
        "Reserve space at the screen edges of every monitor (until the next reload)",
    ),
    spec(
        "monitor-work-area-offset",
        "<monitor> <left> <top> <right> <bottom>",
        "Monitor",
        "Reserve space at the edges of one monitor (until the next reload)",
    ),
    spec("float-rule", "<exe|class|title|path> <id>", "Rules", "Float matching windows (runtime rule)"),
    spec("manage-rule", "<exe|class|title|path> <id>", "Rules", "Always manage matching windows (runtime rule)"),
    spec("ignore-rule", "<exe|class|title|path> <id>", "Rules", "Never manage matching windows (runtime rule)"),
    spec(
        "identify-layered-application",
        "<exe|class|title|path> <id>",
        "Rules",
        "Allow layered windows of an application to be managed (runtime rule)",
    ),
    spec(
        "identify-tray-application",
        "<exe|class|title|path> <id>",
        "Rules",
        "Accepted for komorebic compatibility (tray applications need no rule in Tessera)",
    ),
    spec(
        "workspace-rule",
        "<exe|class|title|path> <id> <monitor> <workspace>",
        "Rules",
        "Keep matching windows on a workspace (runtime rule)",
    ),
    spec(
        "named-workspace-rule",
        "<exe|class|title|path> <id> <workspace name>",
        "Rules",
        "Keep matching windows on a named workspace (runtime rule)",
    ),
    spec(
        "initial-workspace-rule",
        "<exe|class|title|path> <id> <monitor> <workspace>",
        "Rules",
        "Open matching windows on a workspace (runtime rule)",
    ),
    spec(
        "initial-named-workspace-rule",
        "<exe|class|title|path> <id> <workspace name>",
        "Rules",
        "Open matching windows on a named workspace (runtime rule)",
    ),
    spec("clear-workspace-rules", "<monitor> <workspace>", "Rules", "Remove the runtime rules targeting a workspace"),
    spec("clear-all-workspace-rules", "", "Rules", "Remove all runtime workspace rules"),
    spec("send-to-scratchpad", "", "Scratchpad", "Hide the focused window in the scratchpad"),
    spec("toggle-scratchpad", "", "Scratchpad", "Show/hide the scratchpad window (cycles through multiple)"),
    spec("focus-app", "<exe>", "Window", "Focus the first window of an application, switching workspace if needed"),
    spec(
        "focus-window",
        "<handle>",
        "Window",
        "Focus a managed window by its handle (0x1a2b or decimal), switching workspace if needed",
    ),
    spec("exec", "<command line>", "Global", "Launch a program"),
    spec("reload-configuration", "", "Global", "Reload the configuration file"),
    spec("stop", "", "Global", "Stop Tessera and restore all windows"),
    spec("quick-save", "", "Global", "Save the layout state of all workspaces"),
    spec("quick-load", "", "Global", "Restore the layout state saved by quick-save"),
    spec("save", "<path>", "Global", "Save the layout state to a file"),
    spec("load", "<path>", "Global", "Load the layout state from a file"),
    spec(
        "toggle-desktop-icons",
        "",
        "Desktop",
        "Hide the desktop icons, or show them again (the shell's own setting stays as it is)",
    ),
    spec("show-desktop-icons", "", "Desktop", "Show the desktop icons hidden by Tessera"),
    spec("hide-desktop-icons", "", "Desktop", "Hide the desktop icons until they are shown again"),
];

const fn spec(
    name: &'static str,
    args: &'static str,
    category: &'static str,
    description: &'static str,
) -> CommandSpec {
    CommandSpec { name, args, category, description }
}

/// Error returned when parsing a command fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ParseError {
    /// Human readable description of the problem.
    pub message: String,
}

impl ParseError {
    fn new(message: impl Into<String>) -> Self {
        Self { message: message.into() }
    }
}

/// Splits a command line into arguments.
///
/// Double quotes follow the Windows `CommandLineToArgvW` rules: inside quotes, `2n` backslashes
/// followed by `"` produce `n` backslashes and end the quote, `2n + 1` backslashes followed by `"`
/// produce `n` backslashes and a literal quote, and backslashes not followed by a quote are
/// literal (so `"C:\path\x"` works as expected). Single quotes group words verbatim.
pub fn tokenize(line: &str) -> Result<Vec<String>, ParseError> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' => {
                in_token = true;
                i += 1;
                loop {
                    let Some(&ch) = chars.get(i) else { return Err(ParseError::new("unterminated double quote")) };
                    if ch == '\\' {
                        let start = i;
                        while chars.get(i) == Some(&'\\') {
                            i += 1;
                        }
                        let n = i - start;
                        if chars.get(i) == Some(&'"') {
                            cur.extend(std::iter::repeat_n('\\', n / 2));
                            if n % 2 == 1 {
                                cur.push('"');
                                i += 1;
                            }
                        } else {
                            cur.extend(std::iter::repeat_n('\\', n));
                        }
                        continue;
                    }
                    i += 1;
                    if ch == '"' {
                        break;
                    }
                    cur.push(ch);
                }
                continue;
            }
            '\'' => {
                in_token = true;
                i += 1;
                loop {
                    let Some(&ch) = chars.get(i) else { return Err(ParseError::new("unterminated single quote")) };
                    i += 1;
                    if ch == '\'' {
                        break;
                    }
                    cur.push(ch);
                }
                continue;
            }
            c if c.is_whitespace() => {
                if in_token {
                    out.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            c => {
                in_token = true;
                cur.push(c);
            }
        }
        i += 1;
    }
    if in_token {
        out.push(cur);
    }
    Ok(out)
}

/// Joins already split arguments (e.g. from a shell) into a command line that [`tokenize`]
/// splits back into the same arguments.
#[must_use]
pub fn join_args<S: AsRef<str>>(args: &[S]) -> String {
    args.iter().map(|a| quote(a.as_ref()).into_owned()).collect::<Vec<_>>().join(" ")
}

/// Quotes an argument so that [`tokenize`] returns it unchanged.
fn quote(s: &str) -> Cow<'_, str> {
    if !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'') {
        return s.into();
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in s.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out.into()
}

struct Args<'a> {
    name: &'a str,
    items: &'a [String],
}

impl Args<'_> {
    fn expect(&self, n: usize) -> Result<(), ParseError> {
        if self.items.len() == n {
            Ok(())
        } else {
            let usage = COMMANDS.iter().find(|c| c.name == self.name).map_or("", |c| c.args);
            Err(ParseError::new(format!(
                "'{}' expects {} argument(s), got {} (usage: {} {})",
                self.name,
                n,
                self.items.len(),
                self.name,
                usage
            )))
        }
    }

    fn parse<T: FromStr>(&self, i: usize, what: &str) -> Result<T, ParseError>
    where
        T::Err: fmt::Display,
    {
        let raw = self
            .items
            .get(i)
            .ok_or_else(|| ParseError::new(format!("'{}' is missing the {what} argument", self.name)))?;
        raw.parse::<T>().map_err(|e| {
            let e = e.to_string();
            // Errors that name the value already say what is wrong with it ("invalid direction
            // 'sideways' (expected ...)"); they are not repeated.
            if e.contains(&format!("'{raw}'")) {
                ParseError::new(format!("'{}': {e}", self.name))
            } else {
                ParseError::new(format!("'{}': invalid {what} '{raw}': {e}", self.name))
            }
        })
    }

    fn toggle(&self, i: usize) -> Result<bool, ParseError> {
        match self.string(i, "state")?.to_ascii_lowercase().as_str() {
            "enable" | "on" | "true" => Ok(true),
            "disable" | "off" | "false" => Ok(false),
            other => Err(ParseError::new(format!("'{}': expected enable or disable, got '{other}'", self.name))),
        }
    }

    fn sides(&self, first: usize) -> Result<Sides, ParseError> {
        let v = |i: usize, what: &str| -> Result<i32, ParseError> {
            let px: i32 = self.parse(first + i, what)?;
            if !(-2000..=2000).contains(&px) {
                return Err(ParseError::new(format!("'{}': {what} must be between -2000 and 2000", self.name)));
            }
            Ok(px)
        };
        Ok(Sides { left: v(0, "left")?, top: v(1, "top")?, right: v(2, "right")?, bottom: v(3, "bottom")? })
    }

    fn string(&self, i: usize, what: &str) -> Result<String, ParseError> {
        self.items
            .get(i)
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| ParseError::new(format!("'{}' is missing the {what} argument", self.name)))
    }
}

macro_rules! simple_enum_parse {
    ($ty:ty, $($s:literal => $v:expr),+ $(,)?) => {
        impl FromStr for $ty {
            type Err = String;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s.to_ascii_lowercase().as_str() {
                    $($s => Ok($v),)+
                    other => Err(format!("unexpected value '{other}'")),
                }
            }
        }
    };
}

simple_enum_parse!(Cycle, "next" => Cycle::Next, "previous" => Cycle::Previous, "prev" => Cycle::Previous);
simple_enum_parse!(Sizing, "increase" => Sizing::Increase, "inc" => Sizing::Increase, "decrease" => Sizing::Decrease, "dec" => Sizing::Decrease);
simple_enum_parse!(RuleField, "exe" => RuleField::Exe, "class" => RuleField::Class, "title" => RuleField::Title, "path" => RuleField::Path);
simple_enum_parse!(ResizeAxis, "horizontal" => ResizeAxis::Horizontal, "vertical" => ResizeAxis::Vertical);

impl fmt::Display for RuleField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Exe => "exe",
            Self::Class => "class",
            Self::Title => "title",
            Self::Path => "path",
        })
    }
}

impl fmt::Display for Cycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Next => "next",
            Self::Previous => "previous",
        })
    }
}

impl fmt::Display for Sizing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Increase => "increase",
            Self::Decrease => "decrease",
        })
    }
}

impl fmt::Display for ResizeAxis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        })
    }
}

impl Command {
    /// Whether holding down a hotkey bound to this command should repeat it (incremental
    /// commands such as resizing or moving focus). Toggles, workspace switches and everything
    /// with side effects outside the layout are never repeated.
    #[must_use]
    pub const fn is_repeatable(&self) -> bool {
        matches!(
            self,
            Self::Focus(_)
                | Self::Move(_)
                | Self::CycleStack(_)
                | Self::CycleStackIndex(_)
                | Self::CycleFocus(_)
                | Self::CycleMove(_)
                | Self::ResizeEdge(..)
                | Self::ResizeAxis(..)
                | Self::CycleWorkspace(_)
                | Self::CycleMonitor(_)
                | Self::AdjustContainerPadding(..)
                | Self::AdjustWorkspacePadding(..)
        )
    }

    /// Parses a command line such as `focus left` or `move-to-named-workspace "web stuff"`.
    pub fn parse(line: &str) -> Result<Self, ParseError> {
        let line = line.trim();
        let line = strip_cli_prefix(line);
        let (head, rest) = match line.find(char::is_whitespace) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        let name = head.to_ascii_lowercase();
        if name.is_empty() {
            return Err(ParseError::new("empty command"));
        }
        if name == "exec" {
            if rest.is_empty() {
                return Err(ParseError::new("'exec' needs a command line"));
            }
            return Ok(Self::Exec(rest.to_owned()));
        }
        let items = tokenize(rest)?;
        let name = canonical_name(&name);
        if !COMMANDS.iter().any(|c| c.name == name) {
            return Err(unknown(name));
        }
        let a = Args { name, items: &items };
        use Command as C;
        let cmd = match name {
            "focus" | "move" | "stack" | "promote-window" => {
                a.expect(1)?;
                let d: Direction = a.parse(0, "direction")?;
                match name {
                    "focus" => C::Focus(d),
                    "move" => C::Move(d),
                    "promote-window" => C::PromoteWindow(d),
                    _ => C::Stack(d),
                }
            }
            "cycle-stack"
            | "cycle-focus"
            | "cycle-move"
            | "cycle-workspace"
            | "cycle-move-to-workspace"
            | "cycle-send-to-workspace"
            | "cycle-monitor"
            | "cycle-move-to-monitor"
            | "cycle-send-to-monitor"
            | "cycle-layout"
            | "cycle-move-workspace-to-monitor" => {
                a.expect(1)?;
                let c: Cycle = a.parse(0, "cycle direction")?;
                match name {
                    "cycle-stack" => C::CycleStack(c),
                    "cycle-focus" => C::CycleFocus(c),
                    "cycle-move" => C::CycleMove(c),
                    "cycle-workspace" => C::CycleWorkspace(c),
                    "cycle-move-to-workspace" => C::CycleMoveToWorkspace(c),
                    "cycle-send-to-workspace" => C::CycleSendToWorkspace(c),
                    "cycle-monitor" => C::CycleMonitor(c),
                    "cycle-move-to-monitor" => C::CycleMoveToMonitor(c),
                    "cycle-send-to-monitor" => C::CycleSendToMonitor(c),
                    "cycle-move-workspace-to-monitor" => C::CycleMoveWorkspaceToMonitor(c),
                    _ => C::CycleLayout(c),
                }
            }
            "focus-stack-window"
            | "focus-workspace"
            | "focus-workspaces"
            | "move-to-workspace"
            | "send-to-workspace"
            | "focus-monitor"
            | "move-to-monitor"
            | "send-to-monitor"
            | "move-workspace-to-monitor"
            | "swap-workspaces-with-monitor" => {
                a.expect(1)?;
                let i: usize = a.parse(0, "index")?;
                match name {
                    "focus-stack-window" => C::FocusStackWindow(i),
                    "focus-workspace" => C::FocusWorkspace(i),
                    "focus-workspaces" => C::FocusWorkspaces(i),
                    "move-to-workspace" => C::MoveToWorkspace(i),
                    "send-to-workspace" => C::SendToWorkspace(i),
                    "focus-monitor" => C::FocusMonitor(i),
                    "move-to-monitor" => C::MoveToMonitor(i),
                    "send-to-monitor" => C::SendToMonitor(i),
                    "move-workspace-to-monitor" => C::MoveWorkspaceToMonitor(i),
                    _ => C::SwapWorkspacesWithMonitor(i),
                }
            }
            "focus-window" => {
                a.expect(1)?;
                C::FocusWindow(a.parse(0, "window handle")?)
            }
            "focus-monitor-workspace" | "move-to-monitor-workspace" | "send-to-monitor-workspace" => {
                a.expect(2)?;
                let m: usize = a.parse(0, "monitor index")?;
                let w: usize = a.parse(1, "workspace index")?;
                match name {
                    "focus-monitor-workspace" => C::FocusMonitorWorkspace(m, w),
                    "move-to-monitor-workspace" => C::MoveToMonitorWorkspace(m, w),
                    _ => C::SendToMonitorWorkspace(m, w),
                }
            }
            "focus-named-workspace"
            | "move-to-named-workspace"
            | "send-to-named-workspace"
            | "focus-app"
            | "save"
            | "load" => {
                a.expect(1)?;
                let s = a.string(0, "name")?;
                match name {
                    "focus-named-workspace" => C::FocusNamedWorkspace(s),
                    "move-to-named-workspace" => C::MoveToNamedWorkspace(s),
                    "send-to-named-workspace" => C::SendToNamedWorkspace(s),
                    "focus-app" => C::FocusApp(s),
                    "save" => C::Save(s),
                    _ => C::Load(s),
                }
            }
            "resize-edge" => {
                a.expect(2)?;
                C::ResizeEdge(a.parse(0, "edge")?, a.parse(1, "sizing")?)
            }
            "resize-axis" => {
                a.expect(2)?;
                C::ResizeAxis(a.parse(0, "axis")?, a.parse(1, "sizing")?)
            }
            "change-layout" => {
                a.expect(1)?;
                C::ChangeLayout(a.parse(0, "layout")?)
            }
            "flip-layout" => {
                a.expect(1)?;
                C::FlipLayout(a.parse(0, "axis")?)
            }
            "workspace-layout" => {
                a.expect(3)?;
                C::WorkspaceLayout(a.parse(0, "monitor index")?, a.parse(1, "workspace index")?, a.parse(2, "layout")?)
            }
            "workspace-name" => {
                a.expect(3)?;
                C::WorkspaceName(a.parse(0, "monitor index")?, a.parse(1, "workspace index")?, a.string(2, "name")?)
            }
            "container-padding" | "workspace-padding" => {
                a.expect(3)?;
                let m: usize = a.parse(0, "monitor index")?;
                let w: usize = a.parse(1, "workspace index")?;
                let px: i32 = a.parse(2, "pixels")?;
                if !(0..=500).contains(&px) {
                    return Err(ParseError::new(format!("'{name}': pixels must be between 0 and 500")));
                }
                if name == "container-padding" { C::ContainerPadding(m, w, px) } else { C::WorkspacePadding(m, w, px) }
            }
            "resize-delta" => {
                a.expect(1)?;
                let px: i32 = a.parse(0, "pixels")?;
                if !(1..=2000).contains(&px) {
                    return Err(ParseError::new("'resize-delta': pixels must be between 1 and 2000"));
                }
                C::ResizeDelta(px)
            }
            "focus-follows-mouse" | "mouse-follows-focus" => {
                a.expect(1)?;
                let on = match a.string(0, "state")?.to_ascii_lowercase().as_str() {
                    "enable" | "on" | "true" => true,
                    "disable" | "off" | "false" => false,
                    other => {
                        return Err(ParseError::new(format!("'{name}': expected enable or disable, got '{other}'")));
                    }
                };
                if name == "focus-follows-mouse" { C::FocusFollowsMouse(on) } else { C::MouseFollowsFocus(on) }
            }
            "cross-monitor-move-behaviour" => {
                a.expect(1)?;
                let b = match a.string(0, "behaviour")?.to_ascii_lowercase().replace('_', "-").as_str() {
                    "insert" => CrossMonitorMove::Insert,
                    "swap" => CrossMonitorMove::Swap,
                    "no-op" | "noop" => CrossMonitorMove::NoOp,
                    other => {
                        return Err(ParseError::new(format!(
                            "'{name}': expected insert, swap or no-op, got '{other}'"
                        )));
                    }
                };
                C::CrossMonitorMoveBehaviour(b)
            }
            "cycle-stack-index" => {
                a.expect(1)?;
                C::CycleStackIndex(a.parse(0, "cycle direction")?)
            }
            "named-workspace-layout" => {
                a.expect(2)?;
                C::NamedWorkspaceLayout(a.string(0, "workspace name")?, a.parse(1, "layout")?)
            }
            "named-workspace-padding" | "named-workspace-container-padding" => {
                a.expect(2)?;
                let ws = a.string(0, "workspace name")?;
                let px: i32 = a.parse(1, "pixels")?;
                if !(0..=500).contains(&px) {
                    return Err(ParseError::new(format!("'{name}': pixels must be between 0 and 500")));
                }
                if name == "named-workspace-padding" {
                    C::NamedWorkspacePadding(ws, px)
                } else {
                    C::NamedWorkspaceContainerPadding(ws, px)
                }
            }
            "named-workspace-tiling" => {
                a.expect(2)?;
                C::NamedWorkspaceTiling(a.string(0, "workspace name")?, a.toggle(1)?)
            }
            "global-work-area-offset" => {
                a.expect(4)?;
                C::GlobalWorkAreaOffset(a.sides(0)?)
            }
            "monitor-work-area-offset" => {
                a.expect(5)?;
                C::MonitorWorkAreaOffset(a.parse(0, "monitor index")?, a.sides(1)?)
            }
            "float-rule"
            | "manage-rule"
            | "ignore-rule"
            | "identify-layered-application"
            | "identify-tray-application" => {
                a.expect(2)?;
                let rule = match name {
                    "float-rule" => RuntimeRule::Float,
                    "manage-rule" => RuntimeRule::Manage,
                    "ignore-rule" => RuntimeRule::Ignore,
                    "identify-layered-application" => RuntimeRule::Layered,
                    _ => RuntimeRule::Tray,
                };
                C::AddRule { rule, field: a.parse(0, "identifier kind")?, id: a.string(1, "identifier")? }
            }
            "workspace-rule" | "initial-workspace-rule" => {
                a.expect(4)?;
                let rule = RuntimeRule::Workspace {
                    monitor: a.parse(2, "monitor index")?,
                    workspace: a.parse(3, "workspace index")?,
                    initial: name == "initial-workspace-rule",
                };
                C::AddRule { rule, field: a.parse(0, "identifier kind")?, id: a.string(1, "identifier")? }
            }
            "named-workspace-rule" | "initial-named-workspace-rule" => {
                a.expect(3)?;
                let rule = RuntimeRule::NamedWorkspace {
                    name: a.string(2, "workspace name")?,
                    initial: name == "initial-named-workspace-rule",
                };
                C::AddRule { rule, field: a.parse(0, "identifier kind")?, id: a.string(1, "identifier")? }
            }
            "clear-workspace-rules" => {
                a.expect(2)?;
                C::ClearWorkspaceRules(a.parse(0, "monitor index")?, a.parse(1, "workspace index")?)
            }
            "new-workspace" => {
                if items.len() > 1 {
                    return Err(ParseError::new("'new-workspace' takes at most one argument (the name)"));
                }
                C::NewWorkspace(items.first().cloned().unwrap_or_default())
            }
            "adjust-container-padding" | "adjust-workspace-padding" => {
                a.expect(2)?;
                let s: Sizing = a.parse(0, "sizing")?;
                let px: i32 = a.parse(1, "pixels")?;
                if !(0..=500).contains(&px) {
                    return Err(ParseError::new(format!("'{name}': pixels must be between 0 and 500")));
                }
                if name == "adjust-container-padding" {
                    C::AdjustContainerPadding(s, px)
                } else {
                    C::AdjustWorkspacePadding(s, px)
                }
            }
            _ => {
                a.expect(0)?;
                match name {
                    "unstack" => C::Unstack,
                    "stack-all" => C::StackAll,
                    "unstack-all" => C::UnstackAll,
                    "promote" => C::Promote,
                    "promote-focus" => C::PromoteFocus,
                    "balance" => C::Balance,
                    "toggle-float" => C::ToggleFloat,
                    "toggle-monocle" => C::ToggleMonocle,
                    "toggle-maximize" => C::ToggleMaximize,
                    "toggle-tiling" => C::ToggleTiling,
                    "toggle-pause" => C::TogglePause,
                    "toggle-sticky" => C::ToggleSticky,
                    "toggle-focus-follows-mouse" => C::ToggleFocusFollowsMouse,
                    "toggle-mouse-follows-focus" => C::ToggleMouseFollowsFocus,
                    "toggle-cross-monitor-move-behaviour" => C::ToggleCrossMonitorMoveBehaviour,
                    "retile" => C::Retile,
                    "manage" => C::Manage,
                    "unmanage" => C::Unmanage,
                    "close" => C::Close,
                    "minimize" => C::Minimize,
                    "focus-last-workspace" => C::FocusLastWorkspace,
                    "send-to-scratchpad" => C::SendToScratchpad,
                    "toggle-scratchpad" => C::ToggleScratchpad,
                    "reload-configuration" => C::ReloadConfiguration,
                    "stop" => C::Stop,
                    "quick-save" => C::QuickSave,
                    "quick-load" => C::QuickLoad,
                    "focus-monitor-at-cursor" => C::FocusMonitorAtCursor,
                    "move-to-last-workspace" => C::MoveToLastWorkspace,
                    "send-to-last-workspace" => C::SendToLastWorkspace,
                    "close-workspace" => C::CloseWorkspace,
                    "toggle-window-container-behaviour" => C::ToggleWindowContainerBehaviour,
                    "toggle-lock" => C::ToggleLock,
                    "toggle-workspace-layer" => C::ToggleWorkspaceLayer,
                    "toggle-float-override" => C::ToggleFloatOverride,
                    "toggle-title-bars" => C::ToggleTitleBars,
                    "clear-all-workspace-rules" => C::ClearAllWorkspaceRules,
                    "show-desktop-icons" => C::ShowDesktopIcons,
                    "hide-desktop-icons" => C::HideDesktopIcons,
                    "toggle-desktop-icons" => C::ToggleDesktopIcons,
                    other => return Err(unknown(other)),
                }
            }
        };
        Ok(cmd)
    }

    /// Canonical command name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        use Command as C;
        match self {
            C::Focus(_) => "focus",
            C::Move(_) => "move",
            C::Stack(_) => "stack",
            C::Unstack => "unstack",
            C::StackAll => "stack-all",
            C::UnstackAll => "unstack-all",
            C::CycleStack(_) => "cycle-stack",
            C::FocusStackWindow(_) => "focus-stack-window",
            C::CycleFocus(_) => "cycle-focus",
            C::CycleMove(_) => "cycle-move",
            C::Promote => "promote",
            C::PromoteFocus => "promote-focus",
            C::ResizeEdge(..) => "resize-edge",
            C::ResizeAxis(..) => "resize-axis",
            C::Balance => "balance",
            C::ToggleFloat => "toggle-float",
            C::ToggleMonocle => "toggle-monocle",
            C::ToggleMaximize => "toggle-maximize",
            C::ToggleTiling => "toggle-tiling",
            C::TogglePause => "toggle-pause",
            C::ToggleSticky => "toggle-sticky",
            C::ToggleFocusFollowsMouse => "toggle-focus-follows-mouse",
            C::ToggleMouseFollowsFocus => "toggle-mouse-follows-focus",
            C::ToggleCrossMonitorMoveBehaviour => "toggle-cross-monitor-move-behaviour",
            C::Retile => "retile",
            C::Manage => "manage",
            C::Unmanage => "unmanage",
            C::Close => "close",
            C::Minimize => "minimize",
            C::FocusWorkspace(_) => "focus-workspace",
            C::FocusWorkspaces(_) => "focus-workspaces",
            C::FocusNamedWorkspace(_) => "focus-named-workspace",
            C::FocusLastWorkspace => "focus-last-workspace",
            C::CycleWorkspace(_) => "cycle-workspace",
            C::MoveToWorkspace(_) => "move-to-workspace",
            C::SendToWorkspace(_) => "send-to-workspace",
            C::MoveToNamedWorkspace(_) => "move-to-named-workspace",
            C::SendToNamedWorkspace(_) => "send-to-named-workspace",
            C::CycleMoveToWorkspace(_) => "cycle-move-to-workspace",
            C::CycleSendToWorkspace(_) => "cycle-send-to-workspace",
            C::FocusMonitor(_) => "focus-monitor",
            C::CycleMonitor(_) => "cycle-monitor",
            C::MoveToMonitor(_) => "move-to-monitor",
            C::SendToMonitor(_) => "send-to-monitor",
            C::CycleMoveToMonitor(_) => "cycle-move-to-monitor",
            C::CycleSendToMonitor(_) => "cycle-send-to-monitor",
            C::FocusMonitorWorkspace(..) => "focus-monitor-workspace",
            C::MoveToMonitorWorkspace(..) => "move-to-monitor-workspace",
            C::SendToMonitorWorkspace(..) => "send-to-monitor-workspace",
            C::MoveWorkspaceToMonitor(_) => "move-workspace-to-monitor",
            C::SwapWorkspacesWithMonitor(_) => "swap-workspaces-with-monitor",
            C::CycleMoveWorkspaceToMonitor(_) => "cycle-move-workspace-to-monitor",
            C::FocusMonitorAtCursor => "focus-monitor-at-cursor",
            C::MoveToLastWorkspace => "move-to-last-workspace",
            C::SendToLastWorkspace => "send-to-last-workspace",
            C::NewWorkspace(_) => "new-workspace",
            C::CloseWorkspace => "close-workspace",
            C::WorkspaceName(..) => "workspace-name",
            C::ContainerPadding(..) => "container-padding",
            C::WorkspacePadding(..) => "workspace-padding",
            C::ResizeDelta(_) => "resize-delta",
            C::FocusFollowsMouse(_) => "focus-follows-mouse",
            C::MouseFollowsFocus(_) => "mouse-follows-focus",
            C::CrossMonitorMoveBehaviour(_) => "cross-monitor-move-behaviour",
            C::ToggleWindowContainerBehaviour => "toggle-window-container-behaviour",
            C::ToggleLock => "toggle-lock",
            C::ToggleWorkspaceLayer => "toggle-workspace-layer",
            C::ToggleFloatOverride => "toggle-float-override",
            C::ToggleTitleBars => "toggle-title-bars",
            C::PromoteWindow(_) => "promote-window",
            C::CycleStackIndex(_) => "cycle-stack-index",
            C::NamedWorkspaceLayout(..) => "named-workspace-layout",
            C::NamedWorkspacePadding(..) => "named-workspace-padding",
            C::NamedWorkspaceContainerPadding(..) => "named-workspace-container-padding",
            C::NamedWorkspaceTiling(..) => "named-workspace-tiling",
            C::GlobalWorkAreaOffset(_) => "global-work-area-offset",
            C::MonitorWorkAreaOffset(..) => "monitor-work-area-offset",
            C::AddRule { rule, .. } => match rule {
                RuntimeRule::Float => "float-rule",
                RuntimeRule::Manage => "manage-rule",
                RuntimeRule::Ignore => "ignore-rule",
                RuntimeRule::Layered => "identify-layered-application",
                RuntimeRule::Tray => "identify-tray-application",
                RuntimeRule::Workspace { initial: false, .. } => "workspace-rule",
                RuntimeRule::Workspace { initial: true, .. } => "initial-workspace-rule",
                RuntimeRule::NamedWorkspace { initial: false, .. } => "named-workspace-rule",
                RuntimeRule::NamedWorkspace { initial: true, .. } => "initial-named-workspace-rule",
            },
            C::ClearWorkspaceRules(..) => "clear-workspace-rules",
            C::ClearAllWorkspaceRules => "clear-all-workspace-rules",
            C::ChangeLayout(_) => "change-layout",
            C::CycleLayout(_) => "cycle-layout",
            C::FlipLayout(_) => "flip-layout",
            C::WorkspaceLayout(..) => "workspace-layout",
            C::AdjustContainerPadding(..) => "adjust-container-padding",
            C::AdjustWorkspacePadding(..) => "adjust-workspace-padding",
            C::SendToScratchpad => "send-to-scratchpad",
            C::ToggleScratchpad => "toggle-scratchpad",
            C::FocusApp(_) => "focus-app",
            C::FocusWindow(_) => "focus-window",
            C::Exec(_) => "exec",
            C::ReloadConfiguration => "reload-configuration",
            C::Stop => "stop",
            C::QuickSave => "quick-save",
            C::QuickLoad => "quick-load",
            C::Save(_) => "save",
            C::Load(_) => "load",
            C::ShowDesktopIcons => "show-desktop-icons",
            C::HideDesktopIcons => "hide-desktop-icons",
            C::ToggleDesktopIcons => "toggle-desktop-icons",
        }
    }

    /// Commands that act on the focused *window* (as opposed to focus, workspace or global
    /// commands). While an unmanaged window has the focus these are refused unless
    /// `general.unmanaged_window_operation = "op"`.
    #[must_use]
    pub const fn operates_on_window(&self) -> bool {
        matches!(
            self,
            Self::Move(_)
                | Self::Stack(_)
                | Self::Unstack
                | Self::UnstackAll
                | Self::CycleMove(_)
                | Self::Promote
                | Self::PromoteWindow(_)
                | Self::ResizeEdge(..)
                | Self::ResizeAxis(..)
                | Self::ToggleFloat
                | Self::ToggleMaximize
                | Self::ToggleSticky
                | Self::ToggleLock
                | Self::Unmanage
                | Self::Close
                | Self::Minimize
                | Self::MoveToWorkspace(_)
                | Self::SendToWorkspace(_)
                | Self::MoveToNamedWorkspace(_)
                | Self::SendToNamedWorkspace(_)
                | Self::CycleMoveToWorkspace(_)
                | Self::CycleSendToWorkspace(_)
                | Self::MoveToLastWorkspace
                | Self::SendToLastWorkspace
                | Self::MoveToMonitor(_)
                | Self::SendToMonitor(_)
                | Self::CycleMoveToMonitor(_)
                | Self::CycleSendToMonitor(_)
                | Self::MoveToMonitorWorkspace(..)
                | Self::SendToMonitorWorkspace(..)
                | Self::SendToScratchpad
        )
    }

    /// Commands that are handled by the daemon rather than the window manager state machine.
    #[must_use]
    pub const fn is_daemon_command(&self) -> bool {
        matches!(
            self,
            Self::ReloadConfiguration
                | Self::Stop
                | Self::QuickSave
                | Self::QuickLoad
                | Self::Save(_)
                | Self::Load(_)
                | Self::FocusMonitorAtCursor
                | Self::ShowDesktopIcons
                | Self::HideDesktopIcons
                | Self::ToggleDesktopIcons
        )
    }
}

/// Accepts an optional leading `tesserac`/`komorebic` program name (hotkey files copied from
/// whkd or AutoHotkey often contain it).
fn strip_cli_prefix(line: &str) -> &str {
    for prefix in ["tesserac.exe", "tesserac", "komorebic.exe", "komorebic"] {
        if let Some(rest) = line.strip_prefix(prefix)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            return rest.trim_start();
        }
    }
    line
}

/// Maps komorebic aliases to Tessera's canonical names.
fn canonical_name(name: &str) -> &str {
    match name {
        "eager-focus" => "focus-app",
        "reload" | "reload-config" => "reload-configuration",
        "toggle-cross-monitor-move-behavior" => "toggle-cross-monitor-move-behaviour",
        "minimise" => "minimize",
        "toggle-maximise" => "toggle-maximize",
        "focus-last" => "focus-last-workspace",
        other => other,
    }
}

fn unknown(name: &str) -> ParseError {
    let mut best: Option<(&str, usize)> = None;
    for c in COMMANDS {
        let d = edit_distance(name, c.name);
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((c.name, d));
        }
    }
    match best {
        Some((s, d)) if d <= 3 => ParseError::new(format!("unknown command '{name}' (did you mean '{s}'?)")),
        _ => ParseError::new(format!("unknown command '{name}' (run `tesserac help` for a list)")),
    }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Command as C;
        let name = self.name();
        match self {
            C::Focus(d) | C::Move(d) | C::Stack(d) | C::PromoteWindow(d) => write!(f, "{name} {d}"),
            C::CycleStack(c)
            | C::CycleFocus(c)
            | C::CycleMove(c)
            | C::CycleWorkspace(c)
            | C::CycleMoveToWorkspace(c)
            | C::CycleSendToWorkspace(c)
            | C::CycleMonitor(c)
            | C::CycleMoveToMonitor(c)
            | C::CycleSendToMonitor(c)
            | C::CycleMoveWorkspaceToMonitor(c)
            | C::CycleLayout(c) => write!(f, "{name} {c}"),
            C::FocusStackWindow(i)
            | C::FocusWorkspace(i)
            | C::FocusWorkspaces(i)
            | C::MoveToWorkspace(i)
            | C::SendToWorkspace(i)
            | C::FocusMonitor(i)
            | C::MoveToMonitor(i)
            | C::SendToMonitor(i)
            | C::MoveWorkspaceToMonitor(i)
            | C::SwapWorkspacesWithMonitor(i) => write!(f, "{name} {i}"),
            C::FocusMonitorWorkspace(m, w) | C::MoveToMonitorWorkspace(m, w) | C::SendToMonitorWorkspace(m, w) => {
                write!(f, "{name} {m} {w}")
            }
            C::FocusNamedWorkspace(s)
            | C::MoveToNamedWorkspace(s)
            | C::SendToNamedWorkspace(s)
            | C::FocusApp(s)
            | C::Save(s)
            | C::Load(s) => write!(f, "{name} {}", quote(s)),
            C::Exec(s) => write!(f, "{name} {s}"),
            C::FocusWindow(w) => write!(f, "{name} {w}"),
            C::ResizeEdge(d, s) => write!(f, "{name} {d} {s}"),
            C::ResizeAxis(a, s) => write!(f, "{name} {a} {s}"),
            C::ChangeLayout(l) => write!(f, "{name} {}", quote(&l.to_string())),
            C::FlipLayout(a) => write!(f, "{name} {a}"),
            C::WorkspaceLayout(m, w, l) => write!(f, "{name} {m} {w} {}", quote(&l.to_string())),
            C::AdjustContainerPadding(s, px) | C::AdjustWorkspacePadding(s, px) => write!(f, "{name} {s} {px}"),
            C::ContainerPadding(m, w, px) | C::WorkspacePadding(m, w, px) => write!(f, "{name} {m} {w} {px}"),
            C::WorkspaceName(m, w, n) => write!(f, "{name} {m} {w} {}", quote(n)),
            C::NewWorkspace(n) if n.is_empty() => f.write_str(name),
            C::NewWorkspace(n) => write!(f, "{name} {}", quote(n)),
            C::ResizeDelta(px) => write!(f, "{name} {px}"),
            C::CycleStackIndex(c) => write!(f, "{name} {c}"),
            C::NamedWorkspaceLayout(n, l) => write!(f, "{name} {} {}", quote(n), quote(&l.to_string())),
            C::NamedWorkspacePadding(n, px) | C::NamedWorkspaceContainerPadding(n, px) => {
                write!(f, "{name} {} {px}", quote(n))
            }
            C::NamedWorkspaceTiling(n, on) => {
                write!(f, "{name} {} {}", quote(n), if *on { "enable" } else { "disable" })
            }
            C::GlobalWorkAreaOffset(s) => write!(f, "{name} {} {} {} {}", s.left, s.top, s.right, s.bottom),
            C::MonitorWorkAreaOffset(m, s) => write!(f, "{name} {m} {} {} {} {}", s.left, s.top, s.right, s.bottom),
            C::AddRule { rule, field, id } => {
                write!(f, "{name} {field} {}", quote(id))?;
                match rule {
                    RuntimeRule::Workspace { monitor, workspace, .. } => write!(f, " {monitor} {workspace}"),
                    RuntimeRule::NamedWorkspace { name: ws, .. } => write!(f, " {}", quote(ws)),
                    _ => Ok(()),
                }
            }
            C::ClearWorkspaceRules(m, w) => write!(f, "{name} {m} {w}"),
            C::FocusFollowsMouse(on) | C::MouseFollowsFocus(on) => {
                write!(f, "{name} {}", if *on { "enable" } else { "disable" })
            }
            C::CrossMonitorMoveBehaviour(b) => write!(
                f,
                "{name} {}",
                match b {
                    CrossMonitorMove::Insert => "insert",
                    CrossMonitorMove::Swap => "swap",
                    CrossMonitorMove::NoOp => "no-op",
                }
            ),
            _ => f.write_str(name),
        }
    }
}

impl FromStr for Command {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for Command {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Command {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Command {
    fn schema_name() -> Cow<'static, str> {
        "Command".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
        let pattern = format!("^\\s*(tesserac\\s+|komorebic\\s+)?({})(\\s.*)?$", names.join("|"));
        json_schema!({
            "type": "string",
            "description": "A Tessera command, e.g. \"focus left\" or \"move-to-workspace 2\" (see `tesserac help`)",
            "pattern": pattern
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> Vec<Command> {
        use Command as C;
        vec![
            C::Focus(Direction::Left),
            C::Move(Direction::Up),
            C::Stack(Direction::Down),
            C::Unstack,
            C::CycleStack(Cycle::Next),
            C::FocusStackWindow(2),
            C::ResizeEdge(Direction::Right, Sizing::Increase),
            C::ResizeAxis(ResizeAxis::Vertical, Sizing::Decrease),
            C::FocusWorkspace(3),
            C::FocusNamedWorkspace("web stuff".into()),
            C::FocusMonitorWorkspace(1, 2),
            C::ChangeLayout(Layout::UltrawideVerticalStack),
            C::ChangeLayout(Layout::Custom("my layout".into())),
            C::FlipLayout(FlipAxis::HorizontalAndVertical),
            C::WorkspaceLayout(0, 1, Layout::Grid),
            C::AdjustContainerPadding(Sizing::Increase, 5),
            C::Exec("wt.exe -p \"PowerShell\"".into()),
            C::FocusApp("firefox.exe".into()),
            C::FocusWindow(WindowId(0x1a2b)),
            C::Save("C:\\Users\\me\\layout.json".into()),
            C::Save("C:\\my dir\\".into()),
            C::Load("say \"hi\" \\\"x".into()),
            C::NewWorkspace(String::new()),
            C::NewWorkspace("web stuff".into()),
            C::WorkspaceName(0, 2, "chat".into()),
            C::ContainerPadding(1, 2, 10),
            C::ResizeDelta(40),
            C::FocusFollowsMouse(true),
            C::MouseFollowsFocus(false),
            C::CrossMonitorMoveBehaviour(CrossMonitorMove::NoOp),
            C::CycleMoveWorkspaceToMonitor(Cycle::Previous),
            C::ToggleLock,
            C::TogglePause,
            C::Stop,
            C::ToggleDesktopIcons,
            C::ShowDesktopIcons,
            C::HideDesktopIcons,
            C::ToggleFloatOverride,
            C::ToggleTitleBars,
            C::PromoteWindow(Direction::Right),
            C::CycleStackIndex(Cycle::Previous),
            C::NamedWorkspaceLayout("web stuff".into(), Layout::Columns),
            C::NamedWorkspacePadding("dev".into(), 12),
            C::NamedWorkspaceContainerPadding("dev".into(), 0),
            C::NamedWorkspaceTiling("dev".into(), false),
            C::GlobalWorkAreaOffset(Sides { left: 0, top: 40, right: 0, bottom: -5 }),
            C::MonitorWorkAreaOffset(1, Sides { left: 10, top: 0, right: 10, bottom: 0 }),
            C::AddRule { rule: RuntimeRule::Float, field: RuleField::Exe, id: "calc.exe".into() },
            C::AddRule { rule: RuntimeRule::Ignore, field: RuleField::Title, id: "Picture in picture".into() },
            C::AddRule { rule: RuntimeRule::Manage, field: RuleField::Class, id: "Chrome_WidgetWin_1".into() },
            C::AddRule { rule: RuntimeRule::Layered, field: RuleField::Exe, id: "steam.exe".into() },
            C::AddRule { rule: RuntimeRule::Tray, field: RuleField::Path, id: "C:\\Apps\\x.exe".into() },
            C::AddRule {
                rule: RuntimeRule::Workspace { monitor: 0, workspace: 2, initial: false },
                field: RuleField::Exe,
                id: "code.exe".into(),
            },
            C::AddRule {
                rule: RuntimeRule::Workspace { monitor: 1, workspace: 0, initial: true },
                field: RuleField::Exe,
                id: "slack.exe".into(),
            },
            C::AddRule {
                rule: RuntimeRule::NamedWorkspace { name: "chat room".into(), initial: false },
                field: RuleField::Exe,
                id: "teams.exe".into(),
            },
            C::AddRule {
                rule: RuntimeRule::NamedWorkspace { name: "web".into(), initial: true },
                field: RuleField::Title,
                id: "Mozilla \"Firefox\"".into(),
            },
            C::ClearWorkspaceRules(0, 2),
            C::ClearAllWorkspaceRules,
        ]
    }

    #[test]
    fn display_parse_roundtrip() {
        for c in samples() {
            let text = c.to_string();
            assert_eq!(Command::parse(&text).unwrap(), c, "roundtrip of '{text}'");
        }
    }

    #[test]
    fn every_spec_is_parseable_by_name() {
        for s in COMMANDS {
            let arg = match s.args {
                "" => String::new(),
                "<left|right|up|down>" => "left".into(),
                "<next|previous>" => "next".into(),
                "<index>" => "1".into(),
                "<monitor> <workspace>" => "0 1".into(),
                "<name>" | "<exe>" | "<path>" | "<command line>" => "x".into(),
                "<left|right|up|down> <increase|decrease>" => "left increase".into(),
                "<horizontal|vertical> <increase|decrease>" => "horizontal decrease".into(),
                "<layout>" => "bsp".into(),
                "<horizontal|vertical|horizontal-and-vertical>" => "vertical".into(),
                "<monitor> <workspace> <layout>" => "0 0 grid".into(),
                "<increase|decrease> <px>" => "increase 4".into(),
                "[name]" => String::new(),
                "<monitor> <workspace> <name>" => "0 1 x".into(),
                "<monitor> <workspace> <px>" => "0 1 5".into(),
                "<px>" => "30".into(),
                "<enable|disable>" => "enable".into(),
                "<insert|swap|no-op>" => "swap".into(),
                "<name> <layout>" => "dev columns".into(),
                "<name> <pixels>" => "dev 4".into(),
                "<name> <enable|disable>" => "dev disable".into(),
                "<left> <top> <right> <bottom>" => "0 40 0 0".into(),
                "<monitor> <left> <top> <right> <bottom>" => "1 0 40 0 0".into(),
                "<handle>" => "0x1a2b".into(),
                "<exe|class|title|path> <id>" => "exe app.exe".into(),
                "<exe|class|title|path> <id> <monitor> <workspace>" => "class \"Chrome Widget\" 0 1".into(),
                "<exe|class|title|path> <id> <workspace name>" => "title Teams chat".into(),
                other => panic!("unhandled usage pattern {other}"),
            };
            let cmd = Command::parse(&format!("{} {arg}", s.name)).unwrap_or_else(|e| panic!("{}: {e}", s.name));
            assert_eq!(cmd.name(), s.name);
        }
    }

    #[test]
    fn komorebic_compatibility() {
        assert_eq!(Command::parse("komorebic focus left").unwrap(), Command::Focus(Direction::Left));
        assert_eq!(Command::parse("komorebic.exe cycle-focus prev").unwrap(), Command::CycleFocus(Cycle::Previous));
        assert_eq!(Command::parse("eager-focus firefox.exe").unwrap(), Command::FocusApp("firefox.exe".into()));
        assert_eq!(Command::parse("change-layout BSP").unwrap(), Command::ChangeLayout(Layout::Bsp));
        assert_eq!(Command::parse("Focus-Workspace 0").unwrap(), Command::FocusWorkspace(0));
        assert_eq!(Command::parse("reload").unwrap(), Command::ReloadConfiguration);
        assert_eq!(
            Command::parse("cycle-move-workspace-to-monitor next").unwrap(),
            Command::CycleMoveWorkspaceToMonitor(Cycle::Next)
        );
    }

    #[test]
    fn errors_are_helpful() {
        let e = Command::parse("focsu left").unwrap_err();
        assert!(e.message.contains("did you mean 'focus'"), "{}", e.message);
        let e = Command::parse("focus").unwrap_err();
        assert!(e.message.contains("expects 1 argument"), "{}", e.message);
        let e = Command::parse("focus sideways").unwrap_err();
        assert!(e.message.contains("invalid direction"), "{}", e.message);
        assert_eq!(e.message.matches("sideways").count(), 1, "said once: {}", e.message);
        let e = Command::parse("focus-workspace x").unwrap_err();
        assert!(e.message.contains("invalid") && e.message.contains("'x'"), "{}", e.message);
        assert!(Command::parse("").is_err());
        assert!(Command::parse("exec").is_err());
        assert!(Command::parse("focus-named-workspace \"unterminated").is_err());
        assert!(Command::parse("adjust-container-padding increase 9999").is_err());
        assert!(Command::parse("focus-workspace -1").is_err());
        assert!(Command::parse("retile now").is_err());
    }

    #[test]
    fn tokenizer() {
        assert_eq!(tokenize(r#"a "b c" 'd e' f"#).unwrap(), vec!["a", "b c", "d e", "f"]);
        assert_eq!(tokenize(r#""C:\path\x" "say \"hi\"""#).unwrap(), vec![r"C:\path\x", r#"say "hi""#]);
        assert_eq!(tokenize(r#""""#).unwrap(), vec![""]);
        assert!(tokenize("   ").unwrap().is_empty());
        // Windows argv rules: 2n backslashes before a quote are n literal backslashes.
        assert_eq!(tokenize(r#""C:\dir\\""#).unwrap(), vec![r"C:\dir\"]);
        assert_eq!(tokenize(r#""\\server\share""#).unwrap(), vec![r"\\server\share"]);
        assert_eq!(tokenize(r#""a\\\"b""#).unwrap(), vec![r#"a\"b"#]);
        for s in [r"C:\my dir\", r#"say "hi""#, r#"\"x\\"#, "", "plain", r"\\unc\path with space\"] {
            assert_eq!(tokenize(&quote(s)).unwrap(), vec![s.to_owned()], "roundtrip of {s:?} via {}", quote(s));
        }
    }

    #[test]
    fn cycle_wraps() {
        assert_eq!(Cycle::Next.apply(2, 3), 0);
        assert_eq!(Cycle::Previous.apply(0, 3), 2);
        assert_eq!(Cycle::Next.apply(0, 0), 0);
    }

    #[test]
    fn serde_as_string() {
        let c: Command = serde_json::from_str("\"move-to-workspace 2\"").unwrap();
        assert_eq!(c, Command::MoveToWorkspace(2));
        assert_eq!(serde_json::to_string(&c).unwrap(), "\"move-to-workspace 2\"");
        assert!(serde_json::from_str::<Command>("\"nope\"").is_err());
    }

    /// `docs/commands.md` is generated from [`COMMANDS`]; regenerate it with
    /// `TESSERA_BLESS=1 cargo test -p tessera-core commands_reference`.
    #[test]
    fn commands_reference_is_current() {
        let mut out = String::from(
            "# Command reference\n\n\
             <!-- Generated from crates/core/src/command.rs (COMMANDS); run\n     \
             `TESSERA_BLESS=1 cargo test -p tessera-core commands_reference` after changing it. -->\n\n\
             Commands are typed after `tesserac` (`tesserac focus left`), bound to hotkeys\n\
             (`\"alt+h\" = \"focus left\"`), used as bar click actions and sent over the IPC pipe\n\
             (`{\"type\": \"command\", \"command\": \"focus left\"}`). The syntax is komorebic's: a\n\
             `komorebic` prefix, komorebic's names and British/American spellings are accepted, and\n\
             `tesserac commands` prints this list.\n\n\
             `<a|b>` is one of the given values, `[x]` is optional, monitors and workspaces are\n\
             counted from 0. Arguments with spaces are quoted (`exec \"C:\\Program Files\\app.exe\"`).\n",
        );
        let mut categories: Vec<&str> = Vec::new();
        for c in COMMANDS {
            if !categories.contains(&c.category) {
                categories.push(c.category);
            }
        }
        for category in categories {
            out.push_str(&format!("\n## {category}\n\n| Command | Arguments | Description |\n|---|---|---|\n"));
            for c in COMMANDS.iter().filter(|c| c.category == category) {
                let args = if c.args.is_empty() { String::new() } else { format!("`{}`", c.args.replace('|', "\\|")) };
                out.push_str(&format!("| `{}` | {args} | {}. |\n", c.name, c.description.trim_end_matches('.')));
            }
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/commands.md");
        if std::env::var_os("TESSERA_BLESS").is_some() {
            std::fs::write(&path, &out).unwrap();
        }
        let current = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(
            current == out,
            "docs/commands.md is outdated: run `TESSERA_BLESS=1 cargo test -p tessera-core commands_reference`"
        );
    }
}
