//! Messages exchanged between the daemon's threads.
//!
//! Everything that happens — desktop notifications, hotkeys, IPC requests, configuration
//! changes, tray menu clicks — is turned into a [`Msg`] and sent to the manager thread, which is
//! the only thread that touches the window manager state. This keeps the state machine
//! single-threaded and the order of events well defined.

use std::sync::{Arc, OnceLock};

use tessera_config::Hotkey;
use tessera_core::WindowId;
use tessera_ipc::{Peer, Request, Response};

/// Kind of a raw desktop notification (a WinEvent on Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RawKind {
    /// `EVENT_OBJECT_SHOW`.
    Shown,
    /// `EVENT_OBJECT_UNCLOAKED`.
    Uncloaked,
    /// `EVENT_OBJECT_HIDE`.
    Hidden,
    /// `EVENT_OBJECT_CLOAKED`.
    Cloaked,
    /// `EVENT_OBJECT_DESTROY`.
    Destroyed,
    /// `EVENT_SYSTEM_MINIMIZESTART`.
    MinimizeStart,
    /// `EVENT_SYSTEM_MINIMIZEEND`.
    MinimizeEnd,
    /// `EVENT_SYSTEM_FOREGROUND`.
    Foreground,
    /// `EVENT_SYSTEM_MOVESIZESTART`.
    MoveSizeStart,
    /// `EVENT_SYSTEM_MOVESIZEEND`.
    MoveSizeEnd,
    /// `EVENT_OBJECT_NAMECHANGE`.
    NameChanged,
    /// `EVENT_OBJECT_LOCATIONCHANGE` (only delivered for processes with managed windows).
    LocationChanged,
}

/// A raw desktop notification about a top level window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawEvent {
    /// What happened.
    pub kind: RawKind,
    /// The window it happened to.
    pub window: WindowId,
}

/// Commands from the tray icon menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// Pause or resume window management.
    TogglePause,
    /// Reload the configuration.
    Reload,
    /// Open the configuration file in the default editor.
    OpenConfig,
    /// Open the log directory.
    OpenLogs,
    /// Launch the settings application.
    OpenSettings,
    /// Restart the bar and the FX service.
    RestartCompanions,
    /// Ask whether to install the update offered (the menu entry or a click on its
    /// notification).
    InstallUpdate,
    /// Stop Tessera.
    Quit,
}

/// An IPC request waiting for its response.
#[derive(Debug)]
pub struct IpcCall {
    /// The request.
    pub request: Request,
    /// The process that sent it (used to refuse privileged commands from unelevated clients
    /// while the daemon runs elevated).
    pub peer: Peer,
    /// Where the response goes.
    pub reply: tokio::sync::oneshot::Sender<Response>,
}

/// A message for the manager thread.
#[derive(Debug)]
pub enum Msg {
    /// A desktop notification.
    Raw(RawEvent),
    /// A registered hotkey was pressed.
    Hotkey(Hotkey),
    /// Result of a hotkey registration request (failed registrations only).
    HotkeyErrors(Vec<(Hotkey, String)>),
    /// A request from a client.
    Ipc(IpcCall),
    /// A configuration file changed.
    ConfigChanged,
    /// Monitors, resolution, DPI or the work area changed (debounced by the manager).
    DisplayChanged,
    /// The session was locked (`true`) or unlocked (`false`).
    SessionLocked(bool),
    /// The system resumed from sleep or hibernation.
    Resumed,
    /// The mouse moved onto another top level window (focus follows mouse).
    MouseEntered(WindowId),
    /// A tray menu command.
    Tray(TrayCommand),
    /// A stackbar tab was clicked.
    StackbarClicked(WindowId),
    /// A companion process (bar, FX service) exited.
    CompanionExited,
    /// The title bar of a window was given back (see [`crate::platform::Platform::confirms_titlebars`]).
    TitlebarRestored(WindowId),
    /// The community rules compiled for the configuration, a new version of them, or what the
    /// configured rules override changed (from the updater thread).
    CommunityRules(std::sync::Arc<crate::community::Prepared>),
    /// The update thread found a new version of Tessera, or none is offered any more.
    Update(crate::updater::UpdateNotice),
    /// Activity over the desktop: the mouse moved over the visible desktop, or a key was typed
    /// while the desktop has the focus (reported at most once per second, and only while
    /// [`crate::platform::Platform::set_desktop_tracking`] asks for it).
    DesktopActivity,
    /// The taskbar was created (`TaskbarCreated`): Explorer started again, or rebuilt its taskbar
    /// (after a DPI change, for example).
    ShellRestarted,
    /// What the platform found out about the desktop icon view.
    DesktopIcons(crate::desktop_icons::IconsReport),
    /// Stop the daemon (logoff, shutdown, console close).
    Shutdown(&'static str),
}

/// A stop request that overtakes the messages already queued.
///
/// When the session ends, Windows terminates the process a few seconds after
/// `WM_ENDSESSION`; restoring the windows must not wait behind a flood of desktop notifications.
/// The requester sets the signal *and* sends [`Msg::Shutdown`] (to wake the manager); the
/// manager checks the signal before every message.
#[derive(Debug, Clone, Default)]
pub struct StopSignal(Arc<OnceLock<&'static str>>);

impl StopSignal {
    /// Requests the stop (the first reason wins).
    pub fn request(&self, reason: &'static str) {
        let _ = self.0.set(reason);
    }

    /// The reason, once a stop was requested.
    #[must_use]
    pub fn requested(&self) -> Option<&'static str> {
        self.0.get().copied()
    }
}
