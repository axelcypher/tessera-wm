//! Window manager settings. These types are deserialized directly from the `tessera.toml`
//! configuration file (see the `tessera-config` crate) and consumed by the state machine.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::geometry::Sides;
use crate::layout::{CustomLayout, Flip, Layout};
use crate::rules::{Length, MonitorRef, Rule};

/// How windows on inactive workspaces are hidden.
///
/// komorebi's default, "cloak", relies on undocumented shell COM interfaces whose identifiers
/// and layouts change between Windows builds (a recurring source of breakage). Tessera only uses
/// documented APIs and offers these two behaviours instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HidingBehaviour {
    /// `SW_HIDE`: windows disappear from the taskbar while their workspace is inactive. Every
    /// state change is unambiguous, so this is the most robust behaviour.
    #[default]
    Hide,
    /// Minimize: windows stay in the taskbar; restoring one switches to its workspace. A
    /// minimize the user performs within a few milliseconds of a workspace switch can be taken
    /// for Tessera's own (both look identical to Windows).
    Minimize,
}

/// What happens when a container is moved past the edge of a monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CrossMonitorMove {
    /// Insert the container into the neighbouring monitor's focused workspace.
    #[default]
    Insert,
    /// Swap it with the nearest container on the neighbouring monitor.
    Swap,
    /// Do nothing.
    NoOp,
}

/// Where new windows go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NewWindowBehaviour {
    /// Every new window gets its own container.
    #[default]
    Create,
    /// New windows are added to the focused container's stack.
    Append,
}

/// Position of a newly created container in the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum InsertPosition {
    /// After the last container.
    #[default]
    End,
    /// Directly after the focused container.
    AfterFocused,
    /// Before the first container (the main position).
    Start,
}

/// What window commands (close, move, ...) do while an unmanaged window has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UnmanagedWindowOperation {
    /// Do nothing (the command fails), so that e.g. `close` cannot hit the window behind a dialog.
    #[default]
    NoOp,
    /// Operate on the managed window that last had focus (komorebi's default).
    Op,
}

/// Which monitor a new window (without a placement rule) is assigned to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NewWindowMonitor {
    /// The focused monitor.
    #[default]
    Focused,
    /// The monitor the window opened on.
    Window,
}

/// General behaviour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct GeneralSettings {
    /// How windows on inactive workspaces are hidden (default `hide`).
    pub window_hiding: HidingBehaviour,
    /// Focus the window under the mouse cursor (default `false`).
    pub focus_follows_mouse: bool,
    /// Move the mouse cursor to the focused window (default `true`).
    pub mouse_follows_focus: bool,
    /// What moving a container past the edge of a monitor does (default `insert`).
    pub cross_monitor_move: CrossMonitorMove,
    /// Whether new windows get their own container or join the focused stack (default `create`;
    /// on a workspace without tiling they always get their own).
    pub new_window: NewWindowBehaviour,
    /// Position of a newly created container in the layout (default `end`).
    pub new_window_position: InsertPosition,
    /// Which monitor a new window without a placement rule is assigned to (default `focused`).
    pub new_window_monitor: NewWindowMonitor,
    /// Switch to a window's workspace when it activates itself (e.g. a notification click).
    pub follow_activation: bool,
    /// Float all windows that are not matched by a tile/manage rule.
    pub float_override: bool,
    /// Float windows that cannot be resized (dialog-like windows).
    pub float_non_resizable: bool,
    /// Pixels a `resize-edge` command moves an edge.
    #[schemars(range(min = 1, max = 2000))]
    pub resize_delta: i32,
    /// Focusing the already focused workspace switches to the previous one.
    pub workspace_back_and_forth: bool,
    /// Workspace names for monitors that have no `[[monitors]]` entry.
    pub default_workspaces: Vec<String>,
    /// Offset applied to the work area of every monitor.
    pub global_work_area_offset: Sides,
    /// Delay before re-checking windows of applications with the `slow-start` option.
    #[schemars(range(min = 0, max = 10_000))]
    pub slow_start_delay_ms: u64,
    /// Behaviour of window commands while an unmanaged window (dialog, popup) has the focus.
    pub unmanaged_window_operation: UnmanagedWindowOperation,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            window_hiding: HidingBehaviour::Hide,
            focus_follows_mouse: false,
            mouse_follows_focus: true,
            cross_monitor_move: CrossMonitorMove::Insert,
            new_window: NewWindowBehaviour::Create,
            new_window_position: InsertPosition::End,
            new_window_monitor: NewWindowMonitor::Focused,
            follow_activation: true,
            float_override: false,
            float_non_resizable: true,
            resize_delta: 50,
            workspace_back_and_forth: false,
            default_workspaces: ["1", "2", "3", "4", "5"].iter().map(|s| (*s).to_owned()).collect(),
            global_work_area_offset: Sides::default(),
            slow_start_delay_ms: 400,
            unmanaged_window_operation: UnmanagedWindowOperation::NoOp,
        }
    }
}

/// Layout defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LayoutSettings {
    /// Layout of workspaces that do not set one.
    pub default: Layout,
    /// Inset applied to every container (the gap between two windows is twice this value).
    #[schemars(range(min = 0, max = 500))]
    pub container_padding: i32,
    /// Inset applied to the work area.
    #[schemars(range(min = 0, max = 500))]
    pub workspace_padding: i32,
    /// No padding when a workspace shows a single container.
    pub smart_gaps: bool,
    /// Scale paddings with the monitor's DPI (values are then logical pixels).
    pub scale_with_dpi: bool,
    /// Visible columns of the scrolling layout.
    #[schemars(range(min = 1, max = 8))]
    pub scrolling_columns: usize,
    /// Layouts used by `cycle-layout`.
    pub cycle: Vec<Layout>,
}

impl Default for LayoutSettings {
    fn default() -> Self {
        Self {
            default: Layout::Bsp,
            container_padding: 8,
            workspace_padding: 8,
            smart_gaps: false,
            scale_with_dpi: true,
            scrolling_columns: 2,
            cycle: Layout::BUILTIN.to_vec(),
        }
    }
}

/// How focus borders are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BorderImplementation {
    /// Windows 11 DWM border colours. Zero overhead, width fixed by the OS.
    #[default]
    System,
    /// A transparent overlay window drawn by Tessera (any width, works on Windows 10).
    Overlay,
}

/// Corner style of overlay borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BorderStyle {
    /// Rounded on Windows 11, square on Windows 10.
    #[default]
    System,
    /// Rounded corners.
    Rounded,
    /// Square corners.
    Square,
}

/// Border colours per window state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BorderColors {
    /// Focused window that is alone in its container.
    pub single: Color,
    /// Focused window in a stack.
    pub stack: Color,
    /// Focused window on a workspace in monocle mode.
    pub monocle: Color,
    /// Focused floating window.
    pub floating: Color,
    /// Unfocused windows (system implementation only).
    pub unfocused: Color,
    /// Unfocused windows that lie in front of another window, with `transparency.front_border`
    /// (system implementation only).
    pub front: Color,
}

impl Default for BorderColors {
    fn default() -> Self {
        // Catppuccin Mocha inspired defaults.
        Self {
            single: Color::rgb(0x89, 0xb4, 0xfa),
            stack: Color::rgb(0xa6, 0xe3, 0xa1),
            monocle: Color::rgb(0xf3, 0x8b, 0xa8),
            floating: Color::rgb(0xf9, 0xe2, 0xaf),
            unfocused: Color::rgb(0x45, 0x47, 0x5a),
            front: Color::rgb(0xcb, 0xa6, 0xf7),
        }
    }
}

/// Focus border settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BorderSettings {
    /// Draw focus borders (default `true`).
    pub enabled: bool,
    /// How borders are drawn (default `system`).
    pub implementation: BorderImplementation,
    /// Width of overlay borders in logical pixels.
    #[schemars(range(min = 0, max = 50))]
    pub width: i32,
    /// Distance between the window and the overlay border (negative values overlap the window).
    #[schemars(range(min = -50, max = 50))]
    pub offset: i32,
    /// Corner style of overlay borders.
    pub style: BorderStyle,
    /// Border colours per window state.
    pub colors: BorderColors,
}

impl Default for BorderSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            implementation: BorderImplementation::System,
            width: 3,
            offset: 0,
            style: BorderStyle::System,
            colors: BorderColors::default(),
        }
    }
}

/// Which unfocused windows become transparent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TransparencyMode {
    /// Every unfocused window gets `alpha`.
    #[default]
    Uniform,
    /// An unfocused window that lies in front of another visible window stays opaque; the others
    /// get `alpha`. Which window lies in front is estimated from always-on-top windows and the
    /// order in which windows had the focus.
    Overlap,
    /// Unfocused untiled windows (floating, sticky, scratchpad, windows of workspaces without
    /// tiling) get `floating_alpha`, tiled ones `alpha`.
    Floating,
}

/// Transparency of unfocused windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TransparencySettings {
    /// Make unfocused windows transparent (default `false`).
    pub enabled: bool,
    /// Opacity of unfocused windows (0-255).
    pub alpha: u8,
    /// Which unfocused windows become transparent: `uniform`, `overlap` or `floating`.
    pub mode: TransparencyMode,
    /// Opacity of unfocused untiled windows in the mode `floating` (0-255, `255` = opaque).
    pub floating_alpha: u8,
    /// Give unfocused windows that lie in front of another window the border colour
    /// `border.colors.front`, in every mode (needs `enabled = true`; system border implementation
    /// only, Windows 11).
    pub front_border: bool,
}

impl Default for TransparencySettings {
    fn default() -> Self {
        Self { enabled: false, alpha: 230, mode: TransparencyMode::Uniform, floating_alpha: 255, front_border: false }
    }
}

/// Easing curve of window animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Easing {
    /// Constant speed.
    Linear,
    /// Cubic ease-out (fast start, slow end).
    #[default]
    EaseOutCubic,
    /// Cubic ease-in-out (slow start and end).
    EaseInOutCubic,
    /// Quintic ease-out (stronger deceleration than cubic).
    EaseOutQuint,
    /// Ease-out that slightly overshoots the target before settling.
    EaseOutBack,
}

impl Easing {
    /// Evaluates the curve for `t` in `0..=1`.
    #[must_use]
    pub fn apply(self, t: f32) -> f32 {
        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 1.0 };
        match self {
            Self::Linear => t,
            Self::EaseOutCubic => 1.0 - (1.0 - t).powi(3),
            Self::EaseInOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Self::EaseOutQuint => 1.0 - (1.0 - t).powi(5),
            Self::EaseOutBack => {
                let c1 = 1.70158;
                let c3 = c1 + 1.0;
                1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
            }
        }
    }
}

/// Window movement animations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AnimationSettings {
    /// Animate window movements (default `false`).
    pub enabled: bool,
    /// Duration of one animation in milliseconds (default 160).
    #[schemars(range(min = 0, max = 2000))]
    pub duration_ms: u32,
    /// Frames per second of animations (default 60).
    #[schemars(range(min = 1, max = 240))]
    pub fps: u32,
    /// Easing curve (default `ease-out-cubic`).
    pub easing: Easing,
}

impl Default for AnimationSettings {
    fn default() -> Self {
        Self { enabled: false, duration_ms: 160, fps: 60, easing: Easing::EaseOutCubic }
    }
}

/// When the stackbar (tabs above stacked containers) is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum StackbarMode {
    /// Never show the stackbar.
    Never,
    /// Show the stackbar on containers with more than one window.
    #[default]
    OnStack,
    /// Show the stackbar on every container.
    Always,
}

/// Stackbar appearance.
///
/// The tabs are drawn with per-pixel alpha: the alpha channel of every colour counts
/// (`"#1c1c20cc"` is a translucent tab; alpha `00` makes a surface invisible, and clicks on it
/// reach the window below). The defaults follow the dark palette of the settings app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct StackbarSettings {
    /// When the stackbar is shown (default `on-stack`).
    pub mode: StackbarMode,
    /// Height in logical pixels.
    #[schemars(range(min = 8, max = 200))]
    pub height: i32,
    /// Maximum width of each tab in logical pixels (tabs get narrower when they do not fit).
    #[schemars(range(min = 20, max = 2000))]
    pub tab_width: i32,
    /// Space between two tabs in logical pixels (default 4).
    #[schemars(range(min = 0, max = 100))]
    pub gap: i32,
    /// Radius of the upper corners of the tabs in logical pixels (default 6; 0 = square).
    #[schemars(range(min = 0.0, max = 100.0))]
    pub corner_radius: f32,
    /// Show the program icon at the left of each tab (default `true`).
    pub show_icons: bool,
    /// Font family of the tab titles.
    pub font_family: String,
    /// Font size of the tab titles in points (default 10, about the size of the bar's text).
    #[schemars(range(min = 4.0, max = 72.0))]
    pub font_size: f32,
    /// Background colour of the focused window's tab (in other stacks: the line below their
    /// visible tab).
    pub focused_background: Color,
    /// Text colour of the focused window's tab.
    pub focused_text: Color,
    /// Background colour of the other tabs.
    pub unfocused_background: Color,
    /// Text colour of the other tabs.
    pub unfocused_text: Color,
}

impl Default for StackbarSettings {
    fn default() -> Self {
        Self {
            mode: StackbarMode::OnStack,
            height: 28,
            tab_width: 180,
            gap: 4,
            corner_radius: 6.0,
            show_icons: true,
            font_family: "Segoe UI Variable Text".into(),
            font_size: 10.0,
            // The dark palette of the settings app: its primary accent (white text has more than
            // 4.5:1 on it), and its page colour at 80 % with its text colour.
            focused_background: Color::rgb(0x6a, 0x4b, 0xf0),
            focused_text: Color::rgb(0xff, 0xff, 0xff),
            unfocused_background: Color::rgba(0x1c, 0x1c, 0x20, 0xcc),
            unfocused_text: Color::rgb(0xf2, 0xf2, 0xf5),
        }
    }
}

/// Switches the layout of a workspace when it holds at least `min_windows` containers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutRule {
    /// Minimum number of containers for the rule to apply.
    pub min_windows: usize,
    /// Layout used from that number of containers on.
    pub layout: Layout,
}

/// Configuration of one workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WorkspaceSettings {
    /// Workspace name (unique per monitor).
    pub name: String,
    /// Layout of the workspace (`None` uses `layout.default`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    /// Layouts that apply from a minimum number of containers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layout_rules: Vec<LayoutRule>,
    /// Container padding in logical pixels (`None` uses `layout.container_padding`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 500))]
    pub container_padding: Option<i32>,
    /// Workspace padding in logical pixels (`None` uses `layout.workspace_padding`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 500))]
    pub workspace_padding: Option<i32>,
    /// Whether windows on this workspace are tiled (default true).
    pub tiling: bool,
    /// Mirroring applied to the layout.
    pub flip: Flip,
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            name: String::new(),
            layout: None,
            layout_rules: Vec::new(),
            container_padding: None,
            workspace_padding: None,
            tiling: true,
            flip: Flip::default(),
        }
    }
}

impl WorkspaceSettings {
    /// Default settings for a workspace with the given name.
    #[must_use]
    pub fn named(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Self::default() }
    }
}

/// Criteria that identify a physical monitor. All given criteria must match.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MonitorMatch {
    /// Position index (monitors sorted left to right, then top to bottom).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 31))]
    pub index: Option<usize>,
    /// Substring of the device id / instance path (stable across reboots).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Substring of the monitor's friendly name (e.g. "DELL U2720Q").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Substring of the monitor serial number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
}

impl MonitorMatch {
    /// Returns `true` if no criterion is set.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.index.is_none() && self.id.is_none() && self.name.is_none() && self.serial.is_none()
    }
}

/// Configuration of one monitor.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MonitorSettings {
    /// Alias used to reference this monitor in rules (`monitor = "left"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Which physical monitor this entry applies to. Empty = the next unassigned monitor.
    #[serde(rename = "match", skip_serializing_if = "MonitorMatch::is_empty")]
    pub matcher: MonitorMatch,
    /// Additional insets of this monitor's work area in logical pixels.
    pub work_area_offset: Sides,
    /// The workspaces of this monitor.
    pub workspaces: Vec<WorkspaceSettings>,
}

/// The scratchpad: size, monitor and behaviour of its window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ScratchpadSettings {
    /// Width of the scratchpad window (pixels or percent of the work area, default 60%).
    pub width: Length,
    /// Height of the scratchpad window (pixels or percent of the work area, default 60%).
    pub height: Length,
    /// The monitor the scratchpad window is shown on (index or configured monitor name). Not set:
    /// the focused monitor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitor: Option<MonitorRef>,
    /// Keep the windows of the scratchpad above all other windows (default `false`). An
    /// `always_on_top` rule of the window wins.
    pub always_on_top: bool,
    /// Hide the scratchpad window as soon as another window gets the focus; its own dialogs and
    /// popups keep it shown (default `false`: it stays where it is, behind the focused window).
    pub hide_on_focus_loss: bool,
}

impl Default for ScratchpadSettings {
    fn default() -> Self {
        Self {
            width: Length::Percent(60.0),
            height: Length::Percent(60.0),
            monitor: None,
            always_on_top: false,
            hide_on_focus_loss: false,
        }
    }
}

/// All settings consumed by the window manager state machine.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WmSettings {
    /// General behaviour (`[general]`).
    pub general: GeneralSettings,
    /// Layout defaults (`[layout]`).
    pub layout: LayoutSettings,
    /// Custom layouts by name (`[layouts.<name>]`).
    pub layouts: BTreeMap<String, CustomLayout>,
    /// Focus borders (`[border]`).
    pub border: BorderSettings,
    /// Transparency of unfocused windows (`[transparency]`).
    pub transparency: TransparencySettings,
    /// Window movement animations (`[animation]`).
    pub animation: AnimationSettings,
    /// Stackbar appearance (`[stackbar]`).
    pub stackbar: StackbarSettings,
    /// Per monitor configuration (`[[monitors]]`).
    pub monitors: Vec<MonitorSettings>,
    /// Window rules (`[[rules]]`).
    pub rules: Vec<Rule>,
    /// The scratchpad (`[scratchpad]`).
    pub scratchpad: ScratchpadSettings,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_endpoints() {
        for e in
            [Easing::Linear, Easing::EaseOutCubic, Easing::EaseInOutCubic, Easing::EaseOutQuint, Easing::EaseOutBack]
        {
            assert!((e.apply(0.0)).abs() < 1e-4, "{e:?}");
            assert!((e.apply(1.0) - 1.0).abs() < 1e-4, "{e:?}");
            assert!(e.apply(f32::NAN).is_finite());
        }
    }

    #[test]
    fn workspace_settings_deserialize() {
        let w: WorkspaceSettings = serde_json::from_str(
            r#"{"name":"dev","layout":"vertical-stack","layout_rules":[{"min_windows":4,"layout":"grid"}]}"#,
        )
        .unwrap();
        assert_eq!(w.layout, Some(Layout::VerticalStack));
        assert!(w.tiling);
        assert_eq!(w.layout_rules[0].layout, Layout::Grid);
    }
}
