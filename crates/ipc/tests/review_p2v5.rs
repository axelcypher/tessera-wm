//! Tests of the follow-up review of phase 2, attempt 5 (`docs/reviews/phase-2-attempt-5.md`),
//! adopted from `review-tests/phase-2-attempt-5-ipc.rs`: the client's check of the server
//! (`verify_server`, V4-N3) end to end, with real server processes.
//!
//! Every test starts a child process (this test binary, test `rv5_child_server`) that creates a
//! named pipe under a name in the test's own IPC namespace (`tessera_ipc::isolate`, service
//! `rv5-<pid>-<case>`); a running Tessera is never reached. The child runs with the user's
//! token; on request it denies access to its process object (its token can then not be read and
//! `verify_server` takes the owner fallback) and creates the pipe with a security descriptor of
//! its own.
//!
//! Changes against the reviewer's version: the tests with children of **low integrity** (the
//! user's token, duplicated and lowered to "Low") are ignored, run them on purpose with
//! `cargo test -p tessera-ipc --test review_p2v5 -- --ignored --skip rv5_child_server`; the tests
//! with ordinary children run in every Windows test run. `// SAFETY:` comments instead of allowing
//! undocumented unsafe blocks.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use tessera_ipc::{Client, ClientError, endpoint, isolate};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW, SDDL_REVISION_1, SE_KERNEL_OBJECT,
    SetSecurityInfo,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, DuplicateTokenEx, GetLengthSid, GetSecurityDescriptorDacl,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES,
    SecurityImpersonation, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel, TokenPrimary,
};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken,
    PROCESS_INFORMATION, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

const SE_GROUP_INTEGRITY: u32 = 0x20;

/// The child: serves one pipe (see the module documentation). Arguments come as extra test
/// filters: the pipe path, `rv5-hide`, `rv5-sddl=<SDDL>`.
#[test]
#[ignore = "child process of the other tests"]
fn rv5_child_server() {
    let args: Vec<String> = std::env::args().collect();
    let Some(path) = args.iter().find(|a| a.starts_with(r"\\.\pipe\")) else { return };
    // Never hang: the parent connects within seconds.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20));
        std::process::exit(30);
    });
    if args.iter().any(|a| a == "rv5-hide") {
        // Deny everybody but SYSTEM access to this process: its token can no longer be read.
        let sddl = HSTRING::from("D:P(A;;GA;;;SY)");
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: a valid SDDL string and out pointer; the descriptor lives until the process
        // exits.
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &raw mut sd, None) }
            .unwrap();
        let mut present = windows::core::BOOL(0);
        let mut defaulted = windows::core::BOOL(0);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        // SAFETY: `sd` is the descriptor converted above; valid out pointers.
        unsafe { GetSecurityDescriptorDacl(sd, &raw mut present, &raw mut dacl, &raw mut defaulted) }.unwrap();
        // SAFETY: the pseudo handle of this process and the DACL of the live descriptor.
        let rc = unsafe {
            SetSecurityInfo(
                GetCurrentProcess(),
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(dacl),
                None,
            )
        };
        if rc.0 != 0 {
            std::process::exit(11);
        }
    }
    let mut sd = PSECURITY_DESCRIPTOR::default();
    let attrs = args.iter().find_map(|a| a.strip_prefix("rv5-sddl=")).map(|sddl| {
        let sddl = HSTRING::from(sddl);
        // SAFETY: a valid string and out pointer; the descriptor lives until the process exits.
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &raw mut sd, None) }
            .is_err()
        {
            std::process::exit(12);
        }
        SECURITY_ATTRIBUTES {
            nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap(),
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        }
    });
    // SAFETY: a valid pipe name; the attributes (if any) point to the live descriptor above.
    let pipe = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(path.as_str()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE,
            1,
            4096,
            4096,
            0,
            attrs.as_ref().map(|a| a as *const SECURITY_ATTRIBUTES),
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        std::process::exit(20);
    }
    // SAFETY: the pipe created above, synchronous (no OVERLAPPED).
    let _ = unsafe { ConnectNamedPipe(pipe, None) };
    std::thread::sleep(Duration::from_millis(500));
    std::process::exit(0);
}

struct Child {
    process: HANDLE,
}

impl Child {
    /// Exit code if the child has ended.
    fn exit_code(&self) -> Option<u32> {
        // SAFETY: the process handle this struct owns.
        if unsafe { WaitForSingleObject(self.process, 0) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        // SAFETY: as above; valid out pointer.
        unsafe { GetExitCodeProcess(self.process, &raw mut code) }.unwrap();
        Some(code)
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: the process handle this struct owns, closed once.
        unsafe {
            let _ = TerminateProcess(self.process, 99);
            let _ = CloseHandle(self.process);
        }
    }
}

/// Starts the child server for `path` with the current token, lowered to low integrity if `low`.
fn spawn_child(path: &str, low: bool, extra: &[&str]) -> Child {
    let access = TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT;
    let mut own = HANDLE::default();
    // SAFETY: the pseudo handle of this process; valid out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), access, &raw mut own) }.unwrap();
    let mut token = HANDLE::default();
    // SAFETY: the token opened above; valid out pointer.
    unsafe { DuplicateTokenEx(own, access, None, SecurityImpersonation, TokenPrimary, &raw mut token) }.unwrap();
    if low {
        let mut sid = PSID::default();
        // SAFETY: a valid SID string and out pointer; the SID is freed below.
        unsafe { ConvertStringSidToSidW(&HSTRING::from("S-1-16-4096"), &raw mut sid) }.unwrap();
        let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: SE_GROUP_INTEGRITY } };
        // SAFETY: the SID converted above.
        let size = u32::try_from(std::mem::size_of::<TOKEN_MANDATORY_LABEL>()).unwrap() + unsafe { GetLengthSid(sid) };
        // SAFETY: our duplicated token; `label` and the SID it points to are alive.
        unsafe { SetTokenInformation(token, TokenIntegrityLevel, (&raw const label).cast(), size) }.unwrap();
        // SAFETY: allocated by ConvertStringSidToSidW, freed once, no longer used.
        unsafe { LocalFree(Some(HLOCAL(sid.0))) };
    }
    let exe = std::env::current_exe().unwrap();
    let mut line = format!("\"{}\" --exact rv5_child_server --ignored --nocapture \"{path}\"", exe.display());
    for e in extra {
        line.push_str(&format!(" \"{e}\""));
    }
    let mut wide: Vec<u16> = line.encode_utf16().chain(std::iter::once(0)).collect();
    let startup =
        STARTUPINFOW { cb: u32::try_from(std::mem::size_of::<STARTUPINFOW>()).unwrap(), ..Default::default() };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: our duplicated primary token, a mutable NUL terminated command line, valid startup
    // information and out pointer.
    unsafe {
        CreateProcessAsUserW(
            Some(token),
            PCWSTR::null(),
            Some(PWSTR(wide.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &raw const startup,
            &raw mut info,
        )
    }
    .unwrap();
    // SAFETY: handles this function owns, closed once; the process handle goes to `Child`.
    unsafe {
        let _ = CloseHandle(info.hThread);
        let _ = CloseHandle(token);
        let _ = CloseHandle(own);
    }
    Child { process: info.hProcess }
}

/// Connects to `service` once the child serves it. `Err(code)`: the child ended before.
fn connect_when_served(service: &str, child: &Child) -> Result<Result<Client, ClientError>, u32> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match Client::connect(service, Duration::from_secs(2)) {
            Err(ClientError::NotRunning { .. }) => {
                if let Some(code) = child.exit_code() {
                    return Err(code);
                }
                assert!(Instant::now() < deadline, "the child never served {service}");
                std::thread::sleep(Duration::from_millis(50));
            }
            other => return Ok(other),
        }
    }
}

fn case(name: &str, low: bool, extra: &[&str]) -> Result<Result<Client, ClientError>, u32> {
    assert!(isolate().is_some(), "isolated before any endpoint is used");
    let service = format!("rv5-{}-{name}", std::process::id());
    let path = endpoint(&service);
    assert!(!path.contains(r"\pipe\tessera-wm-") && !path.contains(r"\pipe\tessera-fx-"), "{path}");
    let child = spawn_child(&path, low, extra);
    connect_when_served(&service, &child)
}

fn refused(result: &Result<Result<Client, ClientError>, u32>) -> String {
    match result {
        Ok(Err(ClientError::Io(e))) if e.kind() == std::io::ErrorKind::PermissionDenied => e.to_string(),
        Ok(Err(e)) => panic!("refused, but not for the identity of the server: {e}"),
        Ok(Ok(_)) => panic!("the client accepted the server"),
        Err(code) => panic!("the child ended with {code} before serving"),
    }
}

/// Control: an ordinary server of this user is accepted (token readable).
#[test]
fn medium_server_is_accepted() {
    assert!(matches!(case("medium", false, &[]), Ok(Ok(_))));
}

/// Control for the owner fallback: an ordinary (medium) server whose token cannot be read is
/// accepted through the pipe owner (the user) and the label (none: medium).
#[test]
fn medium_server_with_hidden_token_is_accepted_by_the_owner_fallback() {
    assert!(matches!(case("medium-hide", false, &["rv5-hide"]), Ok(Ok(_))));
}

/// A sandboxed (low integrity) server with a readable token: refused by its token.
#[test]
#[ignore = "starts a process of low integrity; run on purpose"]
fn low_server_is_refused() {
    let e = refused(&case("low", true, &[]));
    assert!(e.contains("integrity level"), "{e}");
}

/// V4-N3: a low integrity server that hides its token: the owner fallback sees the user as owner
/// and must refuse because of the pipe's low label.
#[test]
#[ignore = "starts a process of low integrity; run on purpose"]
fn low_server_with_hidden_token_is_refused() {
    let e = refused(&case("low-hide", true, &["rv5-hide"]));
    assert!(e.contains("whose token cannot be read") && e.contains("Low"), "{e}");
}

/// The assumption of the fix: a low integrity process cannot give its pipe a medium label.
#[test]
#[ignore = "starts a process of low integrity; run on purpose"]
fn low_server_cannot_label_its_pipe_medium() {
    let result = case("low-medium-label", true, &["rv5-hide", "rv5-sddl=D:P(A;;GA;;;WD)S:(ML;;NW;;;ME)"]);
    match result {
        Err(code) => assert_eq!(code, 20, "CreateNamedPipeW fails"),
        Ok(Ok(_)) => panic!("a low integrity process served a pipe with a medium label and was accepted"),
        Ok(Err(e)) => panic!("the pipe was created; refused with {e}"),
    }
}

/// `object_integrity` takes the first mandatory label ACE, also an inherit-only one, which does
/// not apply to the pipe itself. A low integrity process cannot create such a pipe, or it is
/// refused.
#[test]
#[ignore = "starts a process of low integrity; run on purpose"]
fn low_server_with_an_inherit_only_medium_label_is_refused() {
    for (name, sddl) in [
        ("low-io-label", "rv5-sddl=D:P(A;;GA;;;WD)S:(ML;OICIIO;NW;;;ME)(ML;;NW;;;LW)"),
        ("low-io-only", "rv5-sddl=D:P(A;;GA;;;WD)S:(ML;OICIIO;NW;;;ME)"),
        ("low-no-label", "rv5-sddl=D:P(A;;GA;;;WD)"),
    ] {
        match case(name, true, &["rv5-hide", sddl]) {
            Err(code) => eprintln!("{name}: the child could not create the pipe (exit {code})"),
            Ok(Ok(_)) => panic!("{name}: accepted a low integrity server"),
            Ok(Err(e)) => eprintln!("{name}: refused: {e}"),
        }
    }
}
