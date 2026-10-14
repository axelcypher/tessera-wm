//! The popup window (flyout) of a widget: the calendar of a clock or the slider of a level.
//!
//! What a popup shows and what its clicks mean is decided by [`crate::popup`]; this module
//! shows the [`PopupScene`] in a small topmost window drawn with the bar's graphics pipeline and
//! translates mouse and keyboard input.
//!
//! Unlike the bars, the popup is activated (it is shown in reaction to the user's click on the
//! bar, which allows the bar to set the foreground window), so it receives the keyboard
//! (Escape closes it) and loses activation when the user clicks elsewhere, which closes it. A
//! popup that could not be activated is closed when the foreground window changes (see
//! [`PopupWindow::should_close`]).

use tessera_core::Rect;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetForegroundWindow, SW_SHOWNA, SetForegroundWindow, ShowWindow, WA_INACTIVE,
    WM_CAPTURECHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

use super::gfx::{Device, Fonts, Surface};
use super::render;
use super::util::{lparam_point, wheel_delta};
use super::window::{CLASS_NAME, WM_APP_ACTIVATE};
use crate::layout::{dpi_scale, px_to_dip, scale_px};
use crate::popup::{Popup, PopupHit, PopupScene, PopupStyle, Slider, place};
use crate::widget::Level;

/// Distance between the bar and the popup (logical pixels).
const GAP: f32 = 6.0;

/// What the application must do after a popup message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PopupEvent {
    /// Nothing (the popup redrew itself if needed).
    None,
    /// Close the popup.
    Close,
    /// Set a level to a value in percent.
    SetLevel(Level, u8),
    /// Toggle mute of a level.
    ToggleMute(Level),
}

/// An open popup.
#[derive(Debug)]
pub(crate) struct PopupWindow {
    pub(crate) hwnd: HWND,
    /// The bar window and the index of the widget the popup belongs to.
    pub(crate) owner: (HWND, usize),
    content: Popup,
    style: PopupStyle,
    scene: PopupScene,
    dpi: u32,
    surface: Option<Surface>,
    dirty: bool,
    /// The slider is being dragged (its value is shown locally until the button is released).
    dragging: bool,
    /// The window was activated at least once.
    activated: bool,
    /// The foreground window when the popup opened (to detect a click elsewhere when the popup
    /// could not be activated).
    foreground_at_open: HWND,
}

impl PopupWindow {
    /// Opens a popup for the widget at `anchor` (screen pixels) of the bar at `bar` on `monitor`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open(
        instance: HINSTANCE,
        owner: (HWND, usize),
        content: Popup,
        style: PopupStyle,
        dpi: u32,
        anchor: Rect,
        bar: Rect,
        monitor: Rect,
        below: bool,
    ) -> windows::core::Result<Self> {
        let scene = content.scene(&style);
        let scale = dpi_scale(dpi);
        // Bounded by the clamped scale and the popup sizes; the casts cannot overflow.
        #[allow(clippy::cast_possible_truncation)]
        let size = ((scene.width * scale).ceil() as i32, (scene.height * scale).ceil() as i32);
        let rect = place(anchor, size, bar, monitor, below, scale_px(GAP, dpi));
        // SAFETY: the class is registered; the strings are static; no creation parameter.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
                CLASS_NAME,
                w!("Tessera Bar Popup"),
                WS_POPUP,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                None,
                None,
                Some(instance),
                None,
            )
        }?;
        // SAFETY: no preconditions.
        let foreground_at_open = unsafe { GetForegroundWindow() };
        let popup = Self {
            hwnd,
            owner,
            content,
            style,
            scene,
            dpi,
            surface: None,
            dirty: true,
            dragging: false,
            activated: false,
            foreground_at_open,
        };
        // SAFETY: our own window. The bar just received the user's click, so the process may
        // set the foreground window; if it may not, `should_close` takes over.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            let _ = SetForegroundWindow(hwnd);
        }
        Ok(popup)
    }

    /// The content.
    pub(crate) const fn content(&self) -> &Popup {
        &self.content
    }

    /// Changes the content (a new value from a source). Ignored while the user drags the slider.
    pub(crate) fn update(&mut self, change: impl FnOnce(&mut Popup) -> bool) {
        if self.dragging {
            return;
        }
        if change(&mut self.content) {
            self.rescene();
        }
    }

    fn rescene(&mut self) {
        // The size of a popup does not change with its content (a calendar month may need one
        // row more or less; the window keeps its size and the last row stays empty).
        self.scene = self.content.scene(&self.style);
        self.dirty = true;
    }

    /// Releases the render surface (device loss); it is recreated on the next frame.
    pub(crate) fn release_surface(&mut self) {
        self.surface = None;
        self.dirty = true;
    }

    /// Draws the popup if it changed.
    pub(crate) fn render(&mut self, device: &Device, fonts: &Fonts) -> windows::core::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let scale = dpi_scale(self.dpi);
        // Bounded by the popup sizes; the casts cannot overflow.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (w, h) = ((self.scene.width * scale).ceil() as u32, (self.scene.height * scale).ceil() as u32);
        if self.surface.is_none() {
            self.surface = Some(Surface::new(device, self.hwnd, w, h, self.dpi)?);
        }
        let ops = &self.scene.ops;
        if let Some(surface) = &self.surface {
            surface.draw(|dc, brush| render::execute(dc, brush, ops, fonts, |_, _| None))?;
        }
        self.dirty = false;
        Ok(())
    }

    /// Whether the popup must close because the user went elsewhere although it was never
    /// activated (the foreground window changed).
    pub(crate) fn should_close(&self) -> bool {
        // SAFETY: no preconditions.
        let fg = unsafe { GetForegroundWindow() };
        !self.activated && fg != self.hwnd && fg != self.foreground_at_open
    }

    fn dip(&self, lparam: LPARAM) -> (f32, f32) {
        let (x, y) = lparam_point(lparam);
        (px_to_dip(x, self.dpi), px_to_dip(y, self.dpi))
    }

    fn slider_value(&self, x: f32) -> Option<(Level, u8)> {
        let Popup::Slider(s) = &self.content else { return None };
        let track = Slider::track(&self.scene)?;
        Some((s.level, Slider::value_at(track, x)))
    }

    /// Shows a dragged value at once (the source confirms it later).
    fn set_local_value(&mut self, value: u8) {
        if let Popup::Slider(s) = &mut self.content
            && s.value != Some(value)
        {
            s.value = Some(value);
            self.rescene();
        }
    }

    /// Handles a message of the popup window. `None`: default processing.
    pub(crate) fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<PopupEvent> {
        match msg {
            WM_LBUTTONDOWN => {
                let (x, y) = self.dip(lparam);
                let Some((_, hit)) = self.scene.hit(x, y) else { return Some(PopupEvent::None) };
                match hit {
                    PopupHit::Track => {
                        // SAFETY: our own window.
                        unsafe { SetCapture(self.hwnd) };
                        self.dragging = true;
                        let Some((level, value)) = self.slider_value(x) else { return Some(PopupEvent::None) };
                        self.set_local_value(value);
                        Some(PopupEvent::SetLevel(level, value))
                    }
                    PopupHit::Mute => match &self.content {
                        Popup::Slider(s) => Some(PopupEvent::ToggleMute(s.level)),
                        Popup::Calendar(_) => Some(PopupEvent::None),
                    },
                    other => {
                        if let Popup::Calendar(c) = &mut self.content
                            && c.click(other)
                        {
                            self.rescene();
                        }
                        Some(PopupEvent::None)
                    }
                }
            }
            WM_MOUSEMOVE if self.dragging => {
                let (x, _) = self.dip(lparam);
                let Some((level, value)) = self.slider_value(x) else { return Some(PopupEvent::None) };
                let changed = matches!(&self.content, Popup::Slider(s) if s.value != Some(value));
                self.set_local_value(value);
                Some(if changed { PopupEvent::SetLevel(level, value) } else { PopupEvent::None })
            }
            WM_LBUTTONUP => {
                if self.dragging {
                    self.dragging = false;
                    // SAFETY: no preconditions; releases our capture.
                    let _ = unsafe { ReleaseCapture() };
                }
                Some(PopupEvent::None)
            }
            WM_CAPTURECHANGED => {
                self.dragging = false;
                Some(PopupEvent::None)
            }
            WM_MOUSEWHEEL => {
                let up = wheel_delta(wparam) > 0;
                match &mut self.content {
                    Popup::Calendar(c) => {
                        c.shift(if up { -1 } else { 1 });
                        self.rescene();
                        Some(PopupEvent::None)
                    }
                    Popup::Slider(s) => {
                        let step = i16::from(s.level.default_step());
                        let current = i16::from(s.value.unwrap_or(0));
                        let value = (current + if up { step } else { -step }).clamp(0, 100);
                        let (level, value) = (s.level, u8::try_from(value).unwrap_or(0));
                        self.set_local_value(value);
                        Some(PopupEvent::SetLevel(level, value))
                    }
                }
            }
            WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => Some(PopupEvent::Close),
            m if m == windows::Win32::UI::WindowsAndMessaging::WM_ACTIVATE || m == WM_APP_ACTIVATE => {
                if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    // Closed by the caller after this message (not inside the activation change).
                    return Some(PopupEvent::Close);
                }
                self.activated = true;
                None
            }
            _ => None,
        }
    }
}

impl Drop for PopupWindow {
    fn drop(&mut self) {
        self.surface = None;
        // SAFETY: the window was created by this struct on this (UI) thread and is destroyed
        // exactly once.
        if let Err(e) = unsafe { DestroyWindow(self.hwnd) } {
            tracing::debug!("DestroyWindow (popup) failed: {e}");
        }
    }
}
