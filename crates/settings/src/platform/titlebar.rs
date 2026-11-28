//! The custom title bar of the settings window: egui draws the title bar (app icon, tabs,
//! search, status and its own minimize, maximize and close buttons) where Windows would draw
//! the caption.
//!
//! The window keeps its normal frame (winit's `decorations = true`: `WS_OVERLAPPEDWINDOW` with a
//! sizing border), so the DWM shadow, the rounded corners, Aero snap, the system menu and the
//! resize borders stay native. A window subclass ([`TitleBar`], Windows only) changes two
//! things: `WM_NCCALCSIZE` moves the top of the client area up to the top of the window (the
//! caption is gone, the side and bottom borders stay), and `WM_NCHITTEST` answers for the title
//! bar row from the [`Layout`] the UI writes every frame. Its empty parts are the caption, so
//! dragging, double-clicking to maximize and the system menu are done by Windows; the maximize
//! button answers `HTMAXBUTTON`, so Windows 11 shows its snap layouts when it is hovered; the top
//! few pixels are the top resize edge. Everything else (tabs, search, minimize, close) is client
//! area that egui handles itself.
//!
//! The geometry ([`hit_test`], [`client_top_inset`], [`point_from_lparam`]) is plain code,
//! compiled and tested on every platform.

/// A rectangle in physical pixels, relative to the top-left of the client area. `right` and
/// `bottom` are exclusive.
#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct PxRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
impl PxRect {
    pub(crate) const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    /// Whether the point lies inside (an empty rectangle contains nothing).
    pub(crate) const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Where the title bar's parts are, written by the UI every frame.
#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Layout {
    /// Height of the title bar row in physical px (0 = no custom title bar yet: everything is client).
    pub height: i32,
    /// The maximize button.
    pub max_button: PxRect,
    /// Parts egui handles itself (tabs, search, status, minimize, close): HTCLIENT.
    pub interactive: Vec<PxRect>,
}

/// What a point of the client area is, for `WM_NCHITTEST`.
#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    /// egui handles it (`HTCLIENT`).
    Client,
    /// The empty title bar: drag, double-click to maximize, system menu (`HTCAPTION`).
    Caption,
    /// The top resize edge (`HTTOP`).
    Top,
    /// The top-left resize corner (`HTTOPLEFT`).
    TopLeft,
    /// The top-right resize corner (`HTTOPRIGHT`).
    TopRight,
    /// The maximize button (`HTMAXBUTTON`, which brings the snap layouts of Windows 11).
    MaxButton,
}

/// The state of the maximize button, which egui cannot see itself: the pointer over it is in the
/// non-client area as far as Windows (and so winit) is concerned.
#[cfg_attr(any(not(test), not(windows)), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct ButtonState {
    /// The pointer is over the button.
    pub hovered: bool,
    /// The left button went down on the button and has not been released yet.
    pub pressed: bool,
}

/// How many resize-border widths the top corners reach into the title bar from the left and
/// right edge of the client area. Together with the side border outside the client area this
/// makes a corner about three borders wide, which is easy to grab, like the corner of a standard
/// frame.
#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
const CORNER_BORDERS: i32 = 2;

/// What the point (`x`, `y`) of the client area is.
///
/// `x`, `y`: the point in client coordinates (physical px); `width`: client width; `border`: the
/// resize border thickness in px (frame + padded border at the window's DPI); `maximized`.
///
/// When not maximized, the top `border` rows are the top resize edge, ahead of everything in the
/// title bar (a button there would leave no way to resize at that spot); within
/// [`CORNER_BORDERS`] × `border` of the left or right edge they are the corners. A maximized
/// window cannot be resized, so it has no such edge. The rest of the title bar row is the
/// maximize button, an interactive part or else the caption; below the title bar everything is
/// client. Without a title bar (`layout.height` 0) everything is client: the edge belongs to the
/// title bar row, and without one the UI's own content is there.
#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
pub(crate) fn hit_test(x: i32, y: i32, width: i32, border: i32, maximized: bool, layout: &Layout) -> Hit {
    if layout.height <= 0 {
        return Hit::Client;
    }
    if !maximized && y < border {
        let corner = border.saturating_mul(CORNER_BORDERS);
        return if x < corner {
            Hit::TopLeft
        } else if x >= width.saturating_sub(corner) {
            Hit::TopRight
        } else {
            Hit::Top
        };
    }
    if y >= layout.height {
        Hit::Client
    } else if layout.max_button.contains(x, y) {
        Hit::MaxButton
    } else if layout.interactive.iter().any(|r| r.contains(x, y)) {
        Hit::Client
    } else {
        Hit::Caption
    }
}

/// How far below the top of the window rectangle the client area starts (`WM_NCCALCSIZE`):
/// right at the top normally, so the title bar row is client area. A maximized window is placed
/// with its frame (`frame_y`, the sizing frame, plus `padded`, the padded border) beyond the
/// edges of the monitor, so there the client area starts below it and nothing of the title bar
/// is cut off.
#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
pub(crate) const fn client_top_inset(maximized: bool, frame_y: i32, padded: i32) -> i32 {
    if maximized { frame_y.saturating_add(padded) } else { 0 }
}

/// The screen point packed into the `LPARAM` of mouse messages such as `WM_NCHITTEST` (what
/// `GET_X_LPARAM` and `GET_Y_LPARAM` give): two signed 16-bit values, negative on monitors left
/// of or above the primary one. Whatever is above the low 32 bits is ignored.
#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
pub(crate) const fn point_from_lparam(lparam: isize) -> (i32, i32) {
    let x = (lparam & 0xFFFF) as u16 as i16;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16;
    (x as i32, y as i32)
}

#[cfg(windows)]
#[cfg_attr(not(test), allow(unused_imports))] // used by the title bar of the window, integrated in ui/mod.rs
pub(crate) use win::TitleBar;

/// The window subclass.
///
/// Memory: [`TitleBar`] and the subclass procedure share one `Arc<Shared>`. The subclass owns a
/// reference of its own, handed to `SetWindowSubclass` as the reference data (a raw pointer from
/// `Arc::into_raw`). That reference is released exactly once (`Shared::installed` decides who
/// does it), and only after the procedure can no longer be called with it: by `TitleBar::drop`
/// after `RemoveWindowSubclass` succeeded, or by the procedure itself on `WM_NCDESTROY` (after
/// which the window receives no messages), whichever comes first. If the subclass cannot be
/// removed (dropped on another thread, removal refused), the reference stays with it until
/// `WM_NCDESTROY`. A call of the procedure that is still running further up the stack (the UI
/// may drop the title bar inside a message the procedure passed on) is safe as well: every call
/// takes its own reference on entry and holds it until it returns.
///
/// Every installation gets a subclass id of its own, so a second title bar on the same window
/// (not the intended use) cannot take over the first one's reference data. (Checking for an
/// existing subclass instead would need `GetWindowSubclass`, which the system's comctl32 5.82,
/// loaded without a Common Controls 6 manifest, exports only by ordinal.)
#[cfg(windows)]
#[cfg_attr(not(test), allow(dead_code))] // used by the title bar of the window, integrated in ui/mod.rs
mod win {
    use std::ffi::c_void;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowThreadProcessId, HTCAPTION, HTCLIENT, HTMAXBUTTON, HTTOP, HTTOPLEFT, HTTOPRIGHT,
        IsWindow, IsZoomed, PostMessageW, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SIZE_MAXIMIZED, SIZE_MINIMIZED,
        SM_CXPADDEDBORDER, SM_CYSIZEFRAME, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetWindowPos, WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
        WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_SIZE, WM_SYSCOMMAND,
    };

    use super::{ButtonState, Hit, Layout, client_top_inset, hit_test, point_from_lparam};

    /// The id of the next subclass: the pair of procedure and id identifies a subclass of a
    /// window, and every installation gets its own.
    static NEXT_SUBCLASS_ID: AtomicUsize = AtomicUsize::new(1);

    /// The DPI of a window at 100 % scaling, used when the window's DPI cannot be read.
    const DEFAULT_DPI: u32 = 96;

    /// The state shared by the [`TitleBar`] (UI thread) and the subclass procedure.
    struct Shared {
        /// Where the title bar's parts are.
        layout: Mutex<Layout>,
        hovered: AtomicBool,
        pressed: AtomicBool,
        /// The maximized state last reported by `WM_SIZE`, to notice changes.
        maximized: AtomicBool,
        /// Whether the subclass still owns its reference (see the module documentation); false
        /// as well once the window is destroyed.
        installed: AtomicBool,
        /// Asks egui to draw again.
        repaint: Arc<dyn Fn() + Send + Sync>,
    }

    impl Shared {
        /// Sets `flag` (one of the button or window flags) and asks for a repaint when it
        /// changed. Returns the previous value.
        fn set(&self, flag: &AtomicBool, value: bool) -> bool {
            let old = flag.swap(value, Ordering::Relaxed);
            if old != value {
                (self.repaint)();
            }
            old
        }

        /// Releases the reference the subclass owns, unless that happened already.
        /// `reference` is the reference data given to `SetWindowSubclass`.
        fn release_subclass_reference(&self, reference: usize) {
            if self.installed.swap(false, Ordering::AcqRel) {
                // SAFETY: `reference` came from `Arc::into_raw` in `install`, and the flag makes
                // this its only release. Callers have made sure the procedure is not called with
                // it any more (subclass removed, or the window at WM_NCDESTROY); a call still
                // running holds a reference of its own.
                drop(unsafe { Arc::from_raw(std::ptr::with_exposed_provenance::<Shared>(reference)) });
            }
        }
    }

    /// The custom title bar of a window: a subclass of the window (see the module documentation).
    /// Dropping it removes the subclass and restores the standard caption, if the window still
    /// exists.
    pub(crate) struct TitleBar {
        hwnd: isize,
        /// The id of the subclass.
        id: usize,
        /// The reference data given to `SetWindowSubclass`: the subclass's `Arc<Shared>`.
        reference: usize,
        shared: Arc<Shared>,
    }

    impl std::fmt::Debug for TitleBar {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("TitleBar")
                .field("hwnd", &self.hwnd)
                .field("max_button", &self.max_button())
                .finish_non_exhaustive()
        }
    }

    impl TitleBar {
        /// Subclasses the window. `repaint` is called (on the UI thread) whenever the maximize
        /// button's hover/pressed state or the maximized state changes, so egui redraws. Returns
        /// None if subclassing failed (the window then keeps its normal title bar; the reason is
        /// logged as a warning).
        ///
        /// Must be called on the thread that created the window (the UI thread), as Windows
        /// allows subclassing only there; once per window.
        pub(crate) fn install(hwnd: isize, repaint: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
            let window = HWND(hwnd as *mut c_void);
            // SAFETY: IsWindow accepts any value.
            if hwnd == 0 || !unsafe { IsWindow(Some(window)) }.as_bool() {
                tracing::warn!("no window for the custom title bar; the window keeps the standard one");
                return None;
            }
            let shared = Arc::new(Shared {
                layout: Mutex::default(),
                hovered: AtomicBool::new(false),
                pressed: AtomicBool::new(false),
                maximized: AtomicBool::new(is_zoomed(window)),
                installed: AtomicBool::new(true),
                repaint,
            });
            let id = NEXT_SUBCLASS_ID.fetch_add(1, Ordering::Relaxed);
            let reference = Arc::into_raw(Arc::clone(&shared)).expose_provenance();
            // SAFETY: `subclass_proc` matches SUBCLASSPROC; `reference` stays valid until it is
            // released as described in the module documentation.
            let ok = unsafe { SetWindowSubclass(window, Some(subclass_proc), id, reference) }.as_bool();
            if !ok {
                // The subclass was not installed, so its reference is not used by anyone.
                shared.release_subclass_reference(reference);
                tracing::warn!("cannot subclass the settings window; it keeps the standard title bar");
                return None;
            }
            refresh_frame(window);
            Some(Self { hwnd, id, reference, shared })
        }

        /// Sets where the title bar's parts are (every frame).
        pub(crate) fn set_layout(&self, layout: Layout) {
            let mut current = self.shared.layout.lock().unwrap_or_else(PoisonError::into_inner);
            *current = layout;
        }

        /// Whether the pointer is over the maximize button and whether it is pressed.
        pub(crate) fn max_button(&self) -> ButtonState {
            ButtonState {
                hovered: self.shared.hovered.load(Ordering::Relaxed),
                pressed: self.shared.pressed.load(Ordering::Relaxed),
            }
        }

        /// Whether the window is maximized (false once it is destroyed).
        pub(crate) fn is_maximized(&self) -> bool {
            self.window().is_some_and(is_zoomed)
        }

        /// Maximizes the window, or restores it when it is maximized.
        pub(crate) fn toggle_maximize(&self) {
            if let Some(window) = self.window() {
                toggle_maximize(window);
            }
        }

        /// Minimizes the window.
        pub(crate) fn minimize(&self) {
            if let Some(window) = self.window() {
                post_command(window, SC_MINIMIZE);
            }
        }

        /// The window, while it exists: its handle could belong to another window afterwards.
        fn window(&self) -> Option<HWND> {
            self.shared.installed.load(Ordering::Acquire).then_some(HWND(self.hwnd as *mut c_void))
        }
    }

    impl Drop for TitleBar {
        fn drop(&mut self) {
            // Destroyed already: the procedure released its reference at WM_NCDESTROY.
            let Some(window) = self.window() else { return };
            // SAFETY: plain queries.
            let same_thread = unsafe { GetWindowThreadProcessId(window, None) == GetCurrentThreadId() };
            if !same_thread {
                tracing::warn!("the title bar is dropped on another thread; it stays until the window is destroyed");
                return;
            }
            // SAFETY: removes our own subclass, on the window's thread.
            if !unsafe { RemoveWindowSubclass(window, Some(subclass_proc), self.id) }.as_bool() {
                tracing::warn!("cannot remove the title bar's subclass; it stays until the window is destroyed");
                return;
            }
            self.shared.release_subclass_reference(self.reference);
            refresh_frame(window);
        }
    }

    /// The subclass procedure (see the module documentation for what it changes).
    ///
    /// # Safety
    ///
    /// Called by comctl32 only, with `reference` being the reference data given to
    /// `SetWindowSubclass` in [`TitleBar::install`].
    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        reference: usize,
    ) -> LRESULT {
        let pointer = std::ptr::with_exposed_provenance::<Shared>(reference);
        // SAFETY: comctl32 calls the procedure only while the subclass is installed, and the
        // subclass's reference is released only once that is over (see the module
        // documentation), so `pointer` is a live `Arc<Shared>` here. The reference taken for
        // this call keeps it alive until the call returns, even if the subclass's own reference
        // is released further down the stack.
        let shared = unsafe {
            Arc::increment_strong_count(pointer);
            Arc::from_raw(pointer)
        };
        // A panic must not unwind into Windows: such a message goes on as if it was not handled.
        match catch_unwind(AssertUnwindSafe(|| handle(&shared, (id, reference), hwnd, msg, wparam, lparam))) {
            Ok(result) => result,
            // SAFETY: passes the message on unchanged to the next procedure.
            Err(_) => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
        }
    }

    /// Handles one message of the window for the subclass `(id, reference data)`. Holds no lock
    /// while calling Windows functions that can send messages to the window again.
    fn handle(
        shared: &Shared,
        (id, reference): (usize, usize),
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: passes the message on unchanged to the next procedure (winit's, which hands
        // the frame messages to DefWindowProc).
        let pass_on = || unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        let on_max_button = wparam.0 == HTMAXBUTTON as usize;
        match msg {
            WM_NCCALCSIZE => calc_size(hwnd, wparam, lparam),
            WM_NCHITTEST => {
                // Windows answers for the side and bottom borders, which are outside the client
                // area; the title bar row is inside it.
                let hit = pass_on();
                if hit.0 != HTCLIENT as isize {
                    return hit;
                }
                LRESULT(hit_code(title_bar_hit(shared, hwnd, lparam)) as isize)
            }
            WM_NCMOUSEMOVE => {
                shared.set(&shared.hovered, on_max_button);
                if on_max_button {
                    track_leave(hwnd);
                }
                pass_on()
            }
            WM_NCMOUSELEAVE => {
                shared.set(&shared.hovered, false);
                shared.set(&shared.pressed, false);
                pass_on()
            }
            WM_MOUSEMOVE => {
                // The pointer is on the client area: not over the button any more.
                shared.set(&shared.hovered, false);
                shared.set(&shared.pressed, false);
                pass_on()
            }
            // Handled here, so that DefWindowProc does not run the press loop of its classic
            // button. A double click is a second press.
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if on_max_button => {
                shared.set(&shared.pressed, true);
                LRESULT(0)
            }
            WM_NCLBUTTONUP => {
                let was_pressed = shared.set(&shared.pressed, false);
                if !on_max_button {
                    return pass_on();
                }
                if was_pressed {
                    toggle_maximize(hwnd);
                }
                LRESULT(0)
            }
            WM_SIZE => {
                // Minimizing keeps the state the title bar had before.
                if wparam.0 != SIZE_MINIMIZED as usize {
                    shared.set(&shared.maximized, wparam.0 == SIZE_MAXIMIZED as usize);
                }
                pass_on()
            }
            WM_NCDESTROY => {
                // SAFETY: removes our own subclass; the window receives no further messages.
                let _ = unsafe { RemoveWindowSubclass(hwnd, Some(subclass_proc), id) };
                shared.release_subclass_reference(reference);
                pass_on()
            }
            _ => pass_on(),
        }
    }

    /// `WM_NCCALCSIZE`: lets Windows compute the standard client rectangle, then puts its top
    /// back where the window's top is (see [`client_top_inset`]). The side and bottom borders
    /// stay as Windows computed them.
    fn calc_size(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // With wParam TRUE, lParam points to NCCALCSIZE_PARAMS, whose first rectangle is the
        // proposed window rectangle that becomes the client rectangle; with FALSE it points to
        // that rectangle alone. Either way it is a RECT at the start.
        let rect = lparam.0 as *mut RECT;
        if rect.is_null() {
            // SAFETY: passes the message on unchanged.
            return unsafe { DefSubclassProc(hwnd, WM_NCCALCSIZE, wparam, lparam) };
        }
        // SAFETY: Windows passes a valid rectangle with WM_NCCALCSIZE.
        let top = unsafe { (*rect).top };
        // SAFETY: passes the message on; the procedures below compute the client rectangle in
        // place.
        unsafe { DefSubclassProc(hwnd, WM_NCCALCSIZE, wparam, lparam) };
        let (frame_y, padded) = frame_metrics(hwnd);
        let inset = client_top_inset(is_zoomed(hwnd), frame_y, padded);
        // SAFETY: as above; nothing else uses the rectangle during the call.
        unsafe { (*rect).top = top.saturating_add(inset) };
        LRESULT(0)
    }

    /// What the point of a `WM_NCHITTEST` in the client area is.
    fn title_bar_hit(shared: &Shared, hwnd: HWND, lparam: LPARAM) -> Hit {
        let (x, y) = point_from_lparam(lparam.0);
        let mut point = POINT { x, y };
        let mut client = RECT::default();
        // SAFETY: `point` is a valid location; the function sends no messages.
        let converted = unsafe { ScreenToClient(hwnd, &raw mut point) }.as_bool();
        // SAFETY: `client` is a valid output location; the function sends no messages.
        if !converted || unsafe { GetClientRect(hwnd, &raw mut client) }.is_err() {
            return Hit::Client;
        }
        let (frame_y, padded) = frame_metrics(hwnd);
        let maximized = is_zoomed(hwnd);
        let layout = shared.layout.lock().unwrap_or_else(PoisonError::into_inner);
        hit_test(point.x, point.y, client.right, frame_y.saturating_add(padded), maximized, &layout)
    }

    const fn hit_code(hit: Hit) -> u32 {
        match hit {
            Hit::Client => HTCLIENT,
            Hit::Caption => HTCAPTION,
            Hit::Top => HTTOP,
            Hit::TopLeft => HTTOPLEFT,
            Hit::TopRight => HTTOPRIGHT,
            Hit::MaxButton => HTMAXBUTTON,
        }
    }

    /// The sizing frame and the padded border at the window's DPI, read on every call, so a
    /// window moved to a monitor with other scaling gets the right sizes.
    fn frame_metrics(hwnd: HWND) -> (i32, i32) {
        // SAFETY: plain query; 0 for an invalid window.
        let dpi = match unsafe { GetDpiForWindow(hwnd) } {
            0 => DEFAULT_DPI,
            dpi => dpi,
        };
        // SAFETY: plain queries of system metrics.
        unsafe { (GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi), GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)) }
    }

    fn is_zoomed(hwnd: HWND) -> bool {
        // SAFETY: plain query.
        unsafe { IsZoomed(hwnd) }.as_bool()
    }

    /// Asks Windows for `WM_NCMOUSELEAVE` when the pointer leaves the non-client area.
    fn track_leave(hwnd: HWND) {
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE | TME_NONCLIENT,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: `track` is a valid, initialized structure.
        let _ = unsafe { TrackMouseEvent(&raw mut track) };
    }

    /// Maximizes or restores the window.
    fn toggle_maximize(hwnd: HWND) {
        post_command(hwnd, if is_zoomed(hwnd) { SC_RESTORE } else { SC_MAXIMIZE });
    }

    /// Sends the window command `command` the way the caption buttons do (`WM_SYSCOMMAND`, which
    /// winit watches to keep its minimized state), posted so that it runs after the current
    /// message instead of inside it.
    fn post_command(hwnd: HWND, command: u32) {
        // SAFETY: posts a message without pointers.
        if let Err(e) = unsafe { PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) } {
            tracing::warn!("cannot send a command to the settings window: {e}");
        }
    }

    /// Makes Windows compute the frame again (`WM_NCCALCSIZE`) without moving, resizing,
    /// reordering, activating or showing the window.
    fn refresh_frame(hwnd: HWND) {
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: changes nothing but the frame; no lock is held while it sends messages.
        if let Err(e) = unsafe { SetWindowPos(hwnd, None, 0, 0, 0, 0, flags) } {
            tracing::warn!("cannot update the frame of the settings window: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Hit, Layout, PxRect, client_top_inset, hit_test, point_from_lparam};

    /// The `LPARAM` of a mouse message at (`x`, `y`) (`MAKELPARAM`).
    fn pack(x: i32, y: i32) -> isize {
        ((u32::from(y as u16) << 16) | u32::from(x as u16)) as isize
    }

    /// A title bar 1000 px wide: 40 px high, tabs at 40..300, the maximize button at 908..954
    /// and the close button at 954..1000.
    fn layout() -> Layout {
        Layout {
            height: 40,
            max_button: PxRect::new(908, 0, 954, 40),
            interactive: vec![PxRect::new(40, 0, 300, 40), PxRect::new(954, 0, 1000, 40)],
        }
    }

    #[test]
    fn rectangles_exclude_their_right_and_bottom_edges() {
        let r = PxRect::new(10, 20, 30, 40);
        assert!(r.contains(10, 20) && r.contains(29, 39));
        assert!(!r.contains(30, 20) && !r.contains(10, 40) && !r.contains(9, 20) && !r.contains(10, 19));
        assert!(!PxRect::default().contains(0, 0), "an empty rectangle contains nothing");
    }

    #[test]
    fn the_top_edge_and_its_corners_resize() {
        let (l, border) = (layout(), 8);
        let hit = |x, y| hit_test(x, y, 1000, border, false, &l);
        assert_eq!(hit(500, 0), Hit::Top);
        assert_eq!(hit(500, 7), Hit::Top);
        assert_eq!(hit(500, 8), Hit::Caption, "below the edge");
        assert_eq!(hit(0, 0), Hit::TopLeft);
        assert_eq!(hit(15, 7), Hit::TopLeft, "two borders wide");
        assert_eq!(hit(16, 7), Hit::Top);
        assert_eq!(hit(999, 0), Hit::TopRight);
        assert_eq!(hit(984, 7), Hit::TopRight);
        assert_eq!(hit(983, 7), Hit::Top, "over the close button, which is client below the edge");
        assert_eq!(hit(930, 3), Hit::Top, "the edge wins over the maximize button");
        assert_eq!(hit(100, 3), Hit::Top, "and over the tabs");
    }

    #[test]
    fn buttons_interactive_parts_and_the_caption() {
        let l = layout();
        let hit = |x, y| hit_test(x, y, 1000, 8, false, &l);
        assert_eq!(hit(930, 20), Hit::MaxButton);
        assert_eq!(hit(908, 8), Hit::MaxButton);
        assert_eq!(hit(953, 39), Hit::MaxButton);
        assert_eq!(hit(954, 20), Hit::Client, "the close button");
        assert_eq!(hit(40, 20), Hit::Client, "the tabs");
        assert_eq!(hit(299, 39), Hit::Client);
        assert_eq!(hit(300, 20), Hit::Caption, "right of the tabs");
        assert_eq!(hit(20, 20), Hit::Caption, "left of the tabs (the app icon)");
        assert_eq!(hit(500, 39), Hit::Caption, "the last row of the title bar");
        assert_eq!(hit(500, 40), Hit::Client, "below the title bar");
        assert_eq!(hit(930, 400), Hit::Client);

        let mut overlapping = layout();
        overlapping.interactive.push(PxRect::new(900, 0, 1000, 40));
        assert_eq!(hit_test(930, 20, 1000, 8, false, &overlapping), Hit::MaxButton, "the button comes first");
    }

    #[test]
    fn a_maximized_window_has_no_top_edge() {
        let l = layout();
        let hit = |x, y| hit_test(x, y, 1000, 8, true, &l);
        assert_eq!(hit(500, 0), Hit::Caption);
        assert_eq!(hit(0, 0), Hit::Caption);
        assert_eq!(hit(999, 0), Hit::Client, "the close button reaches the corner");
        assert_eq!(hit(930, 0), Hit::MaxButton);
        assert_eq!(hit(100, 0), Hit::Client);
        assert_eq!(hit(500, 40), Hit::Client);
    }

    #[test]
    fn without_a_title_bar_everything_is_client() {
        let empty = Layout::default();
        for maximized in [false, true] {
            for (x, y) in [(0, 0), (500, 0), (999, 3), (500, 20), (500, 400)] {
                assert_eq!(hit_test(x, y, 1000, 8, maximized, &empty), Hit::Client, "({x}, {y})");
            }
        }
    }

    #[test]
    fn layouts_scaled_for_the_monitor() {
        // Title bar 40 pt high, 1000 pt wide: tabs at 40..300 pt, maximize at 908..954 pt.
        let in_points = layout();
        for (scale, border) in [(1.0_f32, 8), (1.5, 12), (2.0, 16)] {
            let px = |v: i32| (v as f32 * scale).round() as i32;
            let rect = |r: PxRect| PxRect::new(px(r.left), px(r.top), px(r.right), px(r.bottom));
            let l = Layout {
                height: px(in_points.height),
                max_button: rect(in_points.max_button),
                interactive: in_points.interactive.iter().copied().map(rect).collect(),
            };
            let width = px(1000);
            let hit = |x, y| hit_test(px(x), y, width, border, false, &l);
            assert_eq!(hit(500, border - 1), Hit::Top, "at {scale}");
            assert_eq!(hit(500, border), Hit::Caption, "at {scale}");
            assert_eq!(hit(1, 0), Hit::TopLeft, "at {scale}");
            assert_eq!(hit(999, 0), Hit::TopRight, "at {scale}");
            assert_eq!(hit(930, px(20)), Hit::MaxButton, "at {scale}");
            assert_eq!(hit(100, px(20)), Hit::Client, "at {scale}");
            assert_eq!(hit(500, px(20)), Hit::Caption, "at {scale}");
            assert_eq!(hit(500, px(40) - 1), Hit::Caption, "at {scale}");
            assert_eq!(hit(500, px(40)), Hit::Client, "at {scale}");
            assert_eq!(hit_test(px(930), 0, width, border, true, &l), Hit::MaxButton, "at {scale}");
        }
    }

    #[test]
    fn the_client_area_starts_below_the_frame_only_when_maximized() {
        assert_eq!(client_top_inset(false, 4, 4), 0);
        assert_eq!(client_top_inset(false, 8, 8), 0);
        assert_eq!(client_top_inset(true, 4, 4), 8, "100 %");
        assert_eq!(client_top_inset(true, 6, 6), 12, "150 %");
        assert_eq!(client_top_inset(true, 8, 8), 16, "200 %");
    }

    #[test]
    fn points_of_mouse_messages_are_signed() {
        assert_eq!(point_from_lparam(pack(100, 200)), (100, 200));
        assert_eq!(point_from_lparam(pack(-5, -1200)), (-5, -1200), "monitors left of and above the primary one");
        assert_eq!(point_from_lparam(pack(-32768, 32767)), (-32768, 32767));
        assert_eq!(point_from_lparam(pack(-1, 7) as i32 as isize), (-1, 7), "sign extended");
        assert_eq!(point_from_lparam(pack(3, -2) | !0xFFFF_FFFF), (3, -2), "high bits are ignored");
    }

    /// The subclass on a window that is never shown.
    #[cfg(windows)]
    mod window {
        use std::error::Error;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        use windows::Win32::Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
        };
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowRect, HTCAPTION, HTCLIENT, HTLEFT,
            HTMAXBUTTON, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsWindowVisible, MSG, NCCALCSIZE_PARAMS, PM_REMOVE,
            PeekMessageW, RegisterClassExW, SC_MAXIMIZE, SC_MINIMIZE, SIZE_MAXIMIZED, SIZE_MINIMIZED, SIZE_RESTORED,
            SM_CXPADDEDBORDER, SM_CYSIZEFRAME, SendMessageW, WINDOW_EX_STYLE, WINDOWPOS, WM_MOUSEMOVE, WM_NCCALCSIZE,
            WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
            WM_SIZE, WM_SYSCOMMAND, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
        };
        use windows::core::w;

        use super::super::{ButtonState, Layout, PxRect, TitleBar};
        use super::pack;

        type TestResult = Result<(), Box<dyn Error>>;

        unsafe extern "system" fn default_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            // SAFETY: forwards the message unchanged.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        /// A top-level `WS_OVERLAPPEDWINDOW` at (100, 100), 800 × 600, that is never shown
        /// (no `WS_VISIBLE`, no `ShowWindow`); destroyed on drop.
        struct TestWindow(HWND);

        impl TestWindow {
            fn create() -> windows::core::Result<Self> {
                let class = w!("TesseraTitleBarTest");
                // SAFETY: the module handle of this executable.
                let instance = unsafe { GetModuleHandleW(None) }?;
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(default_proc),
                    hInstance: instance.into(),
                    lpszClassName: class,
                    ..Default::default()
                };
                // SAFETY: `wc` is fully initialized; the class name is a static string.
                let atom = unsafe { RegisterClassExW(&raw const wc) };
                // SAFETY: reads the error of the call just made.
                if atom == 0 && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS {
                    return Err(windows::core::Error::from_thread());
                }
                // SAFETY: creates a hidden window of the class registered above on this thread.
                let hwnd = unsafe {
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        class,
                        w!("title bar test"),
                        WS_OVERLAPPEDWINDOW,
                        100,
                        100,
                        800,
                        600,
                        None,
                        None,
                        Some(instance.into()),
                        None,
                    )
                }?;
                Ok(Self(hwnd))
            }

            fn handle(&self) -> isize {
                self.0.0 as isize
            }

            fn send(&self, msg: u32, wparam: usize, lparam: isize) -> isize {
                // SAFETY: the window belongs to this thread; pointers in `lparam` are valid for
                // the call (see the callers).
                unsafe { SendMessageW(self.0, msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
            }

            /// `WM_NCHITTEST` at the screen point (`x`, `y`).
            fn hit_at(&self, x: i32, y: i32) -> u32 {
                self.send(WM_NCHITTEST, 0, pack(x, y)) as u32
            }

            /// `WM_NCHITTEST` at the client point (`x`, `y`).
            fn hit(&self, x: i32, y: i32) -> u32 {
                let p = self.to_screen(x, y);
                self.hit_at(p.x, p.y)
            }

            fn to_screen(&self, x: i32, y: i32) -> POINT {
                let mut p = POINT { x, y };
                // SAFETY: `p` is a valid location.
                let _ = unsafe { ClientToScreen(self.0, &raw mut p) };
                p
            }

            fn window_rect(&self) -> windows::core::Result<RECT> {
                let mut r = RECT::default();
                // SAFETY: `r` is a valid output location.
                unsafe { GetWindowRect(self.0, &raw mut r) }?;
                Ok(r)
            }

            fn client_rect(&self) -> windows::core::Result<RECT> {
                let mut r = RECT::default();
                // SAFETY: `r` is a valid output location.
                unsafe { GetClientRect(self.0, &raw mut r) }?;
                Ok(r)
            }

            /// `WM_NCCALCSIZE` (wParam TRUE) for the window rectangle (100, 100)–(900, 700).
            fn calc_size(&self) -> RECT {
                let mut pos = WINDOWPOS::default();
                let proposed = RECT { left: 100, top: 100, right: 900, bottom: 700 };
                let mut params = NCCALCSIZE_PARAMS { rgrc: [proposed; 3], lppos: &raw mut pos };
                self.send(WM_NCCALCSIZE, 1, (&raw mut params) as isize);
                params.rgrc[0]
            }

            /// Takes the `WM_SYSCOMMAND` posted to the window from the queue, without
            /// dispatching it (the window must stay hidden).
            fn take_command(&self) -> Option<u32> {
                let mut msg = MSG::default();
                // SAFETY: `msg` is a valid output location; removes one posted message of the
                // window.
                let found =
                    unsafe { PeekMessageW(&raw mut msg, Some(self.0), WM_SYSCOMMAND, WM_SYSCOMMAND, PM_REMOVE) };
                found.as_bool().then_some(msg.wParam.0 as u32)
            }

            /// The resize border at the window's DPI, as the subclass computes it.
            fn border(&self) -> i32 {
                // SAFETY: plain queries.
                unsafe {
                    let dpi = GetDpiForWindow(self.0);
                    GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
                }
            }

            fn visible(&self) -> bool {
                // SAFETY: plain query.
                unsafe { IsWindowVisible(self.0) }.as_bool()
            }

            fn destroy(&self) {
                // SAFETY: the window belongs to this thread; destroying it twice only fails.
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }

        impl Drop for TestWindow {
            fn drop(&mut self) {
                self.destroy();
            }
        }

        fn counter() -> (Arc<AtomicUsize>, Arc<dyn Fn() + Send + Sync>) {
            let count = Arc::new(AtomicUsize::new(0));
            let c = Arc::clone(&count);
            (
                count,
                Arc::new(move || {
                    c.fetch_add(1, Ordering::SeqCst);
                }),
            )
        }

        #[test]
        fn the_title_bar_of_a_hidden_window() -> TestResult {
            let window = TestWindow::create()?;
            let standard = TestWindow::create()?; // never subclassed, for comparison
            let (repaints, repaint) = counter();
            let title_bar = TitleBar::install(window.handle(), Arc::clone(&repaint)).ok_or("install failed")?;
            let (_, other) = counter();
            let second = TitleBar::install(window.handle(), Arc::clone(&other)).ok_or("second install failed")?;
            drop(second);
            assert_eq!(Arc::strong_count(&other), 1, "a second title bar has data of its own, freed on drop");
            assert!(TitleBar::install(0, Arc::new(|| {})).is_none(), "no window");

            // The frame: the client area reaches up to the top of the window, the sides and the
            // bottom keep the standard border.
            let ours = window.calc_size();
            let theirs = standard.calc_size();
            assert_eq!(ours.top, 100, "the top stays where it was");
            assert!(theirs.top > 100, "the standard window has a caption");
            assert!(ours.left > 100 && ours.right < 900 && ours.bottom < 700, "{ours:?}");
            assert_eq!((ours.left, ours.right, ours.bottom), (theirs.left, theirs.right, theirs.bottom));
            let (outer, origin) = (window.window_rect()?, window.to_screen(0, 0));
            assert_eq!(origin.y, outer.top, "installing changed the frame at once");
            assert!(origin.x > outer.left);

            // Hit testing, with the title bar laid out like the UI does.
            let width = window.client_rect()?.right;
            let border = window.border();
            let height = border + 32;
            title_bar.set_layout(Layout {
                height,
                max_button: PxRect::new(width - 92, 0, width - 46, height),
                interactive: vec![PxRect::new(40, 0, 200, height), PxRect::new(width - 46, 0, width, height)],
            });
            let row = border + 16;
            assert_eq!(window.hit(width / 2, border / 2), HTTOP);
            assert_eq!(window.hit(1, 1), HTTOPLEFT);
            assert_eq!(window.hit(width - 2, 1), HTTOPRIGHT);
            assert_eq!(window.hit(width - 69, row), HTMAXBUTTON);
            assert_eq!(window.hit(100, row), HTCLIENT, "the tabs");
            assert_eq!(window.hit(width - 20, row), HTCLIENT, "the close button");
            assert_eq!(window.hit(300, row), HTCAPTION);
            assert_eq!(window.hit(300, height + 50), HTCLIENT, "below the title bar");
            assert_eq!(window.hit(-2, 300), HTLEFT, "the side border stays with Windows");

            // The maximize button.
            let at_button = {
                let p = window.to_screen(width - 69, row);
                pack(p.x, p.y)
            };
            let at_caption = {
                let p = window.to_screen(300, row);
                pack(p.x, p.y)
            };
            let state = |hovered, pressed| ButtonState { hovered, pressed };
            let max = HTMAXBUTTON as usize;
            let before = repaints.load(Ordering::SeqCst);
            window.send(WM_NCMOUSEMOVE, max, at_button);
            assert_eq!(title_bar.max_button(), state(true, false));
            assert_eq!(window.send(WM_NCLBUTTONDOWN, max, at_button), 0);
            assert_eq!(title_bar.max_button(), state(true, true));
            assert_eq!(window.take_command(), None, "nothing happens before the button is released");
            assert_eq!(window.send(WM_NCLBUTTONUP, max, at_button), 0);
            assert_eq!(title_bar.max_button(), state(true, false));
            assert_eq!(window.take_command(), Some(SC_MAXIMIZE), "the click maximizes");
            assert_eq!(repaints.load(Ordering::SeqCst), before + 3, "a repaint for every change");
            window.send(WM_NCMOUSEMOVE, max, at_button);
            assert_eq!(repaints.load(Ordering::SeqCst), before + 3, "no repaint without a change");

            window.send(WM_NCLBUTTONUP, max, at_button);
            assert_eq!(window.take_command(), None, "released without a press on the button");
            assert_eq!(window.send(WM_NCLBUTTONDBLCLK, max, at_button), 0);
            assert_eq!(title_bar.max_button(), state(true, true), "a double click is a press");
            window.send(WM_NCMOUSEMOVE, HTCAPTION as usize, at_caption);
            assert_eq!(title_bar.max_button(), state(false, true), "moved off the button, still held");
            window.send(WM_NCLBUTTONUP, HTCAPTION as usize, at_caption);
            assert_eq!(title_bar.max_button(), state(false, false));
            assert_eq!(window.take_command(), None, "released elsewhere");

            window.send(WM_NCLBUTTONDOWN, max, at_button);
            window.send(WM_NCMOUSELEAVE, 0, 0);
            assert_eq!(title_bar.max_button(), state(false, false), "left the non-client area");
            window.send(WM_NCMOUSEMOVE, max, at_button);
            window.send(WM_MOUSEMOVE, 0, pack(300, height + 50));
            assert_eq!(title_bar.max_button(), state(false, false), "moved onto the client area");

            // The window commands of the UI and the maximized state.
            assert!(!title_bar.is_maximized());
            title_bar.toggle_maximize();
            assert_eq!(window.take_command(), Some(SC_MAXIMIZE));
            title_bar.minimize();
            assert_eq!(window.take_command(), Some(SC_MINIMIZE));
            let before = repaints.load(Ordering::SeqCst);
            window.send(WM_SIZE, SIZE_MAXIMIZED as usize, 0);
            assert_eq!(repaints.load(Ordering::SeqCst), before + 1, "maximized");
            window.send(WM_SIZE, SIZE_MAXIMIZED as usize, 0);
            window.send(WM_SIZE, SIZE_MINIMIZED as usize, 0);
            assert_eq!(repaints.load(Ordering::SeqCst), before + 1, "no change");
            window.send(WM_SIZE, SIZE_RESTORED as usize, 0);
            assert_eq!(repaints.load(Ordering::SeqCst), before + 2, "restored");

            // Dropping removes the subclass and brings the standard frame back: the window
            // answers like one that was never subclassed.
            drop(title_bar);
            assert_eq!(Arc::strong_count(&repaint), 1, "the shared state is freed");
            assert_eq!(window.client_rect()?, standard.client_rect()?);
            assert_eq!(window.calc_size(), standard.calc_size());
            for (dx, dy) in [(400, 2), (2, 2), (400, 16), (400, 60), (731, 16), (777, 16), (3, 300), (400, 300)] {
                let (x, y) = (outer.left + dx, outer.top + dy);
                assert_eq!(window.hit_at(x, y), standard.hit_at(x, y), "at ({dx}, {dy}) of the window");
            }
            assert!(!window.visible() && !standard.visible(), "the windows were never shown");
            Ok(())
        }

        #[test]
        fn a_destroyed_window_releases_the_subclass() -> TestResult {
            let window = TestWindow::create()?;
            let (_, repaint) = counter();
            let title_bar = TitleBar::install(window.handle(), Arc::clone(&repaint)).ok_or("install failed")?;
            assert_eq!(Arc::strong_count(&repaint), 2);
            window.destroy();
            assert_eq!(Arc::strong_count(&repaint), 2, "the title bar still holds the shared state");
            assert!(!title_bar.is_maximized());
            title_bar.toggle_maximize();
            title_bar.minimize();
            drop(title_bar);
            assert_eq!(Arc::strong_count(&repaint), 1, "the shared state is freed");
            Ok(())
        }
    }
}
