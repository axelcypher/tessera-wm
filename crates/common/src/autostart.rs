//! Starting Tessera when the user logs in (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
//!
//! Elevated autostart (needed to manage elevated windows) is done with a scheduled task; see
//! `docs/installation.md` ("Running elevated").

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

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    pub(super) fn enable(name: &str, exe: &Path, args: &[&str]) -> io::Result<()> {
        let value = super::command_line(exe, args);
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = u32::try_from(data.len() * 2).map_err(|_| io::Error::other("path too long"))?;
        // SAFETY: all strings are NUL terminated and outlive the call; `data` holds `bytes` bytes.
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(RUN_KEY),
                &HSTRING::from(name),
                REG_SZ.0,
                Some(data.as_ptr().cast()),
                bytes,
            )
        };
        if rc == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(rc.0 as i32)) }
    }

    pub(super) fn disable(name: &str) -> io::Result<()> {
        // SAFETY: the strings outlive the call.
        let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), &HSTRING::from(name)) };
        if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(rc.0 as i32))
        }
    }

    pub(super) fn current(name: &str) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        let mut size = u32::try_from(buf.len() * 2).unwrap_or(2048);
        // SAFETY: `buf` provides `size` writable bytes; the strings outlive the call.
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(RUN_KEY),
                &HSTRING::from(name),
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

    pub(super) fn enable(_name: &str, _exe: &Path, _args: &[&str]) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "autostart is only supported on Windows"))
    }

    pub(super) fn disable(_name: &str) -> io::Result<()> {
        Ok(())
    }

    pub(super) fn current(_name: &str) -> Option<String> {
        None
    }
}

/// The registered command line: the quoted program followed by its arguments (quoted when they
/// contain spaces or quotes, Windows rules).
#[cfg_attr(not(windows), allow(dead_code))]
fn command_line(exe: &Path, args: &[&str]) -> String {
    let mut line = format!("\"{}\"", exe.display());
    if !args.is_empty() {
        line.push(' ');
        line.push_str(&tessera_core::command::join_args(args));
    }
    line
}

/// Registers `exe` to start at login.
pub fn enable(exe: &Path) -> io::Result<()> {
    imp::enable(VALUE_NAME, exe, &[])
}

/// Registers `exe` with arguments (e.g. `--config <file>`) to start at login.
pub fn enable_with_args(exe: &Path, args: &[&str]) -> io::Result<()> {
    imp::enable(VALUE_NAME, exe, args)
}

/// Removes the login registration.
pub fn disable() -> io::Result<()> {
    imp::disable(VALUE_NAME)
}

/// The registered command line, if autostart is enabled.
#[must_use]
pub fn current() -> Option<String> {
    imp::current(VALUE_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn registration_roundtrip() {
        // A private value name so that the real registration is never touched.
        let name = format!("TesseraTest{}", std::process::id());
        let exe = Path::new(r"C:\Program Files\Tessera\tessera.exe");
        imp::enable(&name, exe, &[]).unwrap();
        assert_eq!(imp::current(&name).as_deref(), Some(r#""C:\Program Files\Tessera\tessera.exe""#));
        imp::disable(&name).unwrap();
        assert_eq!(imp::current(&name), None);
        imp::disable(&name).unwrap();
    }

    #[test]
    fn command_lines_are_quoted() {
        let exe = Path::new("C:/Tessera/tessera.exe");
        assert_eq!(command_line(exe, &[]), "\"C:/Tessera/tessera.exe\"");
        assert_eq!(
            command_line(exe, &["--config", "C:/My Files/tessera.toml"]),
            "\"C:/Tessera/tessera.exe\" --config \"C:/My Files/tessera.toml\""
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn unsupported_elsewhere() {
        assert!(enable(Path::new("tessera")).is_err());
        assert!(disable().is_ok());
        assert_eq!(current(), None);
    }
}
