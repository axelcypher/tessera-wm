//! Running the command of a `custom` widget.
//!
//! The command line is split with the same (Windows) quoting rules as `exec`; the program is
//! resolved and the arguments are quoted by [`crate::cmdline`], and the process is started
//! directly with `CreateProcessW`, without a shell (`cmd /c …` or
//! `powershell -NoProfile -Command …` can be written explicitly). The process
//!
//! * runs without a console window (`CREATE_NO_WINDOW`), with stdin and stderr connected to the
//!   null device and stdout to a pipe of which at most [`MAX_OUTPUT`] bytes are read; only these
//!   three handles are inherited (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`), never another handle of
//!   the bar;
//! * is created suspended, put into a job object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and
//!   only then resumed through the thread handle `CreateProcessW` returned (no system-wide
//!   thread snapshot, P4-N12), so that every process it starts is in the job as well;
//! * is terminated with its whole process tree when the timeout expires, and any process it
//!   left behind is killed when the job is closed.
//!
//! The sampler runs at most one command per widget at a time (see `sampler::spawn_once`).

use std::fs::File;
use std::io::Read;
use std::os::windows::io::FromRawHandle;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    GENERIC_READ, GENERIC_WRITE, HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation, WAIT_OBJECT_0,
};
use windows::Win32::Globalization::{CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    STARTUPINFOW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR, w};

use super::util::{OwnedHandle, from_wide, wide};
use crate::cmdline;

/// Maximum run time of a command.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);
/// Maximum amount of output read from a command.
const MAX_OUTPUT: u64 = 64 * 1024;

/// A job object that kills its processes when it is closed.
struct KillOnClose(OwnedHandle);

impl KillOnClose {
    fn new() -> Option<Self> {
        // SAFETY: anonymous job without security attributes; the handle is owned below.
        let job = OwnedHandle(unsafe { CreateJobObjectW(None, PCWSTR::null()) }.ok()?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // The structure is about 150 bytes; the cast cannot truncate.
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        // SAFETY: `limits` is a valid JOBOBJECT_EXTENDED_LIMIT_INFORMATION of `size` bytes.
        unsafe {
            SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, std::ptr::from_ref(&limits).cast(), size)
        }
        .ok()?;
        Some(Self(job))
    }

    fn adopt(&self, process: HANDLE) -> bool {
        // SAFETY: valid job and process handles.
        unsafe { AssignProcessToJobObject(self.0.0, process) }.is_ok()
    }

    fn terminate(&self) {
        // SAFETY: valid job handle owned by `self`.
        if let Err(e) = unsafe { TerminateJobObject(self.0.0, 1) } {
            // Closing the job (KILL_ON_JOB_CLOSE) still ends the processes.
            tracing::debug!("TerminateJobObject failed: {e}");
        }
    }
}

/// Waits for a process until `deadline`; returns whether it exited.
fn wait_until(process: HANDLE, deadline: Instant) -> bool {
    let left = deadline.saturating_duration_since(Instant::now());
    let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: a valid process handle owned by the caller.
    unsafe { WaitForSingleObject(process, ms) == WAIT_OBJECT_0 }
}

/// Decodes command output: UTF-8 when valid (an incomplete sequence at the cut-off is
/// dropped), otherwise the OEM code page that console programs use by default.
pub(crate) fn decode_output(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => return s.to_owned(),
        Err(e) if e.error_len().is_none() => {
            // Only the end is incomplete (the output was cut off in a character).
            return String::from_utf8_lossy(&raw[..e.valid_up_to()]).into_owned();
        }
        Err(_) => {}
    }
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY: `raw` is a valid byte slice (at most MAX_OUTPUT bytes); the first call only
    // computes the length.
    let len = unsafe { MultiByteToWideChar(CP_OEMCP, flags, raw, None) };
    let Ok(len @ 1..) = usize::try_from(len) else { return String::from_utf8_lossy(raw).into_owned() };
    let mut wide = vec![0u16; len];
    // SAFETY: `wide` has room for the `len` characters computed above.
    let written = unsafe { MultiByteToWideChar(CP_OEMCP, flags, raw, Some(&mut wide)) };
    let written = usize::try_from(written).unwrap_or(0).min(wide.len());
    String::from_utf16_lossy(&wide[..written])
}

/// A directory reported by a `Get…DirectoryW` function.
fn system_dir(get: impl Fn(&mut [u16]) -> u32) -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let len = usize::try_from(get(&mut buf)).ok().filter(|l| *l > 0 && *l < buf.len())?;
    Some(PathBuf::from(from_wide(&buf[..len])))
}

/// The directories searched for a bare program name, in the order the Rust standard library
/// uses: the directory of the bar, the system directory, the Windows directory, `PATH`.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)) {
        dirs.push(dir);
    }
    // SAFETY: the buffers are writable and their length is passed.
    dirs.extend(system_dir(|b| unsafe { GetSystemDirectoryW(Some(b)) }));
    // SAFETY: as above.
    dirs.extend(system_dir(|b| unsafe { GetWindowsDirectoryW(Some(b)) }));
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(cmdline::split_path(&path.to_string_lossy()));
    }
    dirs
}

/// An inheritable handle to the null device.
fn null_device(inherit: &SECURITY_ATTRIBUTES) -> windows::core::Result<OwnedHandle> {
    // SAFETY: static device name and valid security attributes; the handle is owned below.
    let handle = unsafe {
        CreateFileW(
            w!("NUL"),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            Some(std::ptr::from_ref(inherit)),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }?;
    Ok(OwnedHandle(handle))
}

/// A `PROC_THREAD_ATTRIBUTE_LIST` with a handle list; deleted when dropped. The handle array
/// must outlive the list (it is referenced, not copied), so the list owns it.
struct AttributeList {
    buffer: Vec<u8>,
    handles: Box<[HANDLE]>,
}

impl AttributeList {
    fn with_handles(handles: Box<[HANDLE]>) -> windows::core::Result<Self> {
        let mut size = 0usize;
        // SAFETY: the size query with a null list fails with ERROR_INSUFFICIENT_BUFFER and
        // reports the size.
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &raw mut size) };
        let mut list = Self { buffer: vec![0u8; size.max(1)], handles };
        // SAFETY: the buffer has the reported size; one attribute.
        unsafe { InitializeProcThreadAttributeList(Some(list.ptr()), 1, None, &raw mut size) }?;
        // SAFETY: the list was initialised for one attribute; the handle array lives in `list`
        // (boxed, so it does not move) for as long as the list.
        let updated = unsafe {
            UpdateProcThreadAttribute(
                list.ptr(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(list.handles.as_ptr().cast()),
                std::mem::size_of_val(&*list.handles),
                None,
                None,
            )
        };
        if let Err(e) = updated {
            // SAFETY: initialised above and deleted exactly once (Drop is not run for an error
            // return because the buffer is cleared).
            unsafe { DeleteProcThreadAttributeList(list.ptr()) };
            list.buffer.clear();
            return Err(e);
        }
        Ok(list)
    }

    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_mut_ptr().cast())
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        if !self.buffer.is_empty() {
            // SAFETY: the list was initialised in `with_handles` and is deleted once.
            unsafe { DeleteProcThreadAttributeList(self.ptr()) };
        }
    }
}

/// A started, suspended process with its job.
struct Started {
    process: OwnedHandle,
    thread: OwnedHandle,
    stdout: File,
}

/// Starts `program` (resolved) with `args`, suspended, with stdout connected to a pipe.
fn start(program: &std::path::Path, args: &[String]) -> Result<Started, String> {
    let inherit = SECURITY_ATTRIBUTES {
        // The structure is 24 bytes; the cast cannot truncate.
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: true.into(),
    };
    let null = null_device(&inherit).map_err(|e| format!("cannot open the null device: {e}"))?;
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: valid out pointers and security attributes; the handles are owned below.
    unsafe { CreatePipe(&raw mut read, &raw mut write, Some(std::ptr::from_ref(&inherit)), 0) }
        .map_err(|e| format!("cannot create a pipe: {e}"))?;
    let (read, write) = (OwnedHandle(read), OwnedHandle(write));
    // Only the child's end is inherited.
    // SAFETY: a valid pipe handle owned above.
    unsafe { SetHandleInformation(read.0, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) }
        .map_err(|e| format!("cannot prepare the pipe: {e}"))?;
    let mut attributes = AttributeList::with_handles(Box::new([null.0, write.0]))
        .map_err(|e| format!("cannot restrict the inherited handles: {e}"))?;
    let program_text = program.to_string_lossy();
    let mut line = wide(&cmdline::command_line(&program_text, args));
    let application = wide(&program_text);
    let home = tessera_config::paths::home_dir().map(|h| wide(&h.to_string_lossy()));
    let info = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            // The structure is about 110 bytes; the cast cannot truncate.
            cb: std::mem::size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: null.0,
            hStdOutput: write.0,
            hStdError: null.0,
            ..Default::default()
        },
        lpAttributeList: attributes.ptr(),
    };
    let mut pi = PROCESS_INFORMATION::default();
    let flags = CREATE_NO_WINDOW | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: NUL-terminated application name, a writable NUL-terminated command line (which
    // CreateProcessW may modify), an extended startup structure whose attribute list and
    // handles outlive the call, and a valid out pointer.
    let created = unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            flags,
            None,
            home.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr())),
            (&raw const info).cast::<STARTUPINFOW>(),
            &raw mut pi,
        )
    };
    drop(attributes);
    created.map_err(|e| format!("cannot start '{program_text}': {e}"))?;
    let (process, thread) = (OwnedHandle(pi.hProcess), OwnedHandle(pi.hThread));
    // The child has its own copy; ours must be closed, or reading would never see the end.
    drop(write);
    drop(null);
    // SAFETY: the pipe handle is released by its owner and owned by the file from here on,
    // which closes it.
    let stdout = unsafe { File::from_raw_handle(read.into_raw().0) };
    Ok(Started { process, thread, stdout })
}

/// Runs `command_line` and returns its raw standard output, or a description of the failure.
pub(crate) fn run(command_line: &str, timeout: Duration) -> Result<Vec<u8>, String> {
    let tokens = tessera_core::command::tokenize(command_line).map_err(|e| e.message)?;
    let (program, args) = tokens.split_first().ok_or_else(|| "empty command line".to_owned())?;
    let resolved = cmdline::resolve_program(program, &search_dirs(), std::path::Path::is_file)?;
    let job = KillOnClose::new();
    let Started { process, thread, stdout } = start(&resolved, args)?;
    let adopted = job.as_ref().is_some_and(|j| j.adopt(process.0));
    if !adopted {
        tracing::debug!("custom command '{program}' runs without a job object");
    }
    // SAFETY: the primary thread of the suspended process, returned by CreateProcessW.
    if unsafe { ResumeThread(thread.0) } == u32::MAX {
        // SAFETY: a process handle with full access returned by CreateProcessW.
        let _ = unsafe { TerminateProcess(process.0, 1) };
        return Err(format!("cannot resume '{program}'"));
    }
    drop(thread);
    let deadline = Instant::now() + timeout;
    let (tx, rx) = crossbeam_channel::bounded(1);
    // The reader is detached: it ends when the pipe closes, which terminating the job
    // guarantees for every process in it.
    let reader = std::thread::Builder::new().name("tessera-bar-cmd-out".into()).spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(MAX_OUTPUT).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let output = match reader {
        Ok(_) => rx.recv_deadline(deadline).ok(),
        Err(e) => {
            tracing::warn!("cannot read the output of '{program}': {e}");
            None
        }
    };
    let exited = output.is_some() && wait_until(process.0, deadline);
    if !exited {
        match job.as_ref().filter(|_| adopted) {
            Some(job) => job.terminate(),
            None => {
                // SAFETY: a process handle with full access returned by CreateProcessW.
                let _ = unsafe { TerminateProcess(process.0, 1) };
            }
        }
        // Termination is asynchronous; give it a moment but never block indefinitely.
        let _ = wait_until(process.0, Instant::now() + Duration::from_secs(1));
    }
    // Closing the job kills any process the command left behind.
    drop(job);
    match output {
        Some(out) if exited => Ok(out),
        _ => Err(format!("'{program}' did not finish within {} s and was terminated", timeout.as_secs())),
    }
}
