//! Stackbars: tab bars above containers that hold several windows.
//!
//! The window manager reserves the space and reports the complete set of bars whenever it
//! changes; this module keeps a pool of layered windows on the platform thread. Each bar is drawn
//! with per-pixel alpha ([`super::stackbar_paint`]) and handed to `UpdateLayeredWindow`, so
//! translucent tabs, antialiased text and rounded corners show the windows behind them. A bar is
//! only drawn again when what it shows changes (titles, focus, size, DPI, icons or settings);
//! moving it only moves the window. Clicking a tab focuses its window; on fully transparent
//! pixels (the gaps between the tabs, alpha 0) clicks go to the window below, as Windows hit
//! tests layered windows by their alpha. A bar that cannot be drawn is hidden (with no click
//! targets) until a drawing succeeds.
//!
//! Program icons are kept by executable, window class and size, so they survive workspace
//! switches. Icons of executables are read in the background ([`IconLoader`]); a tab is drawn
//! without its icon until [`Stackbars::icon_loaded`] brings it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Instant;

use tessera_core::settings::StackbarSettings;
use tessera_core::{Rect, Stackbar, StackbarTab, WindowId};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, MONITOR_DEFAULTTONEAREST, MonitorFromRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, IDC_HAND, LoadCursorW,
    MA_NOACTIVATE, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_LBUTTONUP, WM_MOUSEACTIVATE, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use super::app_icon::{IconImage, IconLoader, LoadedIcon, class_icon, class_name, is_shared_host};
use super::info::{hwnd, window_process_path};
use super::stackbar_paint::Painter;
use crate::msg::Msg;
use crate::stackbar::{ICON, TabSpan, hit_test, scale};

thread_local! {
    /// The click targets of every stackbar window (indexed by `GWLP_USERDATA`).
    static TARGETS: RefCell<Vec<Vec<(TabSpan, WindowId)>>> = const { RefCell::new(Vec::new()) };
    static CLICK: Cell<Option<fn(Msg)>> = const { Cell::new(None) };
}

/// The effective DPI of the monitor that shows most of `r` (96 if unknown).
fn dpi_for(r: Rect) -> u32 {
    let rect = RECT { left: r.x, top: r.y, right: r.x + r.width, bottom: r.y + r.height };
    let (mut x, mut y) = (0u32, 0u32);
    // SAFETY: MonitorFromRect accepts any rectangle; the output pointers are valid.
    unsafe {
        let monitor = MonitorFromRect(&raw const rect, MONITOR_DEFAULTTONEAREST);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut x, &raw mut y).is_err() {
            return 96;
        }
    }
    x.max(96)
}

fn click(index: usize, x: i32) {
    let target = TARGETS.with(|cell| {
        let targets = cell.try_borrow().ok()?;
        let tabs = targets.get(index)?;
        let spans: Vec<TabSpan> = tabs.iter().map(|(s, _)| *s).collect();
        hit_test(&spans, x).and_then(|i| tabs.get(i)).map(|(_, w)| *w)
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
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            let x = i32::from((lparam.0 & 0xffff) as u16 as i16);
            click(index, x);
            LRESULT(0)
        }
        // SAFETY: default processing.
        _ => unsafe { DefWindowProcW(window, msg, wparam, lparam) },
    }
}

/// What a stackbar window shows; it is drawn again only when this changes.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    tabs: Vec<StackbarTab>,
    focused: usize,
    active: bool,
    size: (i32, i32),
    dpi: u32,
    icons: Vec<bool>,
    generation: u64,
}

/// One window of the pool.
#[derive(Debug)]
struct Slot {
    window: HWND,
    look: Option<Look>,
}

/// The pool of stackbar windows.
#[derive(Debug, Default)]
pub struct Stackbars {
    slots: Vec<Slot>,
    registered: bool,
    settings: StackbarSettings,
    /// Changes with every new set of settings (forces a repaint).
    generation: u64,
    bars: Vec<Stackbar>,
    painter: Option<Painter>,
    painter_failed: bool,
    /// The executable and the window class of every window with a tab.
    windows: HashMap<isize, (String, String)>,
    /// Class icons by executable, class and size (`None`: the class has none).
    class_icons: HashMap<(String, String, i32), Option<IconImage>>,
    /// Executable icons by path and size: `None` while loading, `Some(None)` without an icon.
    exe_icons: HashMap<(String, i32), Option<Option<IconImage>>>,
    loader: Option<IconLoader>,
}

/// Upper bound of the cached icons of each kind (the caches are emptied beyond it).
const MAX_CACHED_ICONS: usize = 256;

impl Stackbars {
    /// A pool that reads icons of executables with `loader`.
    #[must_use]
    pub fn with_icon_loader(loader: IconLoader) -> Self {
        let mut bars = Self::default();
        bars.loader = Some(loader);
        bars
    }

    /// Takes an icon read by the loader and redraws the bars that show it.
    pub fn icon_loaded(&mut self, icon: LoadedIcon) {
        if self.exe_icons.len() >= MAX_CACHED_ICONS {
            self.exe_icons.clear();
        }
        self.exe_icons.insert((icon.path, icon.size), Some(icon.image));
        let bars = std::mem::take(&mut self.bars);
        self.set(bars);
    }
    /// Sets the function used to report clicks.
    pub fn set_click_handler(report: fn(Msg)) {
        CLICK.with(|cell| cell.set(Some(report)));
    }

    /// Applies new appearance settings (and redraws the bars).
    pub fn set_settings(&mut self, settings: StackbarSettings) {
        if settings == self.settings && self.generation > 0 {
            return;
        }
        self.settings = settings;
        self.generation += 1;
        let bars = std::mem::take(&mut self.bars);
        self.set(bars);
    }

    fn create_window(&mut self) -> Option<HWND> {
        // SAFETY: class registration and creation of our own window with static strings.
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            if !self.registered {
                let class = WNDCLASSW {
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
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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

    fn painter(&mut self) -> Option<&mut Painter> {
        if self.painter.is_none() && !self.painter_failed {
            match Painter::new() {
                Ok(p) => self.painter = Some(p),
                Err(e) => {
                    tracing::warn!("cannot create the stackbar renderer: {e}");
                    self.painter_failed = true;
                }
            }
        }
        self.painter.as_mut()
    }

    /// The icon of window `w` at `size` pixels: the class icon, else the icon of its executable
    /// (requested from the loader the first time; `None` until it arrives).
    fn icon(&mut self, w: WindowId, size: i32) -> Option<IconImage> {
        let h = hwnd(w);
        let (exe, class) = self
            .windows
            .entry(h.0 as isize)
            .or_insert_with(|| (window_process_path(h).unwrap_or_default(), class_name(h)))
            .clone();
        if self.class_icons.len() >= MAX_CACHED_ICONS {
            self.class_icons.clear();
        }
        let from_class = self.class_icons.entry((exe.clone(), class, size)).or_insert_with(|| class_icon(h, size));
        if from_class.is_some() {
            return from_class.clone();
        }
        if exe.is_empty() || is_shared_host(&exe) {
            return None;
        }
        match self.exe_icons.get(&(exe.clone(), size)) {
            Some(state) => state.clone().flatten(),
            None => {
                let requested = self.loader.as_mut().is_some_and(|l| l.request(&exe, size));
                self.exe_icons.insert((exe, size), if requested { None } else { Some(None) });
                None
            }
        }
    }

    /// The icons of the tabs of `bar` at `dpi`.
    fn icons_for(&mut self, bar: &Stackbar, dpi: u32) -> Vec<Option<IconImage>> {
        if !self.settings.show_icons {
            return vec![None; bar.tabs.len()];
        }
        let size = scale(ICON, dpi);
        bar.tabs.iter().map(|t| self.icon(t.window, size)).collect()
    }

    /// Draws `bar` into `slot` and puts the pixels on the screen at the bar's position.
    fn paint(
        &mut self,
        slot: usize,
        bar: &Stackbar,
        look: &Look,
        icons: &[Option<IconImage>],
    ) -> Option<Vec<(TabSpan, WindowId)>> {
        let window = self.slots.get(slot)?.window;
        let settings = self.settings.clone();
        let painter = self.painter()?;
        let started = Instant::now();
        let refs: Vec<Option<&IconImage>> = icons.iter().map(Option::as_ref).collect();
        let (w, h) = look.size;
        let tabs = match painter.paint(bar, w, h, look.dpi, &settings, &refs) {
            Ok(tabs) => tabs,
            Err(e) => {
                tracing::warn!("cannot draw a stackbar: {e}");
                return None;
            }
        };
        let dc = painter.dc()?;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let (pos, src, extent) = (POINT { x: bar.rect.x, y: bar.rect.y }, POINT { x: 0, y: 0 }, SIZE { cx: w, cy: h });
        // SAFETY: our own layered window; the source DC holds premultiplied pixels of at least
        // `extent` (just painted); every pointer refers to a local.
        let shown = unsafe {
            UpdateLayeredWindow(
                window,
                None,
                Some(&raw const pos),
                Some(&raw const extent),
                Some(dc),
                Some(&raw const src),
                COLORREF(0),
                Some(&raw const blend),
                ULW_ALPHA,
            )
        };
        if let Err(e) = shown {
            tracing::warn!("cannot show a stackbar: {e}");
            return None;
        }
        tracing::trace!(micros = started.elapsed().as_micros(), width = w, height = h, "stackbar drawn");
        Some(tabs.into_iter().zip(bar.tabs.iter().map(|t| t.window)).collect())
    }

    /// Displays exactly these bars.
    pub fn set(&mut self, bars: Vec<Stackbar>) {
        while self.slots.len() < bars.len() {
            match self.create_window() {
                Some(window) => self.slots.push(Slot { window, look: None }),
                None => {
                    tracing::warn!("cannot create a stackbar window");
                    break;
                }
            }
        }
        // Forget windows that no longer have a tab (their handles may be reused); the icons stay.
        let live: Vec<isize> = bars.iter().flat_map(|b| b.tabs.iter().map(|t| hwnd(t.window).0 as isize)).collect();
        self.windows.retain(|h, _| live.contains(h));
        let mut targets: Vec<Vec<(TabSpan, WindowId)>> =
            TARGETS.with(|c| c.try_borrow().map(|t| t.clone()).unwrap_or_default());
        targets.resize(self.slots.len(), Vec::new());
        for i in 0..self.slots.len() {
            let Some(bar) = bars.get(i) else {
                if let Some(slot) = self.slots.get_mut(i) {
                    // SAFETY: our own window.
                    unsafe {
                        let _ = ShowWindow(slot.window, SW_HIDE);
                    }
                    slot.look = None;
                }
                if let Some(t) = targets.get_mut(i) {
                    t.clear();
                }
                continue;
            };
            let (w, h) = (bar.rect.width.max(1), bar.rect.height.max(1));
            let dpi = dpi_for(bar.rect);
            let icons = self.icons_for(bar, dpi);
            let look = Look {
                tabs: bar.tabs.clone(),
                focused: bar.focused,
                active: bar.active,
                size: (w, h),
                dpi,
                icons: icons.iter().map(Option::is_some).collect(),
                generation: self.generation,
            };
            if self.slots.get(i).and_then(|s| s.look.as_ref()) != Some(&look) {
                let painted = self.paint(i, bar, &look, &icons);
                let Some(slot) = self.slots.get_mut(i) else { continue };
                let drawn = painted.is_some();
                if let Some(t) = targets.get_mut(i) {
                    *t = painted.unwrap_or_default();
                }
                if !drawn {
                    // The window would show the previous picture at the new place: hide it (and
                    // its click targets) until a drawing succeeds with the next change.
                    // SAFETY: our own window.
                    unsafe {
                        let _ = ShowWindow(slot.window, SW_HIDE);
                    }
                    slot.look = None;
                    continue;
                }
                slot.look = Some(look);
            }
            let Some(slot) = self.slots.get(i) else { continue };
            let anchor = bar.tabs.get(bar.focused).map(|t| hwnd(t.window));
            // SAFETY: our own window; the z-order anchor is any window handle (may be stale).
            unsafe {
                SetWindowLongPtrW(slot.window, GWLP_USERDATA, isize::try_from(i).unwrap_or(0));
                // Directly below the visible window of the stack.
                let _ = SetWindowPos(
                    slot.window,
                    anchor.filter(|a| !a.is_invalid()),
                    bar.rect.x,
                    bar.rect.y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        // Keep a few spare windows, destroy the rest.
        while self.slots.len() > bars.len() + 4 {
            if let Some(slot) = self.slots.pop() {
                // SAFETY: our own window.
                unsafe {
                    let _ = DestroyWindow(slot.window);
                }
            }
        }
        targets.truncate(self.slots.len());
        TARGETS.with(|c| {
            if let Ok(mut t) = c.try_borrow_mut() {
                *t = targets;
            }
        });
        self.bars = bars;
    }

    /// Whether `h` is one of the stackbar windows (ignored by focus follows mouse).
    #[must_use]
    pub fn contains(&self, h: HWND) -> bool {
        self.slots.iter().any(|s| s.window == h)
    }
}

impl Drop for Stackbars {
    fn drop(&mut self) {
        for slot in self.slots.drain(..) {
            // SAFETY: our own windows.
            unsafe {
                let _ = DestroyWindow(slot.window);
            }
        }
    }
}
