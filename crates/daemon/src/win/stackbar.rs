//! Stackbars: tab bars above containers that hold several windows.
//!
//! The window manager reserves the space and reports the complete set of bars whenever it
//! changes; this module keeps a pool of small windows on the platform thread and paints them
//! with GDI (double buffered). Clicking a tab focuses its window.

use std::cell::{Cell, RefCell};

use tessera_core::settings::StackbarSettings;
use tessera_core::{Rect, Stackbar};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, FF_DONTCARE, FW_NORMAL, FillRect, HFONT, HGDIOBJ, InvalidateRect,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, IDC_HAND, LoadCursorW, MA_NOACTIVATE, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::info::hwnd;
use crate::msg::Msg;

/// Painting state shared with the window procedure (indexed by `GWLP_USERDATA`).
#[derive(Debug, Default)]
struct PaintState {
    bars: Vec<Stackbar>,
    settings: StackbarSettings,
}

thread_local! {
    static PAINT: RefCell<PaintState> = RefCell::new(PaintState::default());
    static CLICK: Cell<Option<fn(Msg)>> = const { Cell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn tab_width(total: i32, count: usize, max: i32) -> i32 {
    let n = i32::try_from(count.max(1)).unwrap_or(i32::MAX);
    (total / n).min(max.max(16)).max(1)
}

fn paint(window: HWND, index: usize) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: standard double-buffered paint of our own window; every GDI object created here is
    // selected out and deleted before returning.
    unsafe {
        let hdc = BeginPaint(window, &raw mut ps);
        let mut client = RECT::default();
        let _ = GetClientRect(window, &raw mut client);
        let (w, h) = (client.right - client.left, client.bottom - client.top);
        let mem = CreateCompatibleDC(Some(hdc));
        let bitmap = CreateCompatibleBitmap(hdc, w.max(1), h.max(1));
        let old_bitmap = SelectObject(mem, HGDIOBJ(bitmap.0));
        let dpi = GetDpiForWindow(window).max(96) as i32;
        PAINT.with(|cell| {
            let Ok(state) = cell.try_borrow() else { return };
            let s = &state.settings;
            let background = CreateSolidBrush(COLORREF(s.unfocused_background.to_colorref()));
            FillRect(mem, &raw const client, background);
            let _ = DeleteObject(HGDIOBJ(background.0));
            let Some(bar) = state.bars.get(index) else { return };
            let face = wide(&s.font_family);
            let height = -((s.font_size * dpi as f32 / 72.0).round() as i32);
            let font: HFONT = CreateFontW(
                height,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                FF_DONTCARE.0 as u32,
                PCWSTR(face.as_ptr()),
            );
            let old_font = SelectObject(mem, HGDIOBJ(font.0));
            SetBkMode(mem, TRANSPARENT);
            let tw = tab_width(w, bar.tabs.len(), s.tab_width * dpi / 96);
            for (i, tab) in bar.tabs.iter().enumerate() {
                let x = tw * i32::try_from(i).unwrap_or(0);
                let mut r = RECT { left: x, top: 0, right: x + tw, bottom: h };
                let focused = i == bar.focused;
                let (bg, fg) = if focused {
                    (s.focused_background, s.focused_text)
                } else {
                    (s.unfocused_background, s.unfocused_text)
                };
                let brush = CreateSolidBrush(COLORREF(bg.to_colorref()));
                FillRect(mem, &raw const r, brush);
                let _ = DeleteObject(HGDIOBJ(brush.0));
                SetTextColor(mem, COLORREF(fg.to_colorref()));
                r.left += 8 * dpi / 96;
                r.right -= 8 * dpi / 96;
                let mut text: Vec<u16> = tab.title.encode_utf16().collect();
                if text.is_empty() {
                    text = "untitled".encode_utf16().collect();
                }
                DrawTextW(
                    mem,
                    &mut text,
                    &raw mut r,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
            SelectObject(mem, old_font);
            let _ = DeleteObject(HGDIOBJ(font.0));
        });
        let _ = BitBlt(hdc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, old_bitmap);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(mem);
        let _ = EndPaint(window, &raw const ps);
    }
}

fn click(window: HWND, index: usize, x: i32) {
    let target = PAINT.with(|cell| {
        let state = cell.try_borrow().ok()?;
        let bar = state.bars.get(index)?;
        // SAFETY: our own window.
        let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
        let tw = tab_width(bar.rect.width, bar.tabs.len(), state.settings.tab_width * dpi / 96);
        let i = usize::try_from(x / tw.max(1)).ok()?;
        bar.tabs.get(i).map(|t| t.window)
    });
    if let Some(w) = target
        && let Some(report) = CLICK.with(Cell::get)
    {
        report(Msg::StackbarClicked(w));
    }
}

unsafe extern "system" fn stackbar_proc(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: reads the index stored by `Stackbars::set` on our own window.
    let index = usize::try_from(unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) }).unwrap_or(usize::MAX);
    match msg {
        WM_PAINT => {
            paint(window, index);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            let x = i32::from((lparam.0 & 0xffff) as u16 as i16);
            click(window, index, x);
            LRESULT(0)
        }
        // SAFETY: default processing.
        _ => unsafe { DefWindowProcW(window, msg, wparam, lparam) },
    }
}

/// The pool of stackbar windows.
#[derive(Debug, Default)]
pub struct Stackbars {
    windows: Vec<HWND>,
    registered: bool,
}

impl Stackbars {
    /// Sets the function used to report clicks.
    pub fn set_click_handler(report: fn(Msg)) {
        CLICK.with(|cell| cell.set(Some(report)));
    }

    /// Applies new appearance settings.
    pub fn set_settings(&mut self, settings: StackbarSettings) {
        PAINT.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.settings = settings;
            }
        });
        for w in &self.windows {
            // SAFETY: our own windows.
            unsafe {
                let _ = InvalidateRect(Some(*w), None, false);
            }
        }
    }

    fn create_window(&mut self) -> Option<HWND> {
        // SAFETY: class registration and creation of our own window with static strings.
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            if !self.registered {
                let class = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(stackbar_proc),
                    hInstance: instance.into(),
                    hCursor: LoadCursorW(None, IDC_HAND).ok()?,
                    lpszClassName: w!("TesseraStackbar"),
                    ..Default::default()
                };
                RegisterClassW(&raw const class);
                self.registered = true;
            }
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("TesseraStackbar"),
                w!("Tessera stackbar"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .ok()
        }
    }

    /// Displays exactly these bars.
    pub fn set(&mut self, bars: Vec<Stackbar>) {
        while self.windows.len() < bars.len() {
            match self.create_window() {
                Some(w) => self.windows.push(w),
                None => {
                    tracing::warn!("cannot create a stackbar window");
                    break;
                }
            }
        }
        let placements: Vec<(Rect, isize)> =
            bars.iter().map(|b| (b.rect, b.tabs.get(b.focused).map_or(0, |t| hwnd(t.window).0 as isize))).collect();
        PAINT.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.bars = bars;
            }
        });
        for (i, w) in self.windows.iter().enumerate() {
            // SAFETY: our own windows; the z-order anchor is any window handle (may be stale).
            unsafe {
                if let Some((r, anchor)) = placements.get(i) {
                    SetWindowLongPtrW(*w, GWLP_USERDATA, isize::try_from(i).unwrap_or(0));
                    let after = HWND(*anchor as *mut core::ffi::c_void);
                    // Directly below the visible window of the stack.
                    let _ = SetWindowPos(
                        *w,
                        (!after.is_invalid()).then_some(after),
                        r.x,
                        r.y,
                        r.width.max(1),
                        r.height.max(1),
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    let _ = InvalidateRect(Some(*w), None, false);
                } else {
                    let _ = ShowWindow(*w, SW_HIDE);
                }
            }
        }
        // Keep a few spare windows, destroy the rest.
        while self.windows.len() > placements.len() + 4 {
            if let Some(w) = self.windows.pop() {
                // SAFETY: our own window.
                unsafe {
                    let _ = DestroyWindow(w);
                }
            }
        }
    }

    /// Whether `h` is one of the stackbar windows (ignored by focus follows mouse).
    #[must_use]
    pub fn contains(&self, h: HWND) -> bool {
        self.windows.contains(&h)
    }
}

impl Drop for Stackbars {
    fn drop(&mut self) {
        for w in self.windows.drain(..) {
            // SAFETY: our own windows.
            unsafe {
                let _ = DestroyWindow(w);
            }
        }
    }
}
