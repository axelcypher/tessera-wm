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
    MoveResizeEnded { window: WindowId, rect: Rect, cursor: Point },
    /// The set of monitors or their geometry changed.
    MonitorsChanged(Vec<MonitorInfo>),
    /// The mouse entered a top level window (used for focus follows mouse).
    MouseEnteredWindow(WindowId),
    /// A scheduled re-check of a window (see [`Effect::Recheck`]).
    Recheck(WindowInfo),
}

/// Kind of focus border to draw around a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BorderKind {
    Single,
    Stack,
    Monocle,
    Floating,
    Unfocused,
}

/// An operation the platform layer must perform. Effects are emitted in the order they must be
/// applied: positions, then shows, then hides, then focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Move/resize a window to a visible frame rectangle.
    Position {
        window: WindowId,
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
        window: WindowId,
        move_cursor: bool,
    },
    /// Give focus to the desktop (used when switching to an empty workspace).
    FocusDesktop {
        monitor_rect: Rect,
        move_cursor: bool,
    },
    Minimize(WindowId),
    Maximize(WindowId),
    Restore(WindowId),
    Close(WindowId),
    /// Set (or clear with `None`) the opacity of a window.
    SetAlpha {
        window: WindowId,
        alpha: Option<u8>,
    },
    /// Set (or clear with `None`) the border state of a window.
    SetBorder {
        window: WindowId,
        kind: Option<BorderKind>,
    },
    /// Ask the platform to send an [`Event::Recheck`] for this window after a delay.
    Recheck {
        window: WindowId,
        delay_ms: u64,
    },
    /// Launch a program.
    Exec(String),
    /// The observable state changed (subscribers should be notified).
    StateChanged(&'static str),
}
