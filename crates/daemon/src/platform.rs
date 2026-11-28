//! The operating system interface used by the manager.
//!
//! The manager is written against this trait so that the complete daemon logic (event
//! translation, command dispatch, session handling, crash recovery, hotkey modes, companion
//! supervision) can be tested on any platform with a simulated desktop. The Windows
//! implementation lives in `crate::win`.

use std::io;
use std::path::Path;
use std::time::Duration;

use tessera_common::desktop::IconChanges;
use tessera_config::Hotkey;
use tessera_core::settings::HidingBehaviour;
use tessera_core::{Effect, MonitorInfo, Point, WindowId, WindowInfo, WmSettings};

use crate::desktop_icons::Look;
use crate::hotkeys::KeyBinding;

/// A companion process (bar, FX service) started by the daemon.
pub trait Companion: Send {
    /// Exit code if the process has exited (`Some(-1)` when it was killed without a code).
    fn try_wait(&mut self) -> io::Result<Option<i32>>;
    /// Terminates the process.
    fn kill(&mut self);
    /// Process id.
    fn id(&self) -> u32;
    /// Asks the process to exit on its own (to shut down cleanly, e.g. switch LEDs off and
    /// repaint the desktop). Returns whether the request was delivered; the default cannot ask.
    fn request_close(&mut self) -> bool {
        false
    }
}

impl Companion for std::process::Child {
    fn try_wait(&mut self) -> io::Result<Option<i32>> {
        Ok(std::process::Child::try_wait(self)?.map(|s| s.code().unwrap_or(-1)))
    }

    fn kill(&mut self) {
        let _ = std::process::Child::kill(self);
        let _ = self.wait();
    }

    fn id(&self) -> u32 {
        std::process::Child::id(self)
    }
}

/// Status shown by the tray icon.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrayStatus {
    /// Window management is paused.
    pub paused: bool,
    /// Tooltip text.
    pub tooltip: String,
    /// The version of Tessera an update is offered for (the menu gets an entry to install it).
    pub update: Option<String>,
}

/// Operating system services needed by the manager.
pub trait Platform {
    /// Monotonic time in milliseconds.
    fn now_ms(&self) -> u64;
    /// Current information about a top level window; `None` if it does not exist (any more) or
    /// is not a top level window.
    fn window_info(&mut self, window: WindowId) -> Option<WindowInfo>;
    /// Whether the handle still refers to a window.
    fn is_window(&mut self, window: WindowId) -> bool;
    /// Whether the window is maximized (cheap check used for location change notifications).
    fn is_maximized(&mut self, window: WindowId) -> bool;
    /// Whether the window is borderless fullscreen and was not put there by Tessera (cheap check
    /// used for location change notifications), see [`tessera_core::WindowFlags::fullscreen`].
    fn is_fullscreen(&mut self, _window: WindowId) -> bool {
        false
    }
    /// All top level windows in z-order (topmost first).
    fn top_level_windows(&mut self) -> Vec<WindowId>;
    /// The file description in the version resource of an executable (`Google Chrome` for
    /// `chrome.exe`), which application specific hotkeys can match (whkd's application names).
    /// `None` if the executable has none or cannot be read. Must not block for long: reading the
    /// version resource touches the disk, so the Windows implementation reads it in the
    /// background (see [`Self::prefetch_file_description`]) and waits for it only briefly.
    fn file_description(&mut self, _exe_path: &str) -> Option<String> {
        None
    }
    /// An executable whose window got the focus: its file description may be asked for soon (a
    /// hotkey with application specific bindings), so it can be read in the background now.
    fn prefetch_file_description(&mut self, _exe_path: &str) {}
    /// The foreground window.
    fn foreground_window(&mut self) -> Option<WindowId>;
    /// The connected monitors.
    fn monitors(&mut self) -> Vec<MonitorInfo>;
    /// Mouse cursor position.
    fn cursor_position(&mut self) -> Point;
    /// Whether the daemon runs elevated.
    fn elevated(&self) -> bool;

    /// Applies new settings to the effect executor (hiding behaviour, borders, animation).
    fn configure(&mut self, settings: &WmSettings);
    /// Applies an effect. `Recheck`, `Exec` and `StateChanged` are handled by the manager and
    /// never passed here.
    fn apply(&mut self, effect: &Effect);
    /// Makes the given hotkeys the registered set. Failures are reported asynchronously with
    /// [`crate::msg::Msg::HotkeyErrors`].
    fn set_hotkeys(&mut self, hotkeys: Vec<KeyBinding>);
    /// Lets the focused application receive a registered key combination that was just pressed
    /// (an application specific binding says so).
    fn pass_through(&mut self, key: Hotkey);
    /// Enables or disables mouse tracking for focus follows mouse.
    fn set_focus_follows_mouse(&mut self, enabled: bool);
    /// Processes whose windows are managed (location changes are only observed for these).
    fn set_watched_processes(&mut self, pids: Vec<u32>);
    /// Updates the tray icon.
    fn set_tray_status(&mut self, status: &TrayStatus);
    /// Shows a desktop notification (tray balloon).
    fn notify(&mut self, title: &str, body: &str);
    /// Announces a new version of Tessera: a notification that asks whether to install it when
    /// clicked ([`crate::msg::TrayCommand::InstallUpdate`]).
    fn notify_update(&mut self, title: &str, body: &str) {
        self.notify(title, body);
    }
    /// Launches a program from a command line.
    fn exec(&mut self, command_line: &str) -> io::Result<()>;
    /// Opens a file or directory with its default application.
    fn open_path(&mut self, path: &Path);
    /// Starts a companion program located next to the daemon executable. The platform sends
    /// [`crate::msg::Msg::CompanionExited`] when the process ends (the manager also checks its
    /// companions once a minute, in case a notification is lost).
    fn spawn_companion(&mut self, name: &str, args: &[String]) -> io::Result<Box<dyn Companion>>;
    /// Asks the platform thread to exit its message loop.
    fn quit(&mut self);
    /// A window was destroyed: drop everything remembered about it (handles are reused).
    /// Called for every destroyed window, so it must be cheap for windows the platform never
    /// touched.
    fn forget_window(&mut self, _window: WindowId) {}
    /// The window manager stopped managing a live window (`unmanage`, its application hid it, see
    /// [`tessera_core::WindowManager::hidden_windows`]), or gave up one it kept hidden without
    /// showing it: drop what is remembered about hiding and placing it. Tessera must not move it
    /// any more (it is no longer where Tessera wanted it once the user moved it), and later
    /// requests for it (a restore when its application shows it again, an unmaximize) are
    /// carried out at once. What is known about its style (transparency, title bar) stays. The
    /// default forgets everything.
    fn release_window(&mut self, window: WindowId) {
        self.forget_window(window);
    }
    /// The window manager no longer keeps a window hidden that Tessera hid, and Tessera did not
    /// show it: the user restored it, its application showed it (or hid it, closed to the
    /// tray). Like [`Self::release_window`], except that an [`Effect::Unmaximize`] deferred
    /// until the window is shown is carried out now if the window is visible: the core asked for
    /// it and takes the window's reports of the maximized state for stale until it is done. The
    /// default only releases the window.
    fn release_hidden(&mut self, window: WindowId) {
        self.release_window(window);
    }
    /// A minimized window that Tessera manages was restored (by anyone): it is moved to the frame
    /// Tessera last asked for (a position requested while it was minimized is only applied by a
    /// show otherwise, and one that a minimize still queued at the time swallowed is lost),
    /// unless the user moved the window since (see [`Self::moved_by_user`]) or it moved elsewhere
    /// outside the tiling layout (see [`Self::moved_elsewhere`]). Not called for other windows.
    fn window_restored(&mut self, _window: WindowId) {}
    /// The user started or finished moving or resizing a window, managed or not: positions
    /// Tessera requested earlier no longer say where it is (focus follows mouse aims at the
    /// window's real frame, a restore leaves it there) and pending corrections of them must not
    /// move it.
    fn moved_by_user(&mut self, _window: WindowId) {}
    /// Whether the user holds the primary mouse button down right now (also with swapped
    /// buttons). A window that appears meanwhile is usually being dragged (a tab torn out of a
    /// browser) and is managed only once the button is released.
    fn primary_button_down(&mut self) -> bool {
        false
    }
    /// A managed window outside the tiling layout (floating, sticky, in the scratchpad, on a
    /// workspace without tiling) changed its location without a move of the user's
    /// (`Win+Arrow`, the application itself): if it is no longer at the frame Tessera last asked
    /// for, that frame no longer says where it belongs, and a restore leaves it where it is.
    /// Pending corrections of a move of Tessera's still run.
    fn moved_elsewhere(&mut self, _window: WindowId) {}
    /// Waits at most `timeout` until the style changes requested so far (transparency, title
    /// bars) have been carried out; they may run asynchronously. Returns the windows whose
    /// changes are still outstanding because their application does not respond, or `None` if
    /// that is not known (the wait timed out). Used when Tessera stops.
    fn flush_styles(&mut self, _timeout: Duration) -> Option<Vec<WindowId>> {
        Some(Vec::new())
    }
    /// Whether title bars are given back asynchronously and each restore is confirmed with
    /// [`crate::msg::Msg::TitlebarRestored`] once it was carried out. Until then the window stays
    /// in the crash recovery list. If `false`, a restore counts as done when it is requested.
    fn confirms_titlebars(&self) -> bool {
        false
    }
    /// The HTTP client the community rules are downloaded with (WinHTTP on Windows).
    fn community_http(&self) -> Box<dyn crate::community::Http> {
        crate::community::system_http()
    }
    /// The clock of the community rules updater.
    fn community_clock(&self) -> Box<dyn crate::community::Clock> {
        Box::new(crate::community::SystemClock)
    }
    /// The HTTP client the updater asks GitHub with (WinHTTP on Windows).
    fn update_http(&self) -> Box<dyn crate::community::Http> {
        crate::community::system_http()
    }
    /// The clock of the updater.
    fn update_clock(&self) -> Box<dyn crate::community::Clock> {
        Box::new(crate::community::SystemClock)
    }
    /// The updater's dialog and installer.
    fn update_system(&self) -> Box<dyn crate::updater::System> {
        crate::updater::system()
    }
    /// A previous instance of Tessera hid the window (`how`); the caller verified its identity.
    /// An [`Effect::Show`] for it undoes exactly that, whatever the current hiding behaviour.
    fn adopt_hidden(&mut self, _window: WindowId, _how: HidingBehaviour) {}
    /// Whether the [`Effect::Show`] or [`Effect::Hide`] of `window` just applied is not echoed
    /// although the core expects it to be (a restore or a minimize, with minimize-hiding): the
    /// show was skipped because its application hid the window since Tessera minimized it
    /// (restoring it would show what its application hid), or the window was minimized already
    /// when it was hidden. The default echoes every request.
    fn unechoed(&mut self, _window: WindowId) -> bool {
        false
    }
    /// Removes the transparency a previous instance of Tessera left on a window (it crashed or
    /// was killed). The caller verified the window's identity. Must not touch windows that use
    /// layering for their own purposes (colour keys).
    fn reset_alpha(&mut self, window: WindowId) {
        self.apply(&Effect::SetAlpha { window, alpha: None });
    }
    /// Gives back the title bar a previous instance of Tessera removed (it crashed or was
    /// killed). The caller verified the window's identity.
    fn restore_titlebar(&mut self, window: WindowId) {
        self.apply(&Effect::SetTitlebar { window, visible: true });
    }
    /// Gives the desktop icon view a look (shown or hidden, opacity). Carried out off the manager
    /// thread (Explorer may not respond); problems are reported with
    /// [`crate::msg::Msg::DesktopIcons`]. [`Look::NORMAL`] undoes everything Tessera changed.
    fn set_desktop_icons(&mut self, _look: Look) {}
    /// A previous instance of Tessera changed the desktop icons and did not undo it (it crashed
    /// or was killed): undoes what it changed (`changes`, from the recovery list), see
    /// [`tessera_common::desktop::IconChanges`].
    fn reset_desktop_icons(&mut self, _changes: IconChanges) {
        self.set_desktop_icons(Look::NORMAL);
    }
    /// What Tessera's changes to the desktop icons still in place are (the style worker's
    /// knowledge; after [`Self::flush_styles`] at a stop: what Explorer did not let it undo).
    fn desktop_icons_changed(&self) -> IconChanges {
        IconChanges::default()
    }
    /// What the desktop icon view looks like now, read from the window: only the view the style
    /// worker knows, the one Tessera changed (`None`: not known, the view was not found, or it is
    /// a new view the worker has not seen yet, such as the one a restarted Explorer created).
    /// Only reads; asks Explorer nothing.
    fn desktop_icons_look(&mut self) -> Option<Look> {
        None
    }
    /// Enables or disables the reports of activity over the visible desktop
    /// ([`crate::msg::Msg::DesktopActivity`], for auto-hiding the desktop icons).
    fn set_desktop_tracking(&mut self, _enabled: bool) {}
}
