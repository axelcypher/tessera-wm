//! The Windows parts of the updater ([`crate::updater`]): whether this copy was installed with the
//! installer, the dialog that asks before an update is installed, and `msiexec`.

use std::path::{Path, PathBuf};

use tessera_config::update::ReleaseInfo;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONINFORMATION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
};
use windows::core::{PCWSTR, w};

use crate::updater::{Choice, System};

/// Release notes longer than this are cut in the dialog (a message box does not scroll).
const DIALOG_NOTES: usize = 1200;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The folder the installer installs into (`C:\Program Files\Tessera`).
fn install_folder() -> Option<PathBuf> {
    let program_files = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))?;
    Some(PathBuf::from(program_files).join("Tessera"))
}

/// Whether the installer registered itself (`HKLM\Software\Tessera`, value `Path`).
fn registered() -> bool {
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: reads a DWORD into `value` (`size` bytes); the key and value names are static
    // NUL-terminated strings.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("Software\\Tessera"),
            w!("Path"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    result.is_ok()
}

/// The text of the dialog.
fn dialog_text(release: &ReleaseInfo, current: &str, installable: bool) -> String {
    let mut text = format!("{} is available. Installed is Tessera {current}.", release.name);
    let notes = release.notes.trim();
    if !notes.is_empty() {
        let mut cut: String = notes.chars().take(DIALOG_NOTES).collect();
        if cut.len() < notes.len() {
            cut.push('…');
        }
        text.push_str("\n\n");
        text.push_str(&cut);
    }
    if installable {
        text.push_str(
            "\n\nInstall it now? Windows asks for administrator rights. The installer closes Tessera, its bar, \
             effects and settings, and starts Tessera again afterwards.",
        );
    } else {
        text.push_str(
            "\n\nThis copy of Tessera was not installed with the installer, so it cannot update itself. Open the \
             release page to download the new version?",
        );
    }
    text
}

/// The updater's system on Windows.
#[derive(Debug, Clone, Copy, Default)]
pub struct WinUpdateSystem;

impl System for WinUpdateSystem {
    fn installable(&self) -> bool {
        let Some(folder) = install_folder() else { return false };
        let running = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let same = running.is_some_and(|dir| {
            dir.to_string_lossy()
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(folder.to_string_lossy().trim_end_matches('\\'))
        });
        same && registered()
    }

    fn confirm(&mut self, release: &ReleaseInfo, current: &str, installable: bool) -> Choice {
        let text = wide(&dialog_text(release, current, installable));
        // SAFETY: NUL-terminated strings that outlive the call; no owner window (the dialog runs
        // its own message loop on the update thread).
        let answer = unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                w!("Tessera update"),
                MB_YESNO | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST,
            )
        };
        match (answer == IDYES, installable) {
            (false, _) => Choice::Later,
            (true, true) => Choice::Install,
            (true, false) => Choice::OpenPage,
        }
    }

    fn open_page(&mut self, url: &str) {
        if let Err(e) = std::process::Command::new("explorer.exe").arg(url).spawn() {
            tracing::warn!(url, error = %e, "cannot open the release page");
        }
    }

    fn install(&mut self, msi: &Path, log: &Path) -> Result<i32, String> {
        // The full path: a msiexec.exe elsewhere on the PATH or in the working directory must not
        // run with administrator rights.
        let system_root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let msiexec = system_root.join("System32").join("msiexec.exe");
        let status = std::process::Command::new(&msiexec)
            .arg("/i")
            .arg(msi)
            .args(["/passive", "/norestart", "/l*v"])
            .arg(log)
            .status()
            .map_err(|e| format!("cannot start {}: {e}", msiexec.display()))?;
        Ok(status.code().unwrap_or(-1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_names_both_versions_and_what_happens() {
        let release = ReleaseInfo {
            version: "0.2.1".into(),
            name: "Tessera 0.2.1".into(),
            notes: "x".repeat(DIALOG_NOTES + 50),
            ..ReleaseInfo::default()
        };
        let text = dialog_text(&release, "0.2.0", true);
        assert!(text.starts_with("Tessera 0.2.1 is available. Installed is Tessera 0.2.0."), "{text}");
        assert!(text.contains('…') && text.contains("administrator rights"), "{text}");
        assert!(dialog_text(&release, "0.2.0", false).contains("release page"));
    }
}
