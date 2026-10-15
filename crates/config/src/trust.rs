//! Verification of machine wide configuration files.
//!
//! `defaults.toml` and `policy.toml` apply to **every** user of the machine and may contain
//! commands (`exec` hotkeys, custom bar widgets). They are therefore only applied when they cannot
//! have been written by an unprivileged user:
//!
//! * **Windows:** the file *and* its directory must be owned by `Administrators`, `SYSTEM` or
//!   `TrustedInstaller`, and no other principal may hold a right that allows changing them
//!   (write, append, delete, change permissions or owner; for the directory also adding or
//!   deleting entries). Inherit-only entries are ignored because they do not apply to the object
//!   itself; deny entries are ignored as well, which can only make the check stricter.
//! * **Other platforms** (development only): file and directory must be owned by `root` and not
//!   be writable by group or others.
//!
//! The file is checked through the handle it is then read from ([`open_machine_file`]), so the
//! path cannot be pointed at another file between the check and the read. A file in a protected
//! directory that cannot be checked or read (e.g. readable for administrators only) is not
//! ignored: only an administrator can have put it there, so the configuration fails closed
//! ([`Refusal::Unreadable`]).
//!
//! The access control evaluation is a pure function ([`check_acl`]) so it is tested on every
//! platform; only reading the security descriptor is Windows specific.

use std::fs::File;
use std::io;
use std::path::Path;

/// SID of `BUILTIN\Administrators`.
pub const SID_ADMINISTRATORS: &str = "S-1-5-32-544";
/// SID of `NT AUTHORITY\SYSTEM`.
pub const SID_SYSTEM: &str = "S-1-5-18";
/// SID of `NT SERVICE\TrustedInstaller`.
pub const SID_TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

/// Principals that may own and modify machine files.
const TRUSTED: [&str; 3] = [SID_ADMINISTRATORS, SID_SYSTEM, SID_TRUSTED_INSTALLER];

/// `ACCESS_ALLOWED_ACE_TYPE` and the other "allow" ACE types (callback and object variants).
const ALLOW_TYPES: [u8; 4] = [0x0, 0x5, 0x9, 0xB];
/// `INHERIT_ONLY_ACE`: the entry only applies to children.
const INHERIT_ONLY: u8 = 0x08;

const DELETE: u32 = 0x0001_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
/// `FILE_WRITE_DATA` (files) / `FILE_ADD_FILE` (directories).
const WRITE_DATA: u32 = 0x0002;
/// `FILE_APPEND_DATA` (files) / `FILE_ADD_SUBDIRECTORY` (directories).
const APPEND_DATA: u32 = 0x0004;
/// `FILE_DELETE_CHILD` (directories only; the same bit is `FILE_EXECUTE` on files).
const DELETE_CHILD: u32 = 0x0040;

/// Rights that allow changing the content or the security of a file.
pub const FILE_MODIFY_RIGHTS: u32 =
    WRITE_DATA | APPEND_DATA | DELETE | WRITE_DAC | WRITE_OWNER | GENERIC_ALL | GENERIC_WRITE;
/// Rights that allow adding, replacing or removing entries of a directory or changing its security.
pub const DIR_MODIFY_RIGHTS: u32 = FILE_MODIFY_RIGHTS | DELETE_CHILD;

/// One access control entry, reduced to what the check needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ace {
    /// The raw ACE type (`0` = access allowed, `1` = access denied, ...).
    pub ace_type: u8,
    /// The raw ACE flags (`0x08` = inherit only, ...).
    pub flags: u8,
    /// The access mask.
    pub mask: u32,
    /// The trustee as an SDDL SID string, `None` if it could not be read.
    pub sid: Option<String>,
}

impl Ace {
    /// An "access allowed" entry (convenience for tests and callers).
    #[must_use]
    pub fn allow(sid: &str, mask: u32) -> Self {
        Self { ace_type: 0, flags: 0, mask, sid: Some(sid.to_owned()) }
    }
}

/// Decides whether a file system object with this owner and DACL is protected against
/// modification by unprivileged principals. `dacl = None` is a NULL DACL (everyone has full
/// access).
pub fn check_acl(owner: Option<&str>, dacl: Option<&[Ace]>, is_dir: bool) -> Result<(), String> {
    match owner {
        Some(o) if TRUSTED.contains(&o) => {}
        Some(o) => return Err(format!("it is owned by {o} instead of Administrators, SYSTEM or TrustedInstaller")),
        None => return Err("its owner cannot be determined".into()),
    }
    let Some(aces) = dacl else {
        return Err("it has no access control list (everyone may change it)".into());
    };
    let rights = if is_dir { DIR_MODIFY_RIGHTS } else { FILE_MODIFY_RIGHTS };
    for ace in aces {
        if !ALLOW_TYPES.contains(&ace.ace_type) || ace.flags & INHERIT_ONLY != 0 || ace.mask & rights == 0 {
            continue;
        }
        match ace.sid.as_deref() {
            Some(sid) if TRUSTED.contains(&sid) => {}
            Some(sid) => {
                return Err(format!("{sid} may modify it (access mask 0x{:08x})", ace.mask));
            }
            None => return Err("an unreadable access control entry grants write access".into()),
        }
    }
    Ok(())
}

/// Unix variant of the check: owned by root and not writable by group or others.
#[must_use]
pub fn unix_mode_trusted(uid: u32, mode: u32) -> bool {
    uid == 0 && mode & 0o022 == 0
}

/// Why a machine file is not applied (see [`open_machine_file`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The file (or its directory) may have been written by an unprivileged user, or the
    /// directory's permissions cannot be read: the file is skipped with a warning.
    Unprotected(String),
    /// The file is in a protected directory, so only an administrator can have created it, but it
    /// cannot be checked or read (e.g. its permissions deny users read access). The configuration
    /// must fail closed: the policy is treated as present but unusable.
    Unreadable(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unprotected(reason) | Self::Unreadable(reason) => f.write_str(reason),
        }
    }
}

/// Why the permissions of one object do not make it trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Check {
    /// Unprivileged principals may change it.
    Unprotected(String),
    /// Its permissions cannot be read.
    Unknown(String),
}

impl Check {
    fn reason(self) -> String {
        match self {
            Self::Unprotected(reason) | Self::Unknown(reason) => reason,
        }
    }
}

fn parent_dir(path: &Path) -> &Path {
    path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."))
}

/// Opens a machine file for reading after verifying that it and its directory may only be
/// changed by administrators. `Ok(None)` if it does not exist.
///
/// The file is checked through the **opened handle** (owner and access control list of exactly
/// the file that is then read), so the path cannot be switched to another file between the check
/// and the read. The directory is checked by path before opening and, when the opened file turns
/// out to live elsewhere (a link in the path), the directory it really lives in is checked too.
///
/// * An unprotected directory (or one whose permissions cannot be read) or an unprotected file is
///   [`Refusal::Unprotected`]: nothing is read from it.
/// * A file in a protected directory that cannot be opened or whose permissions cannot be read is
///   [`Refusal::Unreadable`]: only an administrator can have created it, so it must not be
///   ignored (the policy fails closed). This includes the case that its existence cannot even be
///   determined because users may not look into the directory.
pub fn open_machine_file(path: &Path) -> Result<Option<File>, Refusal> {
    if let Err(e) = std::fs::symlink_metadata(path)
        && e.kind() == io::ErrorKind::NotFound
    {
        return Ok(None);
    }
    let dir = parent_dir(path);
    imp::verify_path(dir, true).map_err(|e| {
        Refusal::Unprotected(format!("its directory {} is not protected: {}", dir.display(), e.reason()))
    })?;
    // Only administrators can have created what is in this directory: from here on, whatever
    // cannot be checked fails closed.
    let file = match imp::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Refusal::Unreadable(format!(
                "it is in a protected directory but cannot be opened ({e}); users must be able to read machine files"
            )));
        }
    };
    match imp::verify_open(&file) {
        Ok(()) => {}
        Err(Check::Unprotected(reason)) => return Err(Refusal::Unprotected(reason)),
        Err(Check::Unknown(reason)) => {
            return Err(Refusal::Unreadable(format!(
                "it is in a protected directory but {reason}; users must be able to read machine files"
            )));
        }
    }
    // The directory the opened file really is in (a link in the path may point elsewhere).
    if let Some(real) = imp::real_path(&file, path)
        && let Some(real_dir) = real.parent()
        && real_dir != dir
    {
        imp::verify_path(real_dir, true).map_err(|e| {
            Refusal::Unprotected(format!(
                "the directory it is in ({}) is not protected: {}",
                real_dir.display(),
                e.reason()
            ))
        })?;
    }
    Ok(Some(file))
}

/// Verifies that a machine file and its directory may only be changed by administrators (see
/// [`open_machine_file`]). Returns a human readable reason when the file must not be applied.
pub fn verify_machine_file(path: &Path) -> Result<(), String> {
    match open_machine_file(path) {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err("it does not exist".into()),
        Err(refusal) => Err(refusal.to_string()),
    }
}

#[cfg(windows)]
mod imp {
    use std::fs::File;
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};

    use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree, WIN32_ERROR};
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetNamedSecurityInfoW, GetSecurityInfo, SE_FILE_OBJECT,
    };
    use windows::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID,
    };
    use windows::Win32::Storage::FileSystem::{FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW};
    use windows::core::{HSTRING, PWSTR};

    use super::{Ace, Check, check_acl};

    /// Frees a security descriptor returned by `GetNamedSecurityInfoW` / `GetSecurityInfo`.
    struct Descriptor(PSECURITY_DESCRIPTOR);

    impl Drop for Descriptor {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                // SAFETY: the descriptor was allocated by GetNamedSecurityInfoW or GetSecurityInfo
                // with LocalAlloc and is freed exactly once.
                unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
            }
        }
    }

    fn sid_string(sid: PSID) -> Option<String> {
        if sid.0.is_null() {
            return None;
        }
        let mut text = PWSTR::null();
        // SAFETY: `sid` points into a security descriptor that is alive; `text` is a valid out pointer.
        unsafe { ConvertSidToStringSidW(sid, &raw mut text) }.ok()?;
        // SAFETY: on success `text` is a NUL terminated string allocated with LocalAlloc.
        let s = unsafe { text.to_string() }.ok();
        // SAFETY: freeing the string returned by ConvertSidToStringSidW exactly once.
        unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        s
    }

    /// Evaluates the owner and DACL returned together with `sd` (kept alive by the caller).
    fn evaluate(rc: WIN32_ERROR, owner: PSID, dacl: *mut ACL, is_dir: bool) -> Result<(), Check> {
        if rc != ERROR_SUCCESS {
            return Err(Check::Unknown(format!("its permissions cannot be read (error {})", rc.0)));
        }
        let owner = sid_string(owner);
        let aces = if dacl.is_null() {
            None
        } else {
            // SAFETY: `dacl` points to an ACL inside the descriptor kept alive by the caller.
            let count = unsafe { (*dacl).AceCount };
            let mut list = Vec::with_capacity(usize::from(count));
            for i in 0..u32::from(count) {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                // SAFETY: `i` is below the ACE count of a valid ACL; `ace` is a valid out pointer.
                if unsafe { GetAce(dacl, i, &raw mut ace) }.is_err() || ace.is_null() {
                    return Err(Check::Unknown("its access control list cannot be read".into()));
                }
                // SAFETY: every ACE starts with an ACE_HEADER.
                let header = unsafe { *ace.cast::<ACE_HEADER>() };
                // Plain and callback allow entries share the ACCESS_ALLOWED_ACE layout; deny and
                // object entries also start with header and mask, but the SID offset differs.
                // SAFETY: all allow/deny ACE layouts start with ACE_HEADER followed by the mask.
                let mask = unsafe { (*ace.cast::<ACCESS_ALLOWED_ACE>()).Mask };
                let sid = if matches!(header.AceType, 0x0 | 0x1 | 0x9 | 0xA) {
                    // SAFETY: for these ACE types the SID starts at `SidStart` within the ACE.
                    let start = unsafe { &raw mut (*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart };
                    sid_string(PSID(start.cast()))
                } else {
                    None
                };
                list.push(Ace { ace_type: header.AceType, flags: header.AceFlags, mask, sid });
            }
            Some(list)
        };
        check_acl(owner.as_deref(), aces.as_deref(), is_dir).map_err(Check::Unprotected)
    }

    pub(super) fn verify_path(path: &Path, is_dir: bool) -> Result<(), Check> {
        let mut owner = PSID::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: all out pointers are valid; the returned descriptor is freed by `Descriptor`.
        let rc = unsafe {
            GetNamedSecurityInfoW(
                &HSTRING::from(path.as_os_str()),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                Some(&raw mut owner),
                None,
                Some(&raw mut dacl),
                None,
                &raw mut sd,
            )
        };
        let _guard = Descriptor(sd);
        evaluate(rc, owner, dacl, is_dir)
    }

    /// Opens the file for reading. `File::open` asks for `GENERIC_READ`, which includes
    /// `READ_CONTROL`, so the handle can also be used to read the security descriptor.
    pub(super) fn open(path: &Path) -> io::Result<File> {
        File::open(path)
    }

    pub(super) fn verify_open(file: &File) -> Result<(), Check> {
        let handle = HANDLE(file.as_raw_handle());
        let mut owner = PSID::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `handle` is an open file handle with READ_CONTROL access, owned by `file`, which
        // outlives the call; all out pointers are valid; the descriptor is freed by `Descriptor`.
        let rc = unsafe {
            GetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                Some(&raw mut owner),
                None,
                Some(&raw mut dacl),
                None,
                Some(&raw mut sd),
            )
        };
        let _guard = Descriptor(sd);
        evaluate(rc, owner, dacl, false)
    }

    /// The final path of the opened file (all links and junctions resolved).
    pub(super) fn real_path(file: &File, _path: &Path) -> Option<PathBuf> {
        let handle = HANDLE(file.as_raw_handle());
        let mut buffer = vec![0u16; 1024];
        loop {
            // SAFETY: `handle` is an open file handle owned by `file`; the buffer is writable.
            let len = unsafe { GetFinalPathNameByHandleW(handle, &mut buffer, FILE_NAME_NORMALIZED) } as usize;
            if len == 0 {
                return None;
            }
            if len < buffer.len() {
                use std::os::windows::ffi::OsStringExt;
                return Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len])));
            }
            if len > 32 * 1024 {
                return None;
            }
            buffer.resize(len + 1, 0);
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::fs::{File, Metadata, OpenOptions};
    use std::io;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Path, PathBuf};

    use super::Check;

    /// `O_NONBLOCK`: opening a FIFO must not block (the file type is checked after opening).
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const O_NONBLOCK: i32 = 0o4000;
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    ))]
    const O_NONBLOCK: i32 = 0x0004;
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    )))]
    const O_NONBLOCK: i32 = 0;

    fn evaluate(meta: &Metadata) -> Result<(), Check> {
        if super::unix_mode_trusted(meta.uid(), meta.mode()) {
            Ok(())
        } else {
            Err(Check::Unprotected(format!(
                "it must be owned by root and not writable by group or others (uid {}, mode {:o})",
                meta.uid(),
                meta.mode() & 0o7777
            )))
        }
    }

    pub(super) fn verify_path(path: &Path, _is_dir: bool) -> Result<(), Check> {
        let meta =
            std::fs::metadata(path).map_err(|e| Check::Unknown(format!("its permissions cannot be read ({e})")))?;
        evaluate(&meta)
    }

    pub(super) fn open(path: &Path) -> io::Result<File> {
        OpenOptions::new().read(true).custom_flags(O_NONBLOCK).open(path)
    }

    pub(super) fn verify_open(file: &File) -> Result<(), Check> {
        let meta = file.metadata().map_err(|e| Check::Unknown(format!("its permissions cannot be read ({e})")))?;
        evaluate(&meta)
    }

    /// The path of the opened file (Linux: from `/proc`, which names exactly the opened file;
    /// elsewhere the canonical form of `path`).
    pub(super) fn real_path(file: &File, path: &Path) -> Option<PathBuf> {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            if let Ok(real) = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())) {
                return Some(real);
            }
        }
        let _ = file;
        std::fs::canonicalize(path).ok()
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    use std::fs::File;
    use std::io;
    use std::path::{Path, PathBuf};

    use super::Check;

    pub(super) fn verify_path(_path: &Path, _is_dir: bool) -> Result<(), Check> {
        Err(Check::Unprotected("machine files are not supported on this platform".into()))
    }

    pub(super) fn open(path: &Path) -> io::Result<File> {
        File::open(path)
    }

    pub(super) fn verify_open(_file: &File) -> Result<(), Check> {
        Err(Check::Unprotected("machine files are not supported on this platform".into()))
    }

    pub(super) fn real_path(_file: &File, _path: &Path) -> Option<PathBuf> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USERS: &str = "S-1-5-32-545";
    const AUTHENTICATED_USERS: &str = "S-1-5-11";
    const CREATOR_OWNER: &str = "S-1-3-0";
    const SOME_USER: &str = "S-1-5-21-1-2-3-1001";
    /// `FILE_GENERIC_READ | FILE_GENERIC_EXECUTE` (read and execute).
    const READ_EXECUTE: u32 = 0x0012_00a9;
    /// `FILE_ALL_ACCESS`.
    const FULL: u32 = 0x001f_01ff;

    fn protected() -> Vec<Ace> {
        vec![Ace::allow(SID_ADMINISTRATORS, FULL), Ace::allow(SID_SYSTEM, FULL), Ace::allow(USERS, READ_EXECUTE)]
    }

    #[test]
    fn admin_owned_read_only_for_users_is_trusted() {
        assert_eq!(check_acl(Some(SID_ADMINISTRATORS), Some(&protected()), false), Ok(()));
        assert_eq!(check_acl(Some(SID_SYSTEM), Some(&protected()), true), Ok(()));
        assert_eq!(check_acl(Some(SID_TRUSTED_INSTALLER), Some(&protected()), true), Ok(()));
    }

    #[test]
    fn user_owner_is_rejected() {
        let err = check_acl(Some(SOME_USER), Some(&protected()), false).unwrap_err();
        assert!(err.contains(SOME_USER), "{err}");
        assert!(check_acl(None, Some(&protected()), false).is_err());
    }

    #[test]
    fn null_dacl_is_rejected() {
        assert!(check_acl(Some(SID_ADMINISTRATORS), None, false).unwrap_err().contains("no access control list"));
    }

    #[test]
    fn write_rights_for_other_principals_are_rejected() {
        for (mask, is_dir) in [
            (WRITE_DATA, false),
            (APPEND_DATA, false),
            (DELETE, false),
            (WRITE_DAC, false),
            (WRITE_OWNER, false),
            (GENERIC_WRITE, false),
            (GENERIC_ALL, false),
            (FULL, false),
            (WRITE_DATA, true),
            (APPEND_DATA, true),
            (DELETE_CHILD, true),
        ] {
            let mut aces = protected();
            aces.push(Ace::allow(AUTHENTICATED_USERS, mask));
            assert!(check_acl(Some(SID_ADMINISTRATORS), Some(&aces), is_dir).is_err(), "mask {mask:#x} dir {is_dir}");
        }
    }

    #[test]
    fn execute_bit_on_files_is_not_delete_child() {
        // 0x40 is FILE_EXECUTE on files and FILE_DELETE_CHILD on directories.
        let mut aces = protected();
        aces.push(Ace::allow(USERS, DELETE_CHILD));
        assert!(check_acl(Some(SID_ADMINISTRATORS), Some(&aces), false).is_ok());
        assert!(check_acl(Some(SID_ADMINISTRATORS), Some(&aces), true).is_err());
    }

    #[test]
    fn default_program_data_subfolder_is_rejected() {
        // A folder created below C:\ProgramData inherits "Users: (CI)(WD,AD,WEA,WA)", which lets
        // every user add files to it.
        let mut aces = protected();
        aces.push(Ace { ace_type: 0, flags: 0x02 | 0x10, mask: 0x0000_0116, sid: Some(USERS.into()) });
        assert!(check_acl(Some(SID_ADMINISTRATORS), Some(&aces), true).is_err());
    }

    #[test]
    fn inherit_only_and_deny_entries_are_ignored() {
        let mut aces = protected();
        // CREATOR OWNER: full control, inherit only (applies to children, not to this object).
        aces.push(Ace { ace_type: 0, flags: 0x01 | 0x02 | INHERIT_ONLY, mask: FULL, sid: Some(CREATOR_OWNER.into()) });
        // An access denied entry never grants anything.
        aces.push(Ace { ace_type: 1, flags: 0, mask: FULL, sid: Some(USERS.into()) });
        assert!(check_acl(Some(SID_ADMINISTRATORS), Some(&aces), true).is_ok());
    }

    #[test]
    fn unreadable_allow_entries_with_write_access_are_rejected() {
        let mut aces = protected();
        aces.push(Ace { ace_type: 5, flags: 0, mask: GENERIC_WRITE, sid: None });
        assert!(check_acl(Some(SID_ADMINISTRATORS), Some(&aces), false).is_err());
        // Without write access they do not matter.
        let mut aces = protected();
        aces.push(Ace { ace_type: 5, flags: 0, mask: READ_EXECUTE, sid: None });
        assert!(check_acl(Some(SID_ADMINISTRATORS), Some(&aces), false).is_ok());
    }

    #[test]
    fn unix_modes() {
        assert!(unix_mode_trusted(0, 0o100_644));
        assert!(unix_mode_trusted(0, 0o040_755));
        assert!(!unix_mode_trusted(1000, 0o100_644), "not owned by root");
        assert!(!unix_mode_trusted(0, 0o100_664), "group writable");
        assert!(!unix_mode_trusted(0, 0o040_777), "world writable");
    }

    #[cfg(unix)]
    #[test]
    fn unix_verification_of_real_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("tessera-trust-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let file = dir.join("policy.toml");
        std::fs::write(&file, "").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(verify_machine_file(&file).is_err(), "world writable files are never trusted");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        // SAFETY: getuid has no preconditions.
        let root = unsafe { getuid() } == 0;
        assert_eq!(verify_machine_file(&file).is_ok(), root, "trusted exactly when owned by root");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(verify_machine_file(&file).is_err(), "a world writable directory is never trusted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    unsafe extern "C" {
        fn getuid() -> u32;
    }
}
