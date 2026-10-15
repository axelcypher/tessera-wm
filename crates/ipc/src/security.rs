//! Windows specific helpers: the session id and user SID used in pipe names, the security
//! descriptor that restricts the pipes to the current user, and the identity of the process on
//! the other end of a pipe.

use std::ffi::c_void;
use std::io;

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    ACE_HEADER, ACL, GetAce, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
    LABEL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    SYSTEM_MANDATORY_LABEL_ACE, TOKEN_ELEVATION, TOKEN_INFORMATION_CLASS, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TOKEN_USER, TokenElevation, TokenIntegrityLevel, TokenUser,
};
use windows::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::{PCWSTR, PWSTR};

use crate::{Integrity, Peer, win32_code_of_hresult};

/// SID of `BUILTIN\Administrators` (the default owner of objects created by elevated processes).
const SID_ADMINISTRATORS: &str = "S-1-5-32-544";
/// SID of `NT AUTHORITY\SYSTEM`.
const SID_SYSTEM: &str = "S-1-5-18";

/// The Terminal Services session of the current process (0 if it cannot be determined).
pub(crate) fn session_id() -> u32 {
    let mut id = 0u32;
    // SAFETY: `id` is a valid out pointer for the duration of the call.
    let ok = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &raw mut id) };
    if ok.is_err() { 0 } else { id }
}

/// Converts a `windows` error into an `io::Error` with the right `ErrorKind`: Win32 errors are
/// mapped to their raw OS error code, other `HRESULT`s keep their message.
pub(crate) fn to_io(e: windows::core::Error) -> io::Error {
    let hr = e.code().0;
    match win32_code_of_hresult(hr) {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::other(format!("{} (HRESULT 0x{:08X})", e.message(), hr as u32)),
    }
}

/// Closes a handle when dropped.
pub(crate) struct OwnedHandle(pub(crate) HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: the handle is owned by this value and closed exactly once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

// SAFETY: a kernel handle may be used and closed from any thread.
unsafe impl Send for OwnedHandle {}

impl std::fmt::Debug for OwnedHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Handle({:?})", self.0.0)
    }
}

fn sid_to_string(sid: PSID) -> io::Result<String> {
    let mut text = PWSTR::null();
    // SAFETY: `sid` points to a valid SID owned by the caller; `text` is a valid out pointer.
    unsafe { ConvertSidToStringSidW(sid, &raw mut text) }.map_err(to_io)?;
    // SAFETY: on success `text` is a NUL terminated string allocated with LocalAlloc.
    let s = unsafe { text.to_string() }.map_err(|e| io::Error::other(e.to_string()));
    // SAFETY: freeing the string returned by ConvertSidToStringSidW exactly once.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    s
}

/// Reads a variable sized token information class into an 8-byte aligned buffer.
fn token_information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<u64>> {
    let mut len = 0u32;
    // SAFETY: querying the required buffer size with a null buffer is the documented pattern;
    // the call fails with ERROR_INSUFFICIENT_BUFFER and sets `len`.
    let _ = unsafe { GetTokenInformation(token, class, None, 0, &raw mut len) };
    if len == 0 {
        return Err(io::Error::other("GetTokenInformation returned an empty size"));
    }
    // u64 storage keeps the structures suitably aligned.
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `buf` provides at least `len` writable bytes.
    unsafe { GetTokenInformation(token, class, Some(buf.as_mut_ptr().cast()), len, &raw mut len) }.map_err(to_io)?;
    Ok(buf)
}

fn token_user_sid(token: HANDLE) -> io::Result<String> {
    let buf = token_information(token, TokenUser)?;
    // SAFETY: the buffer holds a TOKEN_USER structure written by the call above and is aligned.
    let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
    sid_to_string(user.User.Sid)
}

fn token_elevated(token: HANDLE) -> io::Result<bool> {
    let buf = token_information(token, TokenElevation)?;
    // SAFETY: the buffer holds a TOKEN_ELEVATION structure and is aligned.
    let elevation = unsafe { &*buf.as_ptr().cast::<TOKEN_ELEVATION>() };
    Ok(elevation.TokenIsElevated != 0)
}

fn token_integrity(token: HANDLE) -> io::Result<Integrity> {
    let buf = token_information(token, TokenIntegrityLevel)?;
    // SAFETY: the buffer holds a TOKEN_MANDATORY_LABEL whose SID points into the buffer.
    let label = unsafe { &*buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>() };
    let sid = label.Label.Sid;
    // SAFETY: `sid` is a valid SID inside `buf`; the count pointer is valid for reads.
    let count = unsafe { *GetSidSubAuthorityCount(sid) };
    if count == 0 {
        return Err(io::Error::other("integrity label without sub authority"));
    }
    // SAFETY: `count - 1` is a valid sub authority index of this SID.
    let rid = unsafe { *GetSidSubAuthority(sid, u32::from(count) - 1) };
    Ok(Integrity::from_rid(rid))
}

fn open_process_token(pid: u32) -> io::Result<OwnedHandle> {
    // SAFETY: plain call; the returned handle is owned by OwnedHandle.
    let process = OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.map_err(to_io)?);
    let mut token = HANDLE::default();
    // SAFETY: `process` is a valid process handle; `token` is a valid out pointer.
    unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &raw mut token) }.map_err(to_io)?;
    Ok(OwnedHandle(token))
}

/// The SID of the user running this process, as an SDDL string (`S-1-5-21-...`).
pub(crate) fn current_user_sid() -> io::Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: `token` is a valid out pointer; the pseudo handle of the current process is valid.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.map_err(to_io)?;
    let token = OwnedHandle(token);
    token_user_sid(token.0)
}

/// The owner of a kernel object (e.g. a pipe handle) as an SDDL SID string.
fn object_owner(handle: HANDLE) -> io::Result<String> {
    let mut owner = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: valid out pointers; the descriptor is freed below.
    let rc = unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            Some(&raw mut sd),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc.0 as i32));
    }
    let result = sid_to_string(owner);
    // SAFETY: the descriptor was allocated by GetSecurityInfo with LocalAlloc; freed once.
    unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    result
}

/// `SYSTEM_MANDATORY_LABEL_ACE_TYPE`.
const MANDATORY_LABEL_ACE: u8 = 0x11;

/// The mandatory integrity label of a kernel object (e.g. a pipe handle). An object without an
/// explicit label counts as medium; objects created by sandboxed (low integrity) processes get
/// their low label automatically, and no process can give an object a label above its own
/// integrity.
fn object_integrity(handle: HANDLE) -> io::Result<Integrity> {
    let mut sacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: valid out pointers; the descriptor is freed below.
    let rc = unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            LABEL_SECURITY_INFORMATION,
            None,
            None,
            None,
            Some(&raw mut sacl),
            Some(&raw mut sd),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc.0 as i32));
    }
    let mut level = Integrity::Medium;
    if !sacl.is_null() {
        // SAFETY: `sacl` points into the descriptor returned above, which is still alive.
        let count = unsafe { (*sacl).AceCount };
        for index in 0..u32::from(count) {
            let mut ace: *mut c_void = std::ptr::null_mut();
            // SAFETY: `index` is below the ACE count of a valid ACL; `ace` is a valid out pointer.
            if unsafe { GetAce(sacl, index, &raw mut ace) }.is_err() || ace.is_null() {
                continue;
            }
            // SAFETY: every ACE starts with an ACE_HEADER.
            let header = unsafe { &*ace.cast::<ACE_HEADER>() };
            if header.AceType != MANDATORY_LABEL_ACE {
                continue;
            }
            // SAFETY: a mandatory label ACE is a SYSTEM_MANDATORY_LABEL_ACE whose SID starts at
            // `SidStart`, inside the ACE.
            let sid = PSID(unsafe { (&raw mut (*ace.cast::<SYSTEM_MANDATORY_LABEL_ACE>()).SidStart).cast() });
            // SAFETY: `sid` is a valid SID inside the ACE; the count pointer is valid for reads.
            let subs = unsafe { *GetSidSubAuthorityCount(sid) };
            if subs > 0 {
                // SAFETY: `subs - 1` is a valid sub authority index of this SID.
                level = Integrity::from_rid(unsafe { *GetSidSubAuthority(sid, u32::from(subs) - 1) });
            }
            break;
        }
    }
    // SAFETY: the descriptor was allocated by GetSecurityInfo with LocalAlloc; freed once.
    unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    Ok(level)
}

/// Whether a pipe whose server's token cannot be read may be used, by the owner of the pipe
/// object and its integrity label (`None`: it cannot be read). Objects created by an elevated
/// administrator are owned by `Administrators` (or `SYSTEM` for a service). A pipe owned by the
/// current user is accepted only with a label of at least medium: an unelevated server of the
/// current user always has a readable token, so this is an elevated server with the owner
/// "object creator", never a sandboxed process that hid its token (V4-N3).
fn owner_fallback_accepts(owner: &str, me: &str, label: Option<Integrity>) -> bool {
    owner == SID_ADMINISTRATORS || owner == SID_SYSTEM || (owner == me && label.is_some_and(Integrity::may_serve))
}

/// Verifies that the server end of a client pipe belongs to the current user.
///
/// The server process' token user must be the current user. An elevated server may deny a
/// non-elevated client access to its token; then the owner of the pipe object is checked instead
/// (objects created by an elevated administrator are owned by `Administrators`), and for a pipe
/// owned by the current user its integrity label (see [`owner_fallback_accepts`]). A pipe served by
/// another, unprivileged user is refused, which defeats pipe squatting on multi-user systems, and
/// so is a pipe served by a sandboxed (below medium integrity) process of the same user.
pub(crate) fn verify_server(pipe: HANDLE) -> io::Result<()> {
    let me = current_user_sid()?;
    let mut pid = 0u32;
    // SAFETY: `pipe` is a valid pipe handle; `pid` is a valid out pointer.
    unsafe { GetNamedPipeServerProcessId(pipe, &raw mut pid) }.map_err(to_io)?;
    let refused = |who: &str| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("the pipe is served by another user ({who}, process {pid}); refusing to connect"),
        )
    };
    let token = open_process_token(pid);
    match token.as_ref().map_err(|_| ()).and_then(|t| token_user_sid(t.0).map_err(|_| ())) {
        Ok(sid) if sid == me => {
            // A sandboxed process of the same user must not serve the pipe either.
            let integrity = token.as_ref().ok().and_then(|t| token_integrity(t.0).ok());
            match integrity {
                Some(level) if level.may_serve() => Ok(()),
                level => Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "the pipe is served by a process of this user with integrity level {level:?} (process {pid}); \
                         refusing to connect"
                    ),
                )),
            }
        }
        Ok(sid) => Err(refused(&sid)),
        Err(()) => {
            let owner = object_owner(pipe)?;
            let label = if owner == me { object_integrity(pipe).ok() } else { None };
            if owner_fallback_accepts(&owner, &me, label) {
                Ok(())
            } else if owner == me {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "the pipe is served by a process of this user whose token cannot be read, with integrity \
                         label {label:?} (process {pid}); refusing to connect"
                    ),
                ))
            } else {
                Err(refused(&owner))
            }
        }
    }
}

/// Identity of the client of a connected server pipe. Unknown fields stay `None`.
pub(crate) fn client_peer(pipe: HANDLE) -> Peer {
    let mut pid = 0u32;
    // SAFETY: `pipe` is a valid, connected server pipe handle; `pid` is a valid out pointer.
    if unsafe { GetNamedPipeClientProcessId(pipe, &raw mut pid) }.is_err() || pid == 0 {
        return Peer::unknown();
    }
    // The client's token is queried right after the connection was accepted. Should the client
    // already have exited, its process object (and token) stay valid while it is referenced.
    match open_process_token(pid) {
        Ok(token) => {
            Peer { pid: Some(pid), elevated: token_elevated(token.0).ok(), integrity: token_integrity(token.0).ok() }
        }
        Err(e) => {
            tracing::debug!(pid, error = %e, "cannot query the IPC client's token");
            Peer { pid: Some(pid), ..Peer::unknown() }
        }
    }
}

/// A `SECURITY_ATTRIBUTES` structure granting access only to the current user and SYSTEM, with a
/// medium mandatory integrity label so that an elevated daemon stays reachable from normal
/// processes of the same user while sandboxed (low integrity) processes are rejected.
///
/// Because medium integrity clients can reach an elevated daemon, the daemon must check the
/// client's identity ([`Peer`]) before doing anything that would grant elevation (e.g. `exec`).
pub(crate) struct PipeSecurity {
    attrs: SECURITY_ATTRIBUTES,
    descriptor: PSECURITY_DESCRIPTOR,
}

impl PipeSecurity {
    pub(crate) fn current_user() -> io::Result<Self> {
        let sid = current_user_sid()?;
        let sddl = format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)S:(ML;;NW;;;ME)");
        let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `wide` is NUL terminated and outlives the call; `descriptor` is a valid out
        // pointer. The descriptor is freed in Drop.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(wide.as_ptr()),
                SDDL_REVISION_1,
                &raw mut descriptor,
                None,
            )
        }
        .map_err(to_io)?;
        let attrs = SECURITY_ATTRIBUTES {
            nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(24),
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        Ok(Self { attrs, descriptor })
    }

    /// Pointer suitable for `CreateNamedPipeW`. Valid as long as `self` is alive.
    pub(crate) fn as_ptr(&mut self) -> *mut c_void {
        (&raw mut self.attrs).cast()
    }
}

impl Drop for PipeSecurity {
    fn drop(&mut self) {
        // SAFETY: the descriptor was allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW
        // with LocalAlloc and is freed exactly once.
        unsafe { LocalFree(Some(HLOCAL(self.descriptor.0))) };
    }
}

// SAFETY: the structure only holds a pointer to an immutable, heap allocated security descriptor
// that is owned by this value.
unsafe impl Send for PipeSecurity {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hresults_map_to_io_errors() {
        let e = to_io(windows::core::Error::from_hresult(windows::core::HRESULT(0x8007_0002_u32 as i32)));
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn current_user_has_a_sid() {
        let sid = current_user_sid().unwrap();
        assert!(sid.starts_with("S-1-"), "{sid}");
    }

    /// An unnamed event object of this process with the given security descriptor (`None`: the
    /// default one).
    fn event_with(sddl: Option<&str>) -> OwnedHandle {
        use windows::Win32::System::Threading::CreateEventW;
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let wide: Vec<u16> = sddl.unwrap_or("").encode_utf16().chain(std::iter::once(0)).collect();
        if sddl.is_some() {
            // SAFETY: `wide` is NUL terminated; `descriptor` is a valid out pointer, freed below.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(wide.as_ptr()),
                    SDDL_REVISION_1,
                    &raw mut descriptor,
                    None,
                )
            }
            .unwrap();
        }
        let attrs = SECURITY_ATTRIBUTES {
            nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap(),
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: `attrs` and its descriptor outlive the call; an unnamed event.
        let event = unsafe { CreateEventW(Some(&raw const attrs), true, false, PCWSTR::null()) }.unwrap();
        if sddl.is_some() {
            // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW; freed once.
            unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        }
        OwnedHandle(event)
    }

    #[test]
    fn integrity_labels_of_objects_are_read() {
        let me = current_user_sid().unwrap();
        // No explicit label: medium (the label of objects of unsandboxed processes).
        let plain = event_with(None);
        assert_eq!(object_integrity(plain.0).unwrap(), Integrity::Medium);
        // The label of the daemon's pipes.
        let medium = event_with(Some(&format!("D:P(A;;GA;;;{me})(A;;GA;;;SY)S:(ML;;NW;;;ME)")));
        assert_eq!(object_integrity(medium.0).unwrap(), Integrity::Medium);
        // What a sandboxed process' objects carry.
        let low = event_with(Some(&format!("D:P(A;;GA;;;{me})S:(ML;;NW;;;LW)")));
        assert_eq!(object_integrity(low.0).unwrap(), Integrity::Low);
    }

    /// V4-N3: when the server's token cannot be read, a pipe owned by the current user is only
    /// accepted with a label of at least medium (a sandboxed process can hide its token from
    /// its own user, but cannot raise the label of its objects).
    #[test]
    fn owner_fallback_checks_the_label_of_the_users_pipes() {
        let me = "S-1-5-21-1-2-3-1001";
        assert!(owner_fallback_accepts(SID_ADMINISTRATORS, me, None));
        assert!(owner_fallback_accepts(SID_SYSTEM, me, None));
        assert!(owner_fallback_accepts(me, me, Some(Integrity::Medium)));
        assert!(owner_fallback_accepts(me, me, Some(Integrity::High)));
        assert!(!owner_fallback_accepts(me, me, Some(Integrity::Low)));
        assert!(!owner_fallback_accepts(me, me, Some(Integrity::Untrusted)));
        assert!(!owner_fallback_accepts(me, me, None), "a label that cannot be read is refused");
        assert!(!owner_fallback_accepts("S-1-5-21-1-2-3-1002", me, Some(Integrity::High)), "another user");
    }
}
