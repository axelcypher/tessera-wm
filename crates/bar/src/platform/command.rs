//! Running the command of a `custom` widget.
//!
//! The command line is split with the same (Windows) quoting rules as `exec` and started
//! directly, without a shell (`cmd /C …` or `powershell -NoProfile -Command …` can be written
//! explicitly). The process
//!
//! * runs without a console window (`CREATE_NO_WINDOW`), with stdin and stderr connected to the
//!   null device and stdout to a pipe of which at most [`MAX_OUTPUT`] bytes are read;
//! * is created suspended, put into a job object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and
//!   only then resumed, so that every process it starts is in the job as well;
//! * is terminated with its whole process tree when the timeout expires, and any process it
//!   left behind is killed when the job is closed.
//!
//! The sampler runs at most one command per widget at a time (see `sampler::spawn_once`).

use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Globalization::{CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME, WaitForSingleObject,
};
use windows::core::PCWSTR;

use super::util::OwnedHandle;

/// Maximum run time of a command.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);
/// Maximum amount of output read from a command.
const MAX_OUTPUT: u64 = 64 * 1024;

/// A job object that kills its processes when it is closed.
struct KillOnClose(OwnedHandle);

impl KillOnClose {
    /// Creates the job and puts `child` into it. `None` if the system refuses.
    fn adopt(child: &Child) -> Option<Self> {
        // SAFETY: anonymous job without security attributes; the handle is owned below.
        let job = OwnedHandle(unsafe { CreateJobObjectW(None, PCWSTR::null()) }.ok()?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // The structure is about 150 bytes; the cast cannot truncate.
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        // SAFETY: `limits` is a valid JOBOBJECT_EXTENDED_LIMIT_INFORMATION of `size` bytes and
        // the process handle belongs to `child`, which outlives the call.
        unsafe {
            SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, std::ptr::from_ref(&limits).cast(), size)
                .ok()?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())).ok()?;
        }
        Some(Self(job))
    }

    fn terminate(&self) {
        // SAFETY: valid job handle owned by `self`.
        if let Err(e) = unsafe { TerminateJobObject(self.0.0, 1) } {
            // Closing the job (KILL_ON_JOB_CLOSE) still ends the processes.
            tracing::debug!("TerminateJobObject failed: {e}");
        }
    }
}

/// Resumes the (only) thread of a process created with `CREATE_SUSPENDED`. Returns whether a
/// thread was resumed.
fn resume_process(pid: u32) -> bool {
    // SAFETY: a snapshot of the system's threads; the handle is owned below.
    let snapshot = match unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) } {
        Ok(h) => OwnedHandle(h),
        Err(e) => {
            tracing::warn!("cannot enumerate threads: {e}");
            return false;
        }
    };
    let mut entry = THREADENTRY32 {
        // The structure is 28 bytes; the cast cannot truncate.
        dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    let mut resumed = false;
    // SAFETY: valid snapshot handle and an initialised entry with the correct dwSize.
    let mut more = unsafe { Thread32First(snapshot.0, &raw mut entry) }.is_ok();
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: plain handle query; the handle is owned below.
            if let Ok(thread) = unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID) } {
                let thread = OwnedHandle(thread);
                // SAFETY: a thread handle with THREAD_SUSPEND_RESUME access.
                resumed |= unsafe { ResumeThread(thread.0) } != u32::MAX;
            }
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(snapshot.0, &raw mut entry) }.is_ok();
    }
    resumed
}

/// Waits for `child` until `deadline`; returns whether it exited.
fn wait_until(child: &Child, deadline: Instant) -> bool {
    let left = deadline.saturating_duration_since(Instant::now());
    let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: the process handle is owned by `child`, which outlives the call.
    unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), ms) == WAIT_OBJECT_0 }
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

/// Runs `command_line` and returns its raw standard output, or a description of the failure.
pub(crate) fn run(command_line: &str, timeout: Duration) -> Result<Vec<u8>, String> {
    let tokens = tessera_core::command::tokenize(command_line).map_err(|e| e.message)?;
    let (program, args) = tokens.split_first().ok_or_else(|| "empty command line".to_owned())?;
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0);
    if let Some(home) = tessera_config::paths::home_dir() {
        cmd.current_dir(home);
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start '{program}': {e}"))?;
    let job = KillOnClose::adopt(&child);
    if job.is_none() {
        tracing::debug!("custom command '{program}' runs without a job object");
    }
    if !resume_process(child.id()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("cannot resume '{program}'"));
    }
    let deadline = Instant::now() + timeout;
    let (tx, rx) = crossbeam_channel::bounded(1);
    let stdout = child.stdout.take();
    // The reader is detached: it ends when the pipe closes, which terminating the job
    // guarantees for every process in it.
    let reader = std::thread::Builder::new().name("tessera-bar-cmd-out".into()).spawn(move || {
        let mut buf = Vec::new();
        if let Some(out) = stdout {
            let _ = out.take(MAX_OUTPUT).read_to_end(&mut buf);
        }
        let _ = tx.send(buf);
    });
    let output = match reader {
        Ok(_) => rx.recv_deadline(deadline).ok(),
        Err(e) => {
            tracing::warn!("cannot read the output of '{program}': {e}");
            None
        }
    };
    let exited = output.is_some() && wait_until(&child, deadline);
    if !exited {
        match &job {
            Some(job) => job.terminate(),
            None => {
                let _ = child.kill();
            }
        }
        // Termination is asynchronous; give it a moment but never block indefinitely (the
        // handles are closed when `child` is dropped; Windows has no zombies).
        let _ = wait_until(&child, Instant::now() + Duration::from_secs(1));
    }
    // Closing the job kills any process the command left behind.
    drop(job);
    match output {
        Some(out) if exited => Ok(out),
        _ => Err(format!("'{program}' did not finish within {} s and was terminated", timeout.as_secs())),
    }
}
