//! The notification area (tray) icon with its menu and balloon notifications.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, HICON, ICONINFO,
    MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use windows::core::PCWSTR;

use crate::msg::TrayCommand;

/// Callback message of the tray icon.
pub const WM_TRAY: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;
const ICON_ID: u32 = 1;

fn copy_wide(dst: &mut [u16], text: &str) {
    let max = dst.len().saturating_sub(1);
    let mut n = 0;
    for (d, s) in dst.iter_mut().zip(text.encode_utf16().take(max)) {
        *d = s;
        n += 1;
    }
    if let Some(end) = dst.get_mut(n) {
        *end = 0;
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Creates an icon handle from [`crate::icon::icon_pixels`].
fn create_icon(size: i32, paused: bool) -> Option<HICON> {
    let pixels = crate::icon::icon_pixels(usize::try_from(size).ok()?, paused);
    // SAFETY: the DIB section is created with the exact size of `pixels`; all GDI objects are
    // deleted after the icon (which copies them) was created.
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(None, &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(color.0));
            return None;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
        // An all-zero AND mask: the colour bitmap's alpha channel defines the shape.
        let row_bytes = usize::try_from((size + 15) / 16 * 2).unwrap_or(0);
        let mask_bits = vec![0u8; row_bytes * usize::try_from(size).unwrap_or(0)];
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr().cast()));
        let icon_info = ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&raw const icon_info).ok();
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}

/// The tray icon.
#[derive(Debug)]
pub struct Tray {
    window: HWND,
    normal: Option<HICON>,
    paused_icon: Option<HICON>,
    paused: bool,
    tooltip: String,
    added: bool,
    /// The version an update is offered for (the menu gets an entry to install it).
    update: Option<String>,
    /// The notification shown last announces the update (a click on it asks to install it).
    update_balloon: bool,
}

impl Tray {
    /// Creates the icon resources and adds the icon.
    pub fn new(window: HWND, icon_size: i32) -> Self {
        let mut tray = Self {
            window,
            normal: create_icon(icon_size, false),
            paused_icon: create_icon(icon_size, true),
            paused: false,
            tooltip: format!("Tessera {}", tessera_common::display_version()),
            added: false,
            update: None,
            update_balloon: false,
        };
        tray.add();
        tray
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY,
            hIcon: (if self.paused { self.paused_icon } else { self.normal }).unwrap_or_default(),
            ..Default::default()
        };
        copy_wide(&mut nid.szTip, &self.tooltip);
        nid
    }

    /// (Re-)adds the icon, e.g. after Explorer restarted.
    pub fn add(&mut self) {
        let mut nid = self.data();
        // SAFETY: `nid` is a fully initialized NOTIFYICONDATAW for our window.
        unsafe {
            self.added = Shell_NotifyIconW(NIM_ADD, &raw const nid).as_bool();
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &raw const nid);
        }
        if !self.added {
            tracing::debug!("the tray icon could not be added (no taskbar yet?)");
        }
    }

    /// Updates icon, tooltip and the update offered.
    pub fn set_status(&mut self, paused: bool, tooltip: &str, update: Option<String>) {
        self.paused = paused;
        tooltip.clone_into(&mut self.tooltip);
        if update.is_none() {
            self.update_balloon = false;
        }
        self.update = update;
        let nid = self.data();
        // SAFETY: valid NOTIFYICONDATAW.
        unsafe {
            if !Shell_NotifyIconW(NIM_MODIFY, &raw const nid).as_bool() {
                self.add();
            }
        }
    }

    /// Shows a balloon notification (`update`: it announces the update offered).
    pub fn notify(&mut self, title: &str, body: &str, warning: bool, update: bool) {
        self.update_balloon = update;
        let mut nid = self.data();
        nid.uFlags |= NIF_INFO;
        nid.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        copy_wide(&mut nid.szInfoTitle, title);
        copy_wide(&mut nid.szInfo, body);
        // SAFETY: valid NOTIFYICONDATAW.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &raw const nid);
        }
    }

    /// Shows the context menu at the cursor and returns the chosen command (`update`: the
    /// version an update is offered for).
    ///
    /// Runs a modal loop: the caller must not hold any borrowed state.
    #[must_use]
    pub fn menu(window: HWND, paused: bool, update: Option<&str>) -> Option<TrayCommand> {
        const PAUSE: usize = 1;
        const RELOAD: usize = 2;
        const CONFIG: usize = 3;
        const SETTINGS: usize = 4;
        const LOGS: usize = 5;
        const COMPANIONS: usize = 6;
        const QUIT: usize = 7;
        const UPDATE: usize = 8;
        // SAFETY: the menu is created, shown and destroyed here; strings outlive the calls.
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let header = wide(&format!("Tessera {}", tessera_common::display_version()));
            let items: [(usize, &str); 7] = [
                (PAUSE, "Pause tiling"),
                (RELOAD, "Reload configuration"),
                (CONFIG, "Edit configuration"),
                (SETTINGS, "Settings…"),
                (LOGS, "Open log folder"),
                (COMPANIONS, "Restart bar and effects"),
                (QUIT, "Quit Tessera"),
            ];
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(header.as_ptr()));
            let update_label = update.map(|v| wide(&format!("Install update {v}\u{2026}")));
            if let Some(label) = &update_label {
                let _ = AppendMenuW(menu, MF_STRING, UPDATE, PCWSTR(label.as_ptr()));
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let labels: Vec<Vec<u16>> = items.iter().map(|(_, l)| wide(l)).collect();
            for ((id, _), label) in items.iter().zip(&labels) {
                if *id == QUIT {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                let flags = if *id == PAUSE && paused { MF_STRING | MF_CHECKED } else { MF_STRING };
                let _ = AppendMenuW(menu, flags, *id, PCWSTR(label.as_ptr()));
            }
            let mut p = POINT::default();
            let _ = GetCursorPos(&raw mut p);
            // Required so that the menu closes when the user clicks elsewhere.
            let _ = SetForegroundWindow(window);
            let chosen =
                TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, None, window, None);
            let _ = PostMessageW(Some(window), WM_NULL, Default::default(), Default::default());
            let _ = DestroyMenu(menu);
            match usize::try_from(chosen.0).unwrap_or(0) {
                PAUSE => Some(TrayCommand::TogglePause),
                RELOAD => Some(TrayCommand::Reload),
                CONFIG => Some(TrayCommand::OpenConfig),
                SETTINGS => Some(TrayCommand::OpenSettings),
                LOGS => Some(TrayCommand::OpenLogs),
                COMPANIONS => Some(TrayCommand::RestartCompanions),
                QUIT => Some(TrayCommand::Quit),
                UPDATE => Some(TrayCommand::InstallUpdate),
                _ => None,
            }
        }
    }

    /// Whether the paused icon is shown.
    #[must_use]
    pub const fn paused(&self) -> bool {
        self.paused
    }

    /// The version an update is offered for.
    #[must_use]
    pub fn update(&self) -> Option<String> {
        self.update.clone()
    }

    /// Whether the notification shown last announces the update offered.
    #[must_use]
    pub const fn update_balloon(&self) -> bool {
        self.update_balloon && self.update.is_some()
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let nid = self.data();
        // SAFETY: removes our icon and destroys the icon handles we created.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &raw const nid);
            for icon in [self.normal, self.paused_icon].into_iter().flatten() {
                let _ = DestroyIcon(icon);
            }
        }
    }
}
