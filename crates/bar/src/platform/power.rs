//! The power menu (lock, sleep, sign out, restart, shut down).
//!
//! The menu runs a modal loop, so it is shown from a deferred action outside of any borrow of
//! the application state. Restart and shut down ask for confirmation. Actions that may block
//! (sleep returns only after resume) run on a short-lived thread.

use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, ExitWindowsEx, LockWorkStation, SHTDN_REASON_FLAG_PLANNED,
    SHTDN_REASON_MAJOR_OTHER, SHTDN_REASON_MINOR_OTHER,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetForegroundWindow, HMENU, IDYES, IsWindow, MB_DEFBUTTON2,
    MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MF_SEPARATOR, MF_STRING, MessageBoxW, PostMessageW,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN,
    TrackPopupMenu, WM_NULL,
};
use windows::core::{PCWSTR, w};

use super::system::enable_shutdown_privilege;

/// A power action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PowerAction {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

const ITEMS: [(PowerAction, PCWSTR); 5] = [
    (PowerAction::Lock, w!("Lock")),
    (PowerAction::Sleep, w!("Sleep")),
    (PowerAction::SignOut, w!("Sign out")),
    (PowerAction::Restart, w!("Restart\u{2026}")),
    (PowerAction::ShutDown, w!("Shut down\u{2026}")),
];

/// Destroys the menu on drop.
struct Menu(HMENU);

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the menu was created by CreatePopupMenu and is destroyed exactly once.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

fn build_menu() -> windows::core::Result<Menu> {
    // SAFETY: plain menu construction; the item strings are static.
    unsafe {
        let menu = Menu(CreatePopupMenu()?);
        for (i, (action, label)) in ITEMS.iter().enumerate() {
            if *action == PowerAction::Restart {
                AppendMenuW(menu.0, MF_SEPARATOR, 0, PCWSTR::null())?;
            }
            AppendMenuW(menu.0, MF_STRING, i + 1, *label)?;
        }
        Ok(menu)
    }
}

/// Shows the power menu anchored at `anchor` (screen coordinates; the menu opens below it for
/// a top bar and above it for a bottom bar) and runs the chosen action.
pub(crate) fn show_menu(owner: HWND, anchor: POINT, open_upwards: bool) {
    let menu = match build_menu() {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("cannot create the power menu: {e}");
            return;
        }
    };
    // SAFETY: plain window manager calls with valid handles. The owner must be the foreground
    // window while the menu is open, or the menu would not close when clicking elsewhere
    // (documented TrackPopupMenu requirement); focus is handed back afterwards.
    let chosen = unsafe {
        let previous = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let align = if open_upwards { TPM_BOTTOMALIGN } else { TPM_TOPALIGN };
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_LEFTALIGN | align;
        let chosen = TrackPopupMenu(menu.0, flags, anchor.x, anchor.y, None, owner, None).0;
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        if !previous.is_invalid() && previous != owner && IsWindow(Some(previous)).as_bool() {
            let _ = SetForegroundWindow(previous);
        }
        chosen
    };
    drop(menu);
    let action = usize::try_from(chosen).ok().and_then(|i| i.checked_sub(1)).and_then(|i| ITEMS.get(i)).map(|i| i.0);
    if let Some(action) = action {
        run(owner, action);
    }
}

fn confirm(owner: HWND, text: PCWSTR) -> bool {
    // SAFETY: static strings and a valid (or absent) owner window.
    unsafe {
        MessageBoxW(
            Some(owner),
            text,
            w!("Tessera"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST,
        ) == IDYES
    }
}

fn run(owner: HWND, action: PowerAction) {
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    let result = match action {
        // SAFETY: no preconditions.
        PowerAction::Lock => unsafe { LockWorkStation() },
        // SAFETY: logging off needs no privilege.
        PowerAction::SignOut => unsafe { ExitWindowsEx(EWX_LOGOFF, reason) },
        PowerAction::Restart => {
            if !confirm(owner, w!("Restart the computer now?")) {
                return;
            }
            // SAFETY: the shutdown privilege is enabled first.
            enable_shutdown_privilege().and_then(|()| unsafe { ExitWindowsEx(EWX_REBOOT, reason) })
        }
        PowerAction::ShutDown => {
            if !confirm(owner, w!("Shut down the computer now?")) {
                return;
            }
            // SAFETY: the shutdown privilege is enabled first.
            enable_shutdown_privilege().and_then(|()| unsafe { ExitWindowsEx(EWX_POWEROFF, reason) })
        }
        PowerAction::Sleep => {
            // SetSuspendState returns after the system resumed; keep the UI thread free.
            let spawned = std::thread::Builder::new().name("tessera-bar-sleep".into()).spawn(|| {
                if let Err(e) = enable_shutdown_privilege() {
                    tracing::warn!("cannot enable the shutdown privilege: {e}");
                }
                // SAFETY: no memory safety preconditions.
                if !unsafe { SetSuspendState(false, false, false) } {
                    tracing::warn!("SetSuspendState failed: {}", windows::core::Error::from_thread());
                }
            });
            spawned.map(drop).map_err(|e| windows::core::Error::new(E_FAIL, e.to_string()))
        }
    };
    match result {
        Ok(()) => tracing::info!("power action {action:?}"),
        Err(e) => tracing::warn!("power action {action:?} failed: {e}"),
    }
}
