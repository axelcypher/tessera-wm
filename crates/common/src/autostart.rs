//! Starting Tessera when the user logs in (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
//!
//! Elevated autostart (needed to manage elevated windows) is done with a scheduled task; see
//! `docs/installation.md`.

use std::io;
use std::path::Path;

/// Name of the registry value.
pub const VALUE_NAME: &str = "Tessera";

#[cfg(windows)]
mod imp {
    use std::io;
    use std::path::Path;

    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::HSTRING;

    use super::VALUE_NAME;

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    pub(super) fn enable(exe: &Path) -> io::Result<()> {
        let value = format!("\"{}\"", exe.display());
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = u32::try_from(data.len() * 2).map_err(|_| io::Error::other("path too long"))?;
        // SAFETY: all strings are NUL terminated and outlive the call; `data` holds `bytes` bytes.
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(RUN_KEY),
                &HSTRING::from(VALUE_NAME),
                REG_SZ.0,
                Some(data.as_ptr().cast()),
                bytes,
            )
        };
        if rc == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(rc.0 as i32)) }
    }

    pub(super) fn disable() -> io::Result<()> {
        // SAFETY: the strings outlive the call.
        let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), &HSTRING::from(VALUE_NAME)) };
        if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(rc.0 as i32))
        }
    }

    pub(super) fn current() -> Option<String> {
        let mut buf = vec![0u16; 1024];
        let mut size = u32::try_from(buf.len() * 2).unwrap_or(2048);
        // SAFETY: `buf` provides `size` writable bytes; the strings outlive the call.
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(RUN_KEY),
                &HSTRING::from(VALUE_NAME),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    use std::path::Path;

    pub(super) fn enable(_exe: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "autostart is only supported on Windows"))
    }

    pub(super) fn disable() -> io::Result<()> {
        Ok(())
    }

    pub(super) fn current() -> Option<String> {
        None
    }
}

/// Registers `exe` to start at login.
pub fn enable(exe: &Path) -> io::Result<()> {
    imp::enable(exe)
}

/// Removes the login registration.
pub fn disable() -> io::Result<()> {
    imp::disable()
}

/// The registered command line, if autostart is enabled.
#[must_use]
pub fn current() -> Option<String> {
    imp::current()
}
