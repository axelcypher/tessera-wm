//! The Windows parts of the updater ([`crate::updater`]): whether this copy was installed with the
//! installer, the dialog that asks before an update is installed, `msiexec`, and the token for
//! the private repository from the credential manager.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tessera_config::update::{CREDENTIAL, ReleaseInfo};
use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONINFORMATION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
};
use windows::core::{PCWSTR, w};

use crate::community::Token;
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

/// The folder an elevated Tessera downloads installers to: `updates` in the machine folder
/// (`C:\ProgramData\Tessera`, created by the installer; only administrators may change it, see
/// packaging/wix/Tessera.wxs). Neither folder may be a link: anyone may create folders in
/// `C:\ProgramData`, so a link prepared there before the installation ran would redirect the
/// writes of an elevated Tessera.
fn machine_updates_folder(machine: &Path) -> Result<PathBuf, String> {
    let refused = |dir: &Path| {
        format!("{} is missing or a link; an elevated Tessera does not download updates there", dir.display())
    };
    if !protected_folder(machine) {
        return Err(refused(machine));
    }
    let updates = machine.join("updates");
    std::fs::create_dir_all(&updates).map_err(|e| format!("cannot create {}: {e}", updates.display()))?;
    if !protected_folder(&updates) {
        return Err(refused(&updates));
    }
    Ok(updates)
}

/// Whether `dir` is a real folder (not a junction or symbolic link).
fn protected_folder(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

/// Opens `path` so that nobody can change or delete it while the handle is open (only reading is
/// shared) and checks that its content has the SHA-256 checksum `sha256`.
fn verified_open(path: &Path, sha256: &str) -> Result<std::fs::File, String> {
    use sha2::{Digest as _, Sha256};
    use std::io::Read as _;
    use std::os::windows::fs::OpenOptionsExt as _;
    const FILE_SHARE_READ: u32 = 1;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buffer).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != sha256 {
        return Err(format!("{} changed after it was verified; it was not installed", path.display()));
    }
    Ok(file)
}

/// The password of the user's generic credential `target` as a token (`None`: there is no such
/// credential, or its password is not a token).
fn credential_token(target: &str) -> Option<Token> {
    let name = wide(target);
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: NUL-terminated name; on success Windows allocates the credential, freed below.
    unsafe { CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None, &raw mut credential) }.ok()?;
    if credential.is_null() {
        return None;
    }
    // SAFETY: `credential` points to the credential CredReadW returned; its blob has
    // `CredentialBlobSize` bytes (or is null). The bytes are copied before CredFree.
    let blob = unsafe {
        let c = &*credential;
        let size = c.CredentialBlobSize as usize;
        let data = if c.CredentialBlob.is_null() || size == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(c.CredentialBlob, size).to_vec()
        };
        CredFree(credential.cast_const().cast());
        data
    };
    let token = Token::from_credential_blob(&blob);
    if token.is_none() {
        tracing::warn!(credential = target, "the password of the credential is not a token");
    }
    token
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

    fn token(&self) -> Option<Token> {
        credential_token(CREDENTIAL)
    }

    fn folders(&self, downloads: &Path) -> Result<(PathBuf, PathBuf), String> {
        if !tessera_common::process::unelevated::current_process_elevated() {
            return Ok((downloads.to_path_buf(), downloads.to_path_buf()));
        }
        let machine = tessera_config::paths::machine_dir().ok_or("the machine folder of Tessera is not known")?;
        Ok((machine_updates_folder(&machine)?, std::env::temp_dir()))
    }

    fn install(&mut self, msi: &Path, log: &Path, sha256: &str) -> Result<i32, String> {
        // The file stays open without write or delete sharing until the installer ended: it cannot
        // be swapped between the check below and the installation.
        let _lock = verified_open(msi, sha256)?;
        // The full path: a msiexec.exe elsewhere on the PATH or in the working directory must not
        // run.
        let system_root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let msiexec = system_root.join("System32").join("msiexec.exe");
        if tessera_common::process::unelevated::current_process_elevated() {
            // An elevated Tessera starts the installer with the user's normal rights (through the
            // shell), so that Windows asks for administrator rights as it does otherwise.
            let (msi, log) = (msi.display().to_string(), log.display().to_string());
            let args = ["/i", msi.as_str(), "/passive", "/norestart", "/l*v", log.as_str()];
            let mut child = tessera_common::process::unelevated::spawn_companion(&msiexec, &args)
                .map_err(|e| format!("cannot start {} with normal rights: {e}", msiexec.display()))?;
            loop {
                match child.try_wait() {
                    Ok(Some(code)) => return Ok(code),
                    Ok(None) => std::thread::sleep(Duration::from_millis(500)),
                    Err(e) => return Err(format!("cannot wait for the installer: {e}")),
                }
            }
        }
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

    #[test]
    fn junctions_are_not_protected_folders() {
        let dir = std::env::temp_dir().join(format!("tessera-win-junction-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let target = dir.join("target");
        std::fs::create_dir_all(&target).unwrap();
        assert!(protected_folder(&target));
        assert!(!protected_folder(&dir.join("missing")));
        let link = dir.join("link");
        // A directory junction needs no rights (`mklink /J`).
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .is_ok_and(|o| o.status.success());
        if made {
            assert!(!protected_folder(&link), "a junction is not followed");
            // P14v3-N1 (review of phase 14, attempt 3): a junction `updates` below the machine
            // folder, or a machine folder that is one, is refused.
            assert!(machine_updates_folder(&link).is_err());
            let machine = dir.join("machine");
            std::fs::create_dir_all(&machine).unwrap();
            let below = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(machine.join("updates"))
                .arg(&target)
                .output()
                .is_ok_and(|o| o.status.success());
            assert!(below);
            assert!(machine_updates_folder(&machine).unwrap_err().contains("updates"));
            let _ = std::fs::remove_dir(machine.join("updates"));
            assert_eq!(machine_updates_folder(&machine).unwrap(), machine.join("updates"));
        }
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_installer_is_checked_and_locked() {
        let dir = std::env::temp_dir().join(format!("tessera-win-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Tessera-0.2.1-windows-x64.msi");
        std::fs::write(&path, b"installer").unwrap();
        let actual: String = {
            use sha2::{Digest as _, Sha256};
            Sha256::digest(b"installer").iter().map(|b| format!("{b:02x}")).collect()
        };
        assert!(verified_open(&path, &"0".repeat(64)).is_err());
        let lock = verified_open(&path, &actual).unwrap();
        assert!(std::fs::write(&path, b"swapped").is_err(), "writing is refused while it is open");
        assert!(std::fs::remove_file(&path).is_err(), "deleting is refused while it is open");
        assert_eq!(std::fs::read(&path).unwrap(), b"installer", "reading is shared");
        drop(lock);
        std::fs::write(&path, b"swapped").unwrap();
        assert!(verified_open(&path, &actual).unwrap_err().contains("changed after it was verified"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
