//! Widget tooltips: one standard tooltip control per bar, with one rectangular tool per visible
//! cell whose widget has a tooltip.
//!
//! The control subclasses the bar window (`TTF_SUBCLASS`) to see the mouse, shows itself after
//! the system hover delay and never activates. Tool texts are set explicitly (no
//! `TTN_GETDISPINFO` callback), so the control never needs the application state, and only
//! tools whose rectangle or text changed are updated. The font follows the bar's DPI because the
//! classic control does not scale itself.

use std::sync::Once;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateFontIndirectW, DeleteObject, HFONT, HGDIOBJ};
use windows::Win32::UI::Controls::{
    ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TOOLTIPS_CLASSW, TTF_SUBCLASS, TTM_ADDTOOLW,
    TTM_DELTOOLW, TTM_SETMAXTIPWIDTH, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
};
use windows::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DestroyWindow, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SendMessageW,
    WINDOW_STYLE, WM_SETFONT, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, PWSTR};

use super::util::wide;

/// Size of `TTTOOLINFOW` without the trailing `lpReserved` field (`TTTOOLINFOW_V2_SIZE`),
/// accepted by both the classic (5.x) and the themed (6.x) common controls. The structure is
/// a few dozen bytes; the cast cannot truncate.
const TOOLINFO_SIZE: u32 = std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32;

/// Widest tooltip in logical pixels; longer texts wrap.
const MAX_WIDTH: f32 = 480.0;

/// A tool: its rectangle in client pixels and its text.
pub(crate) type Tool = (RECT, String);

fn init_common_controls() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let icc = INITCOMMONCONTROLSEX {
            // The structure is 8 bytes; the cast cannot truncate.
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        // SAFETY: `icc` is a valid, correctly sized structure.
        if !unsafe { InitCommonControlsEx(&raw const icc) }.as_bool() {
            tracing::debug!("InitCommonControlsEx failed; tooltips may be unavailable");
        }
    });
}

/// The tooltip control of one bar window.
#[derive(Debug)]
pub(crate) struct Tooltip {
    hwnd: HWND,
    owner: HWND,
    tools: Vec<Tool>,
    font: Option<HFONT>,
}

impl Tooltip {
    /// Creates the control for the bar window `owner` (on the UI thread that owns it).
    pub(crate) fn new(owner: HWND, instance: HINSTANCE, dpi: u32) -> windows::core::Result<Self> {
        init_common_controls();
        // SAFETY: the tooltip class is registered by the common controls; `owner` is a live
        // window of this thread; no creation parameter.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                PCWSTR::null(),
                WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                Some(owner),
                None,
                Some(instance),
                None,
            )
        }?;
        let mut tooltip = Self { hwnd, owner, tools: Vec::new(), font: None };
        tooltip.set_dpi(dpi);
        Ok(tooltip)
    }

    /// Applies the font and the maximum width for `dpi`.
    pub(crate) fn set_dpi(&mut self, dpi: u32) {
        let max_width = crate::layout::scale_px(MAX_WIDTH, dpi);
        // SAFETY: TTM_SETMAXTIPWIDTH takes the width by value.
        unsafe { SendMessageW(self.hwnd, TTM_SETMAXTIPWIDTH, Some(WPARAM(0)), Some(LPARAM(max_width as isize))) };
        let mut metrics = NONCLIENTMETRICSW {
            // The structure is a few hundred bytes; the cast cannot truncate.
            cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        // SAFETY: `metrics` is a writable NONCLIENTMETRICSW whose size is passed in cbSize and
        // uiParam, as SPI_GETNONCLIENTMETRICS requires.
        let read = unsafe {
            SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS.0,
                metrics.cbSize,
                Some((&raw mut metrics).cast()),
                0,
                dpi,
            )
        };
        if let Err(e) = read {
            tracing::debug!("cannot read the system font metrics: {e}");
            return;
        }
        // SAFETY: a valid LOGFONTW from the system metrics.
        let font = unsafe { CreateFontIndirectW(&raw const metrics.lfStatusFont) };
        if font.is_invalid() {
            tracing::debug!("cannot create the tooltip font");
            return;
        }
        // SAFETY: WM_SETFONT takes the font handle by value; the control does not own it, so
        // the previous font is deleted only after the control switched to the new one.
        unsafe { SendMessageW(self.hwnd, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0))) };
        if let Some(old) = self.font.replace(font) {
            delete_font(old);
        }
    }

    fn send(&self, msg: u32, index: usize, rect: RECT, text: &str) -> bool {
        let mut text = wide(text);
        let info = TTTOOLINFOW {
            cbSize: TOOLINFO_SIZE,
            uFlags: TTF_SUBCLASS,
            hwnd: self.owner,
            uId: index + 1,
            rect,
            lpszText: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: `info` and the NUL-terminated text it points to outlive this synchronous
        // call; the control copies the text; only the V2 part of the structure is declared.
        let result = unsafe { SendMessageW(self.hwnd, msg, Some(WPARAM(0)), Some(LPARAM((&raw const info) as isize))) };
        result.0 != 0
    }

    /// Replaces the tools. Only what changed is sent to the control.
    pub(crate) fn update(&mut self, tools: Vec<Tool>) {
        if tools == self.tools {
            return;
        }
        let same_rects = tools.len() == self.tools.len() && tools.iter().zip(&self.tools).all(|(a, b)| a.0 == b.0);
        if same_rects {
            for (i, (new, old)) in tools.iter().zip(&self.tools).enumerate() {
                if new.1 != old.1 {
                    self.send(TTM_UPDATETIPTEXTW, i, new.0, &new.1);
                }
            }
        } else {
            for (i, (rect, _)) in self.tools.iter().enumerate() {
                self.send(TTM_DELTOOLW, i, *rect, "");
            }
            for (i, (rect, text)) in tools.iter().enumerate() {
                if !self.send(TTM_ADDTOOLW, i, *rect, text) {
                    tracing::debug!("cannot add a tooltip tool");
                }
            }
        }
        self.tools = tools;
    }
}

fn delete_font(font: HFONT) {
    // SAFETY: the font was created by CreateFontIndirectW, is owned by the tooltip and no
    // longer selected into the control.
    let _ = unsafe { DeleteObject(HGDIOBJ(font.0)) };
}

impl Drop for Tooltip {
    fn drop(&mut self) {
        // SAFETY: the control was created by this struct on this thread and is destroyed once.
        // It fails harmlessly if the owner window was destroyed first (which destroys owned
        // windows).
        let _ = unsafe { DestroyWindow(self.hwnd) };
        if let Some(font) = self.font.take() {
            delete_font(font);
        }
    }
}
