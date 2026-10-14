//! The operating system interface used by the manager.
//!
//! The manager is written against this trait so that the complete daemon logic (event
//! translation, command dispatch, session handling, crash recovery, hotkey modes, companion
//! supervision) can be tested on any platform with a simulated desktop. The Windows
//! implementation lives in `crate::win`.

use std::io;
use std::path::Path;

use tessera_config::Hotkey;
use tessera_core::settings::HidingBehaviour;
use tessera_core::{Effect, MonitorInfo, Point, WindowId, WindowInfo, WmSettings};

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
    /// `None` if the executable has none or cannot be read.
    fn file_description(&mut self, _exe_path: &str) -> Option<String> {
        None
    }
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
    fn forget_window(&mut self, _window: WindowId) {}
    /// A previous instance of Tessera hid the window (`how`); the caller verified its identity.
    /// An [`Effect::Show`] for it undoes exactly that, whatever the current hiding behaviour.
    fn adopt_hidden(&mut self, _window: WindowId, _how: HidingBehaviour) {}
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
}
