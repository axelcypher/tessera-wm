//! The overlay focus border (`border.implementation = "overlay"`).
//!
//! A click-through window shaped as a frame (a window region) is kept directly below the focused
//! window in the z-order, so only the frame around the window is visible. It follows the window
//! through the location change notifications the platform thread receives, which keeps it in
//! sync during drags and animations without any polling. The window belongs to the platform
//! thread.

use std::cell::Cell;

use tessera_core::settings::{BorderSettings, BorderStyle};
use tessera_core::{Color, Rect};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CombineRgn, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, EndPaint, FillRect, HGDIOBJ,
    PAINTSTRUCT, RGN_DIFF, SetWindowRgn,
};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, HTTRANSPARENT, IDC_ARROW, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, LWA_ALPHA, LoadCursorW, RegisterClassW, SW_HIDE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

use super::info::{frame_rect, hwnd};
use crate::msg::RawKind;

thread_local! {
    /// Colour painted by the border window procedure (kept outside of [`Border`] so painting
    /// never needs to borrow it).
    static PAINT_COLOR: Cell<u32> = const { Cell::new(0) };
}

/// Corner radius of Windows 11 windows at 96 DPI.
const WIN11_RADIUS: i32 = 8;

unsafe extern "system" fn border_proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: standard paint sequence on our own window; the brush is deleted after use.
            unsafe {
                let hdc = BeginPaint(h, &raw mut ps);
                let brush = CreateSolidBrush(COLORREF(PAINT_COLOR.with(Cell::get)));
                FillRect(hdc, &raw const ps.rcPaint, brush);
                let _ = DeleteObject(HGDIOBJ(brush.0));
                let _ = EndPaint(h, &raw const ps);
            }
            LRESULT(0)
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(h, msg, wparam, lparam) },
    }
}

/// Effective DPI of the monitor showing `h` (96 if unknown).
fn monitor_dpi(h: HWND) -> u32 {
    let (mut x, mut y) = (0u32, 0u32);
    // SAFETY: MonitorFromWindow accepts any window; the output pointers are valid.
    unsafe {
        let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut x, &raw mut y).is_err() {
            return 96;
        }
    }
    x.max(96)
}

/// State of the overlay border.
#[derive(Debug)]
pub struct Border {
    window: HWND,
    target: Option<HWND>,
    color: Color,
    settings: BorderSettings,
    /// Size and radius of the current window region.
    shape: Option<(i32, i32, i32, i32)>,
    shown: bool,
    rounded_corners: bool,
    /// The stackbars by the visible window of their stack: the border of such a window encloses
    /// its stackbar too.
    stackbars: Vec<(HWND, Rect)>,
}

/// The frame the border goes around: the window, and its stackbar when the window sits right
/// below it (within 2 pixels; not during a drag or an animation, when the window has left the
/// place below its bar).
fn framed(frame: Rect, bar: Option<Rect>) -> Rect {
    match bar {
        Some(b)
            if (b.y + b.height - frame.y).abs() <= 2
                && (b.x - frame.x).abs() <= 2
                && (b.width - frame.width).abs() <= 2 =>
        {
            Rect::new(frame.x, b.y, frame.width, frame.y + frame.height - b.y)
        }
        _ => frame,
    }
}

impl Border {
    /// Creates the (hidden) border window.
    pub fn create(settings: BorderSettings, rounded_corners: bool) -> windows::core::Result<Self> {
        // SAFETY: class registration and window creation with static strings; the window is
        // owned by this thread and destroyed in Drop.
        let window = unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(border_proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("TesseraBorder"),
                ..Default::default()
            };
            RegisterClassW(&raw const class);
            let h = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("TesseraBorder"),
                w!("Tessera border"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?;
            h
        };
        Ok(Self {
            window,
            target: None,
            color: Color::BLACK,
            settings,
            shape: None,
            shown: false,
            rounded_corners,
            stackbars: Vec::new(),
        })
    }

    /// The stackbars now shown, so that the border of a stack encloses its tabs.
    pub fn set_stackbars(&mut self, bars: &[tessera_core::Stackbar]) {
        let bars: Vec<(HWND, Rect)> =
            bars.iter().filter_map(|b| b.tabs.get(b.focused).map(|t| (hwnd(t.window), b.rect))).collect();
        if bars != self.stackbars {
            self.stackbars = bars;
            self.update();
        }
    }

    /// The border window itself (ignored by focus follows mouse).
    #[must_use]
    pub const fn window(&self) -> HWND {
        self.window
    }

    /// Applies new settings.
    pub fn set_settings(&mut self, settings: BorderSettings) {
        self.settings = settings;
        self.shape = None;
        self.update();
    }

    /// Draws the border around `target`.
    pub fn show(&mut self, target: tessera_core::WindowId, color: Color) {
        self.target = Some(hwnd(target));
        self.color = color;
        PAINT_COLOR.with(|c| c.set(color.to_colorref()));
        self.update();
    }

    /// Removes the border if it belongs to `target`.
    pub fn hide_for(&mut self, target: tessera_core::WindowId) {
        if self.target == Some(hwnd(target)) {
            self.target = None;
            self.hide();
        }
    }

    /// Reacts to a notification about any window.
    pub fn on_event(&mut self, kind: RawKind, h: HWND) {
        if self.target != Some(h) {
            return;
        }
        match kind {
            RawKind::Destroyed => {
                self.target = None;
                self.hide();
            }
            RawKind::Hidden | RawKind::Cloaked | RawKind::MinimizeStart => self.hide(),
            RawKind::Shown
            | RawKind::Uncloaked
            | RawKind::MinimizeEnd
            | RawKind::LocationChanged
            | RawKind::MoveSizeStart
            | RawKind::MoveSizeEnd
            | RawKind::Foreground => self.update(),
            RawKind::NameChanged => {}
        }
    }

    fn hide(&mut self) {
        if self.shown {
            // SAFETY: our own window.
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
            self.shown = false;
        }
    }

    /// Repositions the border around its target.
    pub fn update(&mut self) {
        let Some(target) = self.target else {
            self.hide();
            return;
        };
        if !self.settings.enabled {
            self.hide();
            return;
        }
        // SAFETY: read-only state queries.
        let visible = unsafe {
            IsWindow(Some(target)).as_bool()
                && IsWindowVisible(target).as_bool()
                && !IsIconic(target).as_bool()
                && !IsZoomed(target).as_bool()
        };
        let Some(frame) = frame_rect(target).filter(|_| visible) else {
            self.hide();
            return;
        };
        let bar = self.stackbars.iter().find(|(h, _)| *h == target).map(|(_, r)| *r);
        let frame = framed(frame, bar);
        // The DPI of the monitor the window is on (GetDpiForWindow reports 96 for windows that
        // are not DPI aware, although they are scaled by the system).
        let dpi = monitor_dpi(target) as i32;
        let scale = |v: i32| v * dpi / 96;
        let width = scale(self.settings.width.max(1));
        let offset = scale(self.settings.offset);
        let radius = match self.settings.style {
            BorderStyle::Square => 0,
            BorderStyle::Rounded => scale(WIN11_RADIUS),
            BorderStyle::System if self.rounded_corners => scale(WIN11_RADIUS),
            BorderStyle::System => 0,
        };
        let outer = Rect::new(
            frame.x - offset - width,
            frame.y - offset - width,
            frame.width + 2 * (offset + width),
            frame.height + 2 * (offset + width),
        );
        if outer.width <= 2 * width || outer.height <= 2 * width {
            self.hide();
            return;
        }
        let shape = (outer.width, outer.height, width, radius);
        if self.shape != Some(shape) {
            self.set_region(outer.width, outer.height, width, radius + offset.max(0));
            self.shape = Some(shape);
        }
        // SAFETY: our own window, placed directly below the target window.
        unsafe {
            let _ = SetWindowPos(
                self.window,
                Some(target),
                outer.x,
                outer.y,
                outer.width,
                outer.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.window), None, true);
        }
        self.shown = true;
    }

    fn set_region(&self, w: i32, h: i32, width: i32, inner_radius: i32) {
        let outer_radius = if inner_radius > 0 { inner_radius + width } else { 0 };
        // SAFETY: GDI region handles are created here; SetWindowRgn takes ownership of `outer`
        // on success, `inner` is deleted after combining.
        unsafe {
            let outer = CreateRoundRectRgn(0, 0, w + 1, h + 1, outer_radius * 2, outer_radius * 2);
            let inner =
                CreateRoundRectRgn(width, width, w - width + 1, h - width + 1, inner_radius * 2, inner_radius * 2);
            CombineRgn(Some(outer), Some(outer), Some(inner), RGN_DIFF);
            let _ = DeleteObject(HGDIOBJ(inner.0));
            if SetWindowRgn(self.window, Some(outer), true) == 0 {
                let _ = DeleteObject(HGDIOBJ(outer.0));
            }
        }
    }
}

impl Drop for Border {
    fn drop(&mut self) {
        // SAFETY: our own window, destroyed on its owning thread.
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_of_a_stack_encloses_its_stackbar() {
        let bar = Rect::new(100, 50, 800, 28);
        let window = Rect::new(100, 78, 800, 500);
        assert_eq!(framed(window, Some(bar)), Rect::new(100, 50, 800, 528), "no gap, no overlap, same width");
        // A pixel of rounding (the visible frame of some windows) still counts as below the bar.
        assert_eq!(framed(Rect::new(101, 79, 799, 499), Some(bar)), Rect::new(101, 50, 799, 528));
    }

    #[test]
    fn a_window_away_from_its_bar_gets_a_border_of_its_own() {
        let bar = Rect::new(100, 50, 800, 28);
        let dragged = Rect::new(300, 200, 800, 500);
        assert_eq!(framed(dragged, Some(bar)), dragged);
        let resized = Rect::new(100, 78, 600, 500);
        assert_eq!(framed(resized, Some(bar)), resized);
        assert_eq!(framed(dragged, None), dragged);
    }
}
