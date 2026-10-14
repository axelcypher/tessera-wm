//! Windows specific helpers: the session id used in pipe names and a security descriptor that
//! restricts the pipes to the current user.

use std::ffi::c_void;
use std::io;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

/// The Terminal Services session of the current process (0 if it cannot be determined).
pub(crate) fn session_id() -> u32 {
    let mut id = 0u32;
    // SAFETY: `id` is a valid out pointer for the duration of the call.
    let ok = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &raw mut id) };
    if ok.is_err() { 0 } else { id }
}

fn to_io(e: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(e.code().0)
}

/// Closes a handle when dropped.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by OpenProcessToken and is closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The SID of the user running this process, as an SDDL string (`S-1-5-21-...`).
fn current_user_sid() -> io::Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: `token` is a valid out pointer; the pseudo handle of the current process is valid.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.map_err(to_io)?;
    let token = OwnedHandle(token);
    let mut len = 0u32;
    // SAFETY: querying the required buffer size with a null buffer is the documented pattern;
    // the call fails with ERROR_INSUFFICIENT_BUFFER and sets `len`.
    let _ = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &raw mut len) };
    if len == 0 {
        return Err(io::Error::other("GetTokenInformation returned an empty size"));
    }
    // u64 storage keeps the TOKEN_USER structure suitably aligned.
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `buf` provides at least `len` writable bytes.
    unsafe { GetTokenInformation(token.0, TokenUser, Some(buf.as_mut_ptr().cast()), len, &raw mut len) }
        .map_err(to_io)?;
    // SAFETY: the buffer was filled with a TOKEN_USER structure by the call above and is aligned.
    let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
    let mut sid = PWSTR::null();
    // SAFETY: `user.User.Sid` points into `buf`, which is alive; `sid` is a valid out pointer.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &raw mut sid) }.map_err(to_io)?;
    // SAFETY: on success `sid` is a NUL terminated string allocated with LocalAlloc.
    let text = unsafe { sid.to_string() }.map_err(|e| io::Error::other(e.to_string()));
    // SAFETY: freeing the string returned by ConvertSidToStringSidW exactly once.
    unsafe { LocalFree(Some(HLOCAL(sid.0.cast()))) };
    text
}

/// A `SECURITY_ATTRIBUTES` structure granting access only to the current user and SYSTEM, with a
/// medium mandatory integrity label so that an elevated daemon stays reachable from normal
/// processes of the same user while sandboxed (low integrity) processes are rejected.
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
