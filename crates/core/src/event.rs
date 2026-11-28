//! Inputs (events reported by the platform) and outputs (effects the platform must apply).

use serde::{Deserialize, Serialize};

use crate::geometry::{Point, Rect};
use crate::model::MonitorInfo;
use crate::window::{WindowId, WindowInfo};

/// Something that happened on the desktop.
///
/// The [`WindowInfo`] carried by an event must describe the window at the time the event is
/// *processed*, not when the OS raised it: events can be queued behind other work, and a window
/// that was visible when it was activated may have been hidden since.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A window became visible (created, shown, uncloaked) or should be (re-)evaluated.
    WindowShown(WindowInfo),
    /// A window was hidden. The info reflects the window's current state (it may have been shown
    /// again since, which makes the notification stale).
    WindowHidden(WindowInfo),
    /// A window was destroyed.
    WindowDestroyed(WindowId),
    /// A window was minimized. The info reflects the window's current state.
    WindowMinimized(WindowInfo),
    /// A window was restored from the minimized state.
    WindowRestored(WindowInfo),
    /// A window became the foreground window. `None` means the desktop or an unknown window.
    WindowFocused(Option<WindowInfo>),
    /// The title of a window changed.
    WindowTitleChanged(WindowInfo),
    /// The user started dragging or resizing a window.
    MoveResizeStarted(WindowId),
    /// The user finished dragging or resizing a window.
    MoveResizeEnded {
        /// The window that was dragged or resized.
        window: WindowId,
        /// The window's visible frame rectangle after the operation.
        rect: Rect,
        /// Mouse cursor position when the operation ended (selects the target monitor and drop
        /// position).
        cursor: Point,
    },
    /// The set of monitors or their geometry changed.
    MonitorsChanged(Vec<MonitorInfo>),
    /// The mouse entered a top level window (used for focus follows mouse).
    MouseEnteredWindow(WindowId),
    /// A scheduled re-check of a window (see [`Effect::Recheck`]).
    Recheck(WindowInfo),
    /// A window that is not managed appeared, was activated or renamed while the user held the
    /// primary mouse button: typically a tab torn out of a browser (or another tabbed
    /// application) that follows the mouse and may be dropped into another window. It is not
    /// managed until an [`Event::HeldReleased`] (or [`Event::Recheck`]), which the platform sends
    /// once the button is released (see [`crate::wm::WindowManager::is_held`]); after 30 seconds
    /// it is managed anyway.
    WindowHeld(WindowId),
    /// The mouse button that held a window (see [`Event::WindowHeld`]) was released, or the time
    /// limit passed: the window is re-evaluated like after [`Event::Recheck`] and, if it is
    /// managed now, placed where it was dropped (like a managed window dragged there).
    HeldReleased {
        /// The window, as it is now.
        info: WindowInfo,
        /// Mouse cursor position (selects the target monitor and drop position).
        cursor: Point,
    },
    /// The window's state changed without a show/hide (e.g. it was maximized or restored via
    /// its title bar, or moved by the application).
    WindowStateChanged(WindowInfo),
}

/// Kind of focus border to draw around a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BorderKind {
    /// Focused window that is the only window of its container.
    Single,
    /// Focused window in a container with more than one window (a stack).
    Stack,
    /// Focused window on a workspace in monocle mode.
    Monocle,
    /// Focused floating (or otherwise untiled) window.
    Floating,
    /// Window that does not have the focus (only drawn by the system border implementation).
    Unfocused,
}

/// One tab of a [`Stackbar`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackbarTab {
    /// The window shown by the tab.
    pub window: WindowId,
    /// Its title.
    pub title: String,
}

/// A tab bar drawn above a container with several windows (see the `[stackbar]` settings).
/// The space is reserved by the layout: the windows of the container start below it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stackbar {
    /// Screen rectangle of the bar.
    pub rect: Rect,
    /// Tabs in stack order.
    pub tabs: Vec<StackbarTab>,
    /// Index of the visible (focused) tab.
    pub focused: usize,
    /// The container has the focus.
    pub active: bool,
}

/// An operation the platform layer must perform. Effects are emitted in the order they must be
/// applied; see the "Effects" section of [`crate::wm`] for the exact order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Move/resize a window to a visible frame rectangle.
    Position {
        /// The window to move.
        window: WindowId,
        /// Target visible frame rectangle.
        rect: Rect,
        /// The window moves to another monitor (the platform may need to apply the position twice
        /// because of DPI changes).
        cross_monitor: bool,
        /// Animate the movement if animations are enabled.
        animate: bool,
    },
    /// Make a window visible (according to the configured hiding behaviour).
    Show(WindowId),
    /// Hide a window (according to the configured hiding behaviour).
    Hide(WindowId),
    /// Activate a window.
    Focus {
        /// The window to activate.
        window: WindowId,
        /// Also move the mouse cursor onto the window (mouse follows focus).
        move_cursor: bool,
    },
    /// Give focus to the desktop (used when switching to an empty workspace).
    FocusDesktop {
        /// Rectangle of the monitor whose desktop receives the focus.
        monitor_rect: Rect,
        /// Also move the mouse cursor onto that monitor (mouse follows focus).
        move_cursor: bool,
    },
    /// Minimize a window.
    Minimize(WindowId),
    /// Maximize a window natively. The Windows daemon leaves an invisible window (hidden with
    /// `SW_HIDE`) alone; a minimized one (also one minimize-hiding keeps minimized) is restored
    /// to the maximized state, which brings it on screen.
    Maximize(WindowId),
    /// Restore a minimized or maximized window (an explicit user request such as `focus-app`).
    /// A hidden window must stay hidden: the restore is applied when the window is shown again.
    Restore(WindowId),
    /// End the native maximization of a window (Tessera tiles it again). Unlike
    /// [`Effect::Restore`], a minimized window must stay minimized (it restores to its normal
    /// size later) and a hidden window must stay hidden: applied when it becomes visible again,
    /// with an [`Effect::Show`] or a restore, or when the window manager no longer lists it in
    /// [`crate::wm::WindowManager::hidden_windows`] without having shown it (the user or its
    /// application brought it back). Until then the window manager takes the window's reports of
    /// the maximized state for stale.
    Unmaximize(WindowId),
    /// Ask a window to close.
    Close(WindowId),
    /// Set (or clear with `None`) the opacity of a window.
    SetAlpha {
        /// The window to change.
        window: WindowId,
        /// Opacity from `0` (invisible) to `255` (opaque); `None` removes the transparency.
        alpha: Option<u8>,
    },
    /// Remove (`visible: false`) or restore the title bar of a window (`WS_CAPTION`). Only
    /// requested for windows that have a title bar; the window keeps its outer size.
    SetTitlebar {
        /// The window to change.
        window: WindowId,
        /// Whether the title bar is shown.
        visible: bool,
    },
    /// Set (or clear with `None`) the border state of a window.
    SetBorder {
        /// The window to change.
        window: WindowId,
        /// Border to draw; `None` removes the border.
        kind: Option<BorderKind>,
    },
    /// Ask the platform to send an [`Event::Recheck`] for this window after a delay.
    Recheck {
        /// The window to re-check.
        window: WindowId,
        /// Delay before the re-check in milliseconds.
        delay_ms: u64,
    },
    /// Launch a program.
    Exec(String),
    /// Replace the displayed stackbars with this set (empty: remove all).
    Stackbars(Vec<Stackbar>),
    /// The observable state changed (subscribers should be notified).
    StateChanged(&'static str),
}
