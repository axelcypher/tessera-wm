//! The power menu (lock, sleep, sign out, restart, shut down, or the entries of `menu`).
//!
//! The menu runs a modal loop, so it is shown from a deferred action outside of any borrow of
//! the application state. Which entries it has, which ask for confirmation and how sleep works
//! on the machine is decided by [`crate::power`]. Actions that may block (sleep returns only
//! after resume) run on a short-lived thread. A failed action is reported to the user with a
//! message box (and in the log), not only in the log.

use tessera_core::Command;
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES, SetSuspendState};
use windows::Win32::System::Shutdown::{
    EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, ExitWindowsEx, LockWorkStation, SHTDN_REASON_FLAG_PLANNED,
    SHTDN_REASON_MAJOR_OTHER, SHTDN_REASON_MINOR_OTHER,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetForegroundWindow, HMENU, IDYES, IsWindow, MB_DEFBUTTON2,
    MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    MessageBoxW, PostMessageW, SC_MONITORPOWER, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, TrackPopupMenu, WM_NULL, WM_SYSCOMMAND,
};
use windows::core::{PCWSTR, w};

use super::system::enable_shutdown_privilege;
use super::util::wide;
use crate::power::{Capabilities, MenuEntry, MenuRun, SleepMethod, sleep_method};
use tessera_config::bar::PowerAction;

/// What the machine can do (queried when the menu opens).
pub(crate) fn capabilities() -> Capabilities {
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: valid out pointer.
    if !unsafe { GetPwrCapabilities(&raw mut caps) } {
        tracing::debug!("GetPwrCapabilities failed: {}", windows::core::Error::from_thread());
        return Capabilities { sleep: SleepMethod::Suspend, hibernate: true };
    }
    Capabilities { sleep: sleep_method(caps.SystemS3, caps.AoAc), hibernate: caps.SystemS4 && caps.HiberFilePresent }
}

/// Destroys the menu on drop.
pub(crate) struct Menu(pub(crate) HMENU);

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the menu was created by CreatePopupMenu and is destroyed exactly once.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

fn build_menu(entries: &[MenuEntry]) -> windows::core::Result<Menu> {
    // SAFETY: plain menu construction; every label is a NUL-terminated buffer that outlives
    // its AppendMenuW call (the menu copies the text).
    unsafe {
        let menu = Menu(CreatePopupMenu()?);
        for (i, entry) in entries.iter().enumerate() {
            if entry.run == MenuRun::Separator {
                AppendMenuW(menu.0, MF_SEPARATOR, 0, PCWSTR::null())?;
                continue;
            }
            // `&` would mark an access key (V2-N16).
            let label = wide(&crate::power::menu_text(&entry.label));
            let flags = if entry.enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
            AppendMenuW(menu.0, flags, i + 1, PCWSTR(label.as_ptr()))?;
        }
        Ok(menu)
    }
}

/// Shows the power menu anchored at `anchor` (screen coordinates; the menu opens below it for
/// a top bar and above it for a bottom bar) and runs the chosen built-in action. Returns the
/// commands of a chosen command entry, which the caller sends like the commands of a click.
pub(crate) fn show_menu(owner: HWND, anchor: POINT, open_upwards: bool, entries: &[MenuEntry]) -> Option<Vec<Command>> {
    let menu = match build_menu(entries) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("cannot create the power menu: {e}");
            return None;
        }
    };
    let chosen = track(&menu, owner, anchor, open_upwards);
    drop(menu);
    let entry = chosen.and_then(|i| entries.get(i))?;
    if let Some(question) = &entry.confirm
        && !confirm(owner, question)
    {
        return None;
    }
    match &entry.run {
        MenuRun::Separator => None,
        MenuRun::Commands(commands) => Some(commands.clone()),
        MenuRun::Power(action) => {
            run(owner, *action);
            None
        }
    }
}

/// Shows `menu` (whose entries have the ids `1..`) anchored at `anchor` and returns the index of
/// the chosen entry (id minus one); `None` when the menu was dismissed.
pub(crate) fn track(menu: &Menu, owner: HWND, anchor: POINT, open_upwards: bool) -> Option<usize> {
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
    usize::try_from(chosen).ok().and_then(|i| i.checked_sub(1))
}

fn confirm(owner: HWND, text: &str) -> bool {
    let text = wide(text);
    // SAFETY: NUL-terminated strings that outlive the call and a valid (or absent) owner.
    unsafe {
        MessageBoxW(
            Some(owner),
            PCWSTR(text.as_ptr()),
            w!("Tessera"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST,
        ) == IDYES
    }
}

/// Tells the user that an action failed (and logs it).
fn report_failure(action: PowerAction, error: &str) {
    tracing::warn!("power action {action:?} failed: {error}");
    let text = wide(&format!("{} failed:\n{error}", crate::power::default_label(action).trim_end_matches('\u{2026}')));
    // SAFETY: NUL-terminated strings that outlive the call; no owner.
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Tessera"), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST);
    }
}

/// Turns the display off through the default handling of `SC_MONITORPOWER` by our own window.
fn display_off(owner: HWND) -> windows::core::Result<()> {
    // SAFETY: posting to our own window; DefWindowProc handles the system command.
    unsafe { PostMessageW(Some(owner), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2)) }
}

/// Suspends (or hibernates) on a short-lived thread: `SetSuspendState` returns after resume.
fn suspend(action: PowerAction, hibernate: bool) -> windows::core::Result<()> {
    let spawned = std::thread::Builder::new().name("tessera-bar-sleep".into()).spawn(move || {
        if let Err(e) = enable_shutdown_privilege() {
            tracing::warn!("cannot enable the shutdown privilege: {e}");
        }
        // SAFETY: no memory safety preconditions.
        if !unsafe { SetSuspendState(hibernate, false, false) } {
            report_failure(action, &windows::core::Error::from_thread().to_string());
        }
    });
    spawned.map(drop).map_err(|e| windows::core::Error::new(E_FAIL, e.to_string()))
}

fn run(owner: HWND, action: PowerAction) {
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    let result = match action {
        // SAFETY: no preconditions.
        PowerAction::Lock => unsafe { LockWorkStation() },
        // SAFETY: logging off needs no privilege.
        PowerAction::SignOut => unsafe { ExitWindowsEx(EWX_LOGOFF, reason) },
        // SAFETY: the shutdown privilege is enabled first.
        PowerAction::Restart => enable_shutdown_privilege().and_then(|()| unsafe { ExitWindowsEx(EWX_REBOOT, reason) }),
        PowerAction::ShutDown => {
            // SAFETY: the shutdown privilege is enabled first.
            enable_shutdown_privilege().and_then(|()| unsafe { ExitWindowsEx(EWX_POWEROFF, reason) })
        }
        PowerAction::Sleep => match capabilities().sleep {
            SleepMethod::Suspend => suspend(action, false),
            SleepMethod::DisplayOff => {
                tracing::info!("Modern Standby: turning the display off");
                display_off(owner)
            }
            SleepMethod::Unavailable => Err(windows::core::Error::new(E_FAIL, "this computer cannot sleep")),
        },
        PowerAction::Hibernate => suspend(action, true),
        PowerAction::DisplayOff => display_off(owner),
        PowerAction::Separator => Ok(()),
    };
    match result {
        Ok(()) => tracing::info!("power action {action:?}"),
        Err(e) => report_failure(action, &e.to_string()),
    }
}
