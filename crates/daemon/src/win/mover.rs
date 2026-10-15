//! The mover thread: window animations and delayed position fix-ups.
//!
//! Animations interpolate the window rectangle and move the window with asynchronous
//! `SetWindowPos` calls, so a hung application can never stall the thread. A fix-up re-applies
//! a position shortly after a move between monitors with different DPI: the application resizes
//! itself in response to `WM_DPICHANGED` and the invisible border width changes with the DPI.
//! What the thread does when is decided by the portable [`crate::motion::MoverState`].

use std::time::Instant;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tessera_core::Rect;
use windows::Win32::UI::WindowsAndMessaging::IsIconic;

use super::info::{frame_rect, window_rect};
use super::platform::{Offsets, set_window_pos};
use crate::motion::{MoveAction, MoverState};

/// Requests for the mover thread. Windows are identified by their raw handle value.
pub type MoveCmd = crate::motion::MoveCmd<isize>;

/// Handle to the mover thread.
#[derive(Debug, Clone)]
pub struct Mover {
    tx: Sender<MoveCmd>,
}

impl Mover {
    /// Starts the thread.
    pub fn spawn() -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        std::thread::Builder::new().name("tessera-mover".into()).spawn(move || run(&rx))?;
        Ok(Self { tx })
    }

    /// Sends a request (ignored if the thread is gone).
    pub fn send(&self, cmd: MoveCmd) {
        let _ = self.tx.send(cmd);
    }
}

fn hwnd(raw: isize) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(raw as *mut std::ffi::c_void)
}

fn run(rx: &Receiver<MoveCmd>) {
    let start = Instant::now();
    let mut state: MoverState<isize> = MoverState::default();
    loop {
        let cmd = match state.next_wakeup(start.elapsed()) {
            Some(t) => match rx.recv_timeout(t) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            },
        };
        if let Some(cmd) = cmd {
            state.handle(cmd, start.elapsed());
        }
        for action in state.due(start.elapsed()) {
            match action {
                MoveAction::SetPos(raw, rect) => set_window_pos(hwnd(raw), rect),
                MoveAction::Fixup(raw, frame) => fixup(hwnd(raw), frame),
            }
        }
    }
}

fn fixup(h: windows::Win32::Foundation::HWND, frame: Rect) {
    // SAFETY: IsIconic accepts any value.
    if unsafe { IsIconic(h).as_bool() } {
        // A minimized window cannot be measured; a position requested meanwhile is applied when
        // it is shown.
        return;
    }
    let (Some(win), Some(visible)) = (window_rect(h), frame_rect(h)) else { return };
    if visible == frame {
        return;
    }
    let offsets = Offsets::measure(win, visible);
    set_window_pos(h, offsets.expand(frame));
}
