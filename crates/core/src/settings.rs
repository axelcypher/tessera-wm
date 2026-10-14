//! Window manager settings. These types are deserialized directly from the `tessera.toml`
//! configuration file (see the `tessera-config` crate) and consumed by the state machine.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::geometry::Sides;
use crate::layout::{CustomLayout, Flip, Layout};
use crate::rules::{Length, Rule};

/// How windows on inactive workspaces are hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HidingBehaviour {
    /// `SW_HIDE`: windows disappear from the taskbar while their workspace is inactive.
    #[default]
    Hide,
    /// Minimize: windows stay in the taskbar; restoring one switches to its workspace.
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
    #[default]
    End,
    AfterFocused,
    Start,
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
    pub window_hiding: HidingBehaviour,
    pub focus_follows_mouse: bool,
    pub mouse_follows_focus: bool,
    pub cross_monitor_move: CrossMonitorMove,
    pub new_window: NewWindowBehaviour,
    pub new_window_position: InsertPosition,
    pub new_window_monitor: NewWindowMonitor,
    /// Switch to a window's workspace when it activates itself (e.g. a notification click).
    pub follow_activation: bool,
    /// Float all windows that are not matched by a tile/manage rule.
    pub float_override: bool,
    /// Float windows that cannot be resized (dialog-like windows).
    pub float_non_resizable: bool,
    /// Pixels a `resize-edge` command moves an edge.
    pub resize_delta: i32,
    /// Focusing the already focused workspace switches to the previous one.
    pub workspace_back_and_forth: bool,
    /// Workspace names for monitors that have no `[[monitors]]` entry.
    pub default_workspaces: Vec<String>,
    /// Offset applied to the work area of every monitor.
    pub global_work_area_offset: Sides,
    /// Delay before re-checking windows of applications with the `slow-start` option.
    pub slow_start_delay_ms: u64,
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
    pub container_padding: i32,
    /// Inset applied to the work area.
    pub workspace_padding: i32,
    /// No padding when a workspace shows a single container.
    pub smart_gaps: bool,
    /// Scale paddings with the monitor's DPI (values are then logical pixels).
    pub scale_with_dpi: bool,
    /// Visible columns of the scrolling layout.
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
    Rounded,
    Square,
}

/// Border colours per window state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BorderColors {
    pub single: Color,
    pub stack: Color,
    pub monocle: Color,
    pub floating: Color,
    pub unfocused: Color,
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
        }
    }
}

/// Focus border settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BorderSettings {
    pub enabled: bool,
    pub implementation: BorderImplementation,
    /// Width of overlay borders in logical pixels.
    pub width: i32,
    /// Distance between the window and the overlay border (negative values overlap the window).
    pub offset: i32,
    pub style: BorderStyle,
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

/// Transparency of unfocused windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TransparencySettings {
    pub enabled: bool,
    /// Opacity of unfocused windows (0-255).
    pub alpha: u8,
}

impl Default for TransparencySettings {
    fn default() -> Self {
        Self { enabled: false, alpha: 230 }
    }
}

/// Easing curve of window animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Easing {
    Linear,
    #[default]
    EaseOutCubic,
    EaseInOutCubic,
    EaseOutQuint,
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
    pub enabled: bool,
    pub duration_ms: u32,
    pub fps: u32,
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
    Never,
    #[default]
    OnStack,
    Always,
}

/// Stackbar appearance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct StackbarSettings {
    pub mode: StackbarMode,
    /// Height in logical pixels.
    pub height: i32,
    /// Width of each tab in logical pixels.
    pub tab_width: i32,
    pub font_family: String,
    pub font_size: f32,
    pub focused_background: Color,
    pub focused_text: Color,
    pub unfocused_background: Color,
    pub unfocused_text: Color,
}

impl Default for StackbarSettings {
    fn default() -> Self {
        Self {
            mode: StackbarMode::OnStack,
            height: 28,
            tab_width: 180,
            font_family: "Segoe UI Variable Text".into(),
            font_size: 12.0,
            focused_background: Color::rgb(0x89, 0xb4, 0xfa),
            focused_text: Color::rgb(0x1e, 0x1e, 0x2e),
            unfocused_background: Color::rgb(0x31, 0x32, 0x44),
            unfocused_text: Color::rgb(0xcd, 0xd6, 0xf4),
        }
    }
}

/// Switches the layout of a workspace when it holds at least `min_windows` containers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutRule {
    pub min_windows: usize,
    pub layout: Layout,
}

/// Configuration of one workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WorkspaceSettings {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layout_rules: Vec<LayoutRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container_padding: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_padding: Option<i32>,
    /// Whether windows on this workspace are tiled (default true).
    pub tiling: bool,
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
    pub work_area_offset: Sides,
    pub workspaces: Vec<WorkspaceSettings>,
}

/// Scratchpad window size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ScratchpadSettings {
    pub width: Length,
    pub height: Length,
}

impl Default for ScratchpadSettings {
    fn default() -> Self {
        Self { width: Length::Percent(60.0), height: Length::Percent(60.0) }
    }
}

/// All settings consumed by the window manager state machine.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WmSettings {
    pub general: GeneralSettings,
    pub layout: LayoutSettings,
    pub layouts: BTreeMap<String, CustomLayout>,
    pub border: BorderSettings,
    pub transparency: TransparencySettings,
    pub animation: AnimationSettings,
    pub stackbar: StackbarSettings,
    pub monitors: Vec<MonitorSettings>,
    pub rules: Vec<Rule>,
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
