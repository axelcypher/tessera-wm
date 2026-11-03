//! Window identity and the metadata the platform layer reports about a window.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

/// Opaque window identifier (the `HWND` value on Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct WindowId(pub u64);

impl fmt::Display for WindowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

impl std::str::FromStr for WindowId {
    type Err = String;

    /// Parses a handle as written by [`fmt::Display`] (`0x1a2b`) or in decimal (`6699`).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let t = s.trim();
        let parsed = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
            Some(hex) => u64::from_str_radix(hex, 16),
            None => t.parse::<u64>(),
        };
        match parsed {
            Ok(0) => Err("a window handle is never 0".to_owned()),
            Ok(v) => Ok(Self(v)),
            Err(_) => Err(format!("invalid window handle '{t}' (expected e.g. 0x1a2b or 6699)")),
        }
    }
}

/// Style information about a window, gathered by the platform layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct WindowFlags {
    /// `IsWindowVisible`.
    pub visible: bool,
    /// `IsIconic`.
    pub minimized: bool,
    /// `IsZoomed`.
    pub maximized: bool,
    /// Covers its whole monitor without a frame (borderless fullscreen games, video players,
    /// browsers in fullscreen mode) and was not put there by Tessera. Treated like a native
    /// maximization: Tessera stops positioning the window until it leaves fullscreen.
    pub fullscreen: bool,
    /// DWM cloaked (for example on another virtual desktop or a suspended UWP app).
    pub cloaked: bool,
    /// Has `WS_CAPTION`.
    pub caption: bool,
    /// Has `WS_THICKFRAME` (user resizable).
    pub resizable: bool,
    /// Has `WS_POPUP`.
    pub popup: bool,
    /// Has `WS_CHILD`.
    pub child: bool,
    /// Has `WS_EX_TOOLWINDOW`.
    pub tool_window: bool,
    /// Has `WS_EX_APPWINDOW`.
    pub app_window: bool,
    /// Has `WS_EX_NOACTIVATE`.
    pub no_activate: bool,
    /// Has `WS_EX_LAYERED`.
    pub layered: bool,
    /// Has `WS_EX_TRANSPARENT`: clicks go through it (overlays, drag images). Never managed.
    pub transparent: bool,
    /// Has `WS_EX_TOPMOST`.
    pub topmost: bool,
    /// Has `WS_EX_DLGMODALFRAME`.
    pub dialog_frame: bool,
    /// Has an owner window (`GW_OWNER`).
    pub owned: bool,
    /// Belongs to an elevated process while the window manager is not elevated (UIPI prevents
    /// moving such windows).
    pub elevated: bool,
}

/// Everything the window manager knows about a window.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct WindowInfo {
    /// Window handle.
    pub id: WindowId,
    /// Id of the owning process.
    pub pid: u32,
    /// Window title.
    pub title: String,
    /// Window class name.
    pub class: String,
    /// Executable file name, e.g. `firefox.exe`.
    pub exe: String,
    /// Full path of the executable.
    pub path: String,
    /// Creation time of the owning process (platform specific ticks, `0` if unknown). Together
    /// with `pid` it identifies the process across window handle reuse.
    pub process_started: u64,
    /// Visible frame rectangle (excluding invisible resize borders).
    pub rect: Rect,
    /// Window style information.
    pub flags: WindowFlags,
}

impl WindowInfo {
    /// A short human readable description for logs.
    #[must_use]
    pub fn describe(&self) -> String {
        format!("{} [{}] \"{}\" ({})", self.id, self.exe, truncate(&self.title, 60), self.class)
    }
}

fn truncate(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Window classes that belong to the Windows shell and must never be managed.
pub const SYSTEM_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "#32768",
    "tooltips_class32",
    "SysShadow",
    "Windows.Internal.Shell.TabProxyWindow",
    "ApplicationManager_ImmersiveShellWindow",
    "EdgeUiInputTopWndClass",
    "LockScreenControllerProxyWindow",
    "Shell_InputSwitchTopLevelWindow",
    "Xaml_WindowedPopupClass",
    "TaskListThumbnailWnd",
    "TaskSwitcherWnd",
    "IME",
    "MSCTFIME UI",
    "Shell_LightDismissOverlay",
    "Microsoft.UI.Content.PopupWindowSiteBridge",
    "DesktopWindowXamlSource",
    // Tessera's own bar (other Tessera windows belong to the daemon process and are skipped).
    "TesseraBar",
];

/// Executables that belong to the Windows shell and must never be managed.
pub const SYSTEM_EXES: &[&str] = &[
    "shellexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
    "startmenuexperiencehost.exe",
    "lockapp.exe",
    "textinputhost.exe",
    "screenclippinghost.exe",
    "peopleexperiencehost.exe",
    "widgets.exe",
    "gamebar.exe",
    "gamebarftserver.exe",
];

/// Returns `true` for windows that are part of the operating system shell.
#[must_use]
pub fn is_system_window(info: &WindowInfo) -> bool {
    SYSTEM_CLASSES.iter().any(|c| info.class.eq_ignore_ascii_case(c))
        || SYSTEM_EXES.iter().any(|e| info.exe.eq_ignore_ascii_case(e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_windows_detected() {
        let tray = WindowInfo { class: "Shell_TrayWnd".into(), exe: "explorer.exe".into(), ..WindowInfo::default() };
        assert!(is_system_window(&tray));
        let search = WindowInfo { class: "Foo".into(), exe: "SearchHost.exe".into(), ..WindowInfo::default() };
        assert!(is_system_window(&search));
        let app = WindowInfo { class: "MozillaWindowClass".into(), exe: "firefox.exe".into(), ..WindowInfo::default() };
        assert!(!is_system_window(&app));
    }

    #[test]
    fn describe_truncates_unicode_safely() {
        let w = WindowInfo { title: "ä".repeat(100), ..WindowInfo::default() };
        assert!(w.describe().contains(&"ä".repeat(60)));
    }
}
