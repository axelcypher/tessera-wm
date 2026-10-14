//! The mover thread: window animations and delayed position fix-ups.
//!
//! Animations interpolate the window rectangle and move the window with asynchronous
//! `SetWindowPos` calls, so a hung application can never stall the thread. A fix-up re-applies
//! a position shortly after a move between monitors with different DPI: the application resizes
//! itself in response to `WM_DPICHANGED` and the invisible border width changes with the DPI.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use tessera_core::Rect;
use tessera_core::settings::Easing;

use super::info::{frame_rect, window_rect};
use super::platform::{Offsets, set_window_pos};

/// Requests for the mover thread. Windows are identified by their raw handle value.
#[derive(Debug, Clone, Copy)]
pub enum MoveCmd {
    /// Animate from the current position to `to` (a window rectangle, invisible borders
    /// included).
    Animate {
        /// Window handle.
        hwnd: isize,
        /// Start rectangle.
        from: Rect,
        /// Target rectangle.
        to: Rect,
        /// Duration.
        duration: Duration,
        /// Easing curve.
        easing: Easing,
        /// Frames per second.
        fps: u32,
    },
    /// Stop animating a window (it is about to be moved directly).
    Cancel(isize),
    /// Re-check the position of a window after `delay` and correct it to show the visible frame
    /// `frame`.
    Fixup {
        /// Window handle.
        hwnd: isize,
        /// Desired visible frame.
        frame: Rect,
        /// Delay.
        delay: Duration,
    },
}

struct Animation {
    from: Rect,
    to: Rect,
    start: Instant,
    duration: Duration,
    easing: Easing,
    frame: Duration,
    last: Rect,
}

fn lerp(a: i32, b: i32, t: f32) -> i32 {
    (a as f32 + (b as f32 - a as f32) * t).round() as i32
}

/// Interpolates between two rectangles.
#[must_use]
pub fn interpolate(from: Rect, to: Rect, t: f32) -> Rect {
    Rect::new(
        lerp(from.x, to.x, t),
        lerp(from.y, to.y, t),
        lerp(from.width, to.width, t),
        lerp(from.height, to.height, t),
    )
}

impl Animation {
    fn at(&self, now: Instant) -> (Rect, bool) {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= self.duration || self.duration.is_zero() {
            return (self.to, true);
        }
        let t = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        (interpolate(self.from, self.to, self.easing.apply(t)), false)
    }
}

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
    let mut animations: HashMap<isize, Animation> = HashMap::new();
    let mut fixups: HashMap<isize, (Rect, Instant)> = HashMap::new();
    loop {
        let now = Instant::now();
        let next_frame = animations.values().map(|a| a.frame).min();
        let next_fixup = fixups.values().map(|(_, at)| at.saturating_duration_since(now)).min();
        let timeout = match (next_frame, next_fixup) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let cmd = match timeout {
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
        let now = Instant::now();
        match cmd {
            Some(MoveCmd::Animate { hwnd, from, to, duration, easing, fps }) => {
                // Continue from the current animated position when re-targeted mid-flight.
                let from = animations.get(&hwnd).map_or(from, |a| a.last);
                let frame = Duration::from_millis(1000 / u64::from(fps.clamp(10, 240)));
                animations.insert(hwnd, Animation { from, to, start: now, duration, easing, frame, last: from });
                fixups.remove(&hwnd);
            }
            Some(MoveCmd::Cancel(hwnd)) => {
                animations.remove(&hwnd);
                fixups.remove(&hwnd);
            }
            Some(MoveCmd::Fixup { hwnd, frame, delay }) => {
                fixups.insert(hwnd, (frame, now + delay));
            }
            None => {}
        }
        animations.retain(|raw, a| {
            let (rect, done) = a.at(now);
            if rect != a.last || done {
                set_window_pos(hwnd(*raw), rect);
                a.last = rect;
            }
            !done
        });
        let due: Vec<isize> = fixups.iter().filter(|(_, (_, at))| *at <= now).map(|(h, _)| *h).collect();
        for raw in due {
            if let Some((frame, _)) = fixups.remove(&raw) {
                fixup(hwnd(raw), frame);
            }
        }
    }
}

fn fixup(h: windows::Win32::Foundation::HWND, frame: Rect) {
    let (Some(win), Some(visible)) = (window_rect(h), frame_rect(h)) else { return };
    if visible == frame {
        return;
    }
    let offsets = Offsets::measure(win, visible);
    set_window_pos(h, offsets.expand(frame));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_endpoints() {
        let a = Rect::new(0, 0, 100, 100);
        let b = Rect::new(100, 50, 300, 200);
        assert_eq!(interpolate(a, b, 0.0), a);
        assert_eq!(interpolate(a, b, 1.0), b);
        assert_eq!(interpolate(a, b, 0.5), Rect::new(50, 25, 200, 150));
    }
}
