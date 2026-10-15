//! Launching programs (the `exec` command) and Tessera companion processes.
//!
//! Console windows: Tessera runs without a console, so a console program started with `exec` gets
//! a new console window. That is wanted for interactive programs (`exec pwsh`), but not for shells
//! that only run a command and exit — hotkeys migrated from whkd use
//! `pwsh -NoProfile -WindowStyle Hidden -Command "..."`, which would otherwise flash a console
//! window on every key press. The rule ([`is_background_shell`]):
//!
//! * `pwsh` / `powershell` with `-Command`, `-File` or `-EncodedCommand` (any accepted
//!   abbreviation) and without `-NoExit`, and
//! * `cmd` with `/c` (and without `/k`)
//!
//! are started with `CREATE_NO_WINDOW`. Every other program keeps the default behaviour.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use tessera_core::command::tokenize;

#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;
#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How a started process relates to consoles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Console {
    /// Console programs get their own (visible) console window.
    Visible,
    /// Console programs get a console without a window.
    Hidden,
    /// No console at all (Tessera's own GUI companions).
    Detached,
}

fn detach(cmd: &mut Command, console: Console) {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A visible console is always a new one: never the terminal the daemon may run in with
        // `--foreground` (the flag is ignored for GUI programs).
        let flags = match console {
            Console::Visible => CREATE_NEW_CONSOLE | CREATE_NEW_PROCESS_GROUP,
            Console::Hidden => CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW,
            Console::Detached => DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        };
        cmd.creation_flags(flags);
    }
    #[cfg(not(windows))]
    let _ = console;
}

/// Whether `program args...` runs a shell non-interactively (see the module documentation).
/// Such processes are started without a console window.
#[must_use]
pub fn is_background_shell<S: AsRef<str>>(program: &str, args: &[S]) -> bool {
    // The file name without extension; both separators are accepted on every platform.
    let file = program.rsplit(['/', '\\']).next().unwrap_or(program).to_ascii_lowercase();
    let stem = file.strip_suffix(".exe").unwrap_or(&file);
    let switches: Vec<String> = args
        .iter()
        .map(|a| a.as_ref().to_ascii_lowercase())
        .filter_map(|a| a.strip_prefix('-').or_else(|| a.strip_prefix('/')).map(str::to_owned))
        .collect();
    let abbreviates = |s: &str, full: &str| !s.is_empty() && full.starts_with(s);
    match stem {
        "pwsh" | "powershell" => {
            let runs = switches.iter().any(|s| {
                abbreviates(s, "command") || abbreviates(s, "file") || abbreviates(s, "encodedcommand") || s == "ec"
            });
            let stays = switches.iter().any(|s| s == "noexit" || s == "noe");
            runs && !stays
        }
        "cmd" => switches.iter().any(|s| s == "c") && !switches.iter().any(|s| s == "k"),
        _ => false,
    }
}

/// Runs a command line (as written after `exec`) without waiting for it. The first token is the
/// program (searched on `PATH`), the rest are its arguments (Windows quoting rules).
///
/// Non-interactive shell invocations are started without a console window (see
/// [`is_background_shell`]).
pub fn exec(command_line: &str) -> io::Result<()> {
    let tokens = tokenize(command_line).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.message))?;
    let (program, args) =
        tokens.split_first().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command line"))?;
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(home) = tessera_config::paths::home_dir() {
        cmd.current_dir(home);
    }
    detach(&mut cmd, if is_background_shell(program, args) { Console::Hidden } else { Console::Visible });
    cmd.spawn().map(drop)
}

/// Path of a companion executable (`tessera-bar`, `tessera-fx`, ...) next to the current one.
#[must_use]
pub fn companion_path(name: &str) -> PathBuf {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .map_or_else(|| PathBuf::from(&file), |dir| dir.join(&file))
}

/// Starts a companion process without a console window.
pub fn spawn_companion(path: &Path, args: &[&str]) -> io::Result<Child> {
    let mut cmd = Command::new(path);
    cmd.args(args);
    detach(&mut cmd, Console::Detached);
    cmd.spawn()
}

/// Quotes one argument for a Windows command line (the rules of `CommandLineToArgvW`, which
/// programs use to split it): arguments with spaces, tabs or quotes are enclosed in quotes,
/// quotes are escaped, and backslashes are doubled where they precede a quote.
#[must_use]
pub fn quote_argument(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// A Windows command line for a program and its arguments.
#[must_use]
pub fn command_line<S: AsRef<str>>(program: &str, args: &[S]) -> String {
    // The program name is not parsed with the escaping rules: quotes only group it.
    let mut line = if program.contains([' ', '\t']) { format!("\"{program}\"") } else { program.to_owned() };
    for arg in args {
        line.push(' ');
        line.push_str(&quote_argument(arg.as_ref()));
    }
    line
}

/// Whether the user's shell may be the parent of a program that an elevated Tessera starts
/// unelevated (the program gets the shell's token):
///
/// * the shell must run as the same user as Tessera. It does not when Tessera was started with
///   another user's credentials ("run as administrator" by a standard user): programs would run
///   as the desktop user, and the bar would not even reach the daemon;
/// * the shell must not have been started elevated itself (`elevated_shell`: the elevated half
///   of a split token): its children would run elevated, which is what the unelevated start
///   exists to prevent.
pub fn shell_may_start_programs(same_user: bool, elevated_shell: bool) -> Result<(), &'static str> {
    if !same_user {
        return Err("the user's shell runs as another user than Tessera (was Tessera started with another user's \
                    credentials?); Tessera runs elevated and only starts programs with the rights of its own user, \
                    through the shell, so nothing is started");
    }
    if elevated_shell {
        return Err("the user's shell runs elevated; Tessera runs elevated and only starts programs with the user's \
                    normal rights, through the shell, so nothing is started");
    }
    Ok(())
}

/// Starting programs **unelevated** while Tessera runs elevated.
///
/// An elevated daemon must not run what a user-writable file asks for with its own rights:
/// `tessera.toml` (hotkeys with `exec`, the bar's `command` widgets) can be changed by any
/// unelevated process of the user. Programs are therefore started as children of the user's
/// shell (`explorer.exe`, found with `GetShellWindow`): with
/// `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` the new process gets the shell's token, i.e. the user's
/// normal rights. Without a shell nothing is started (an error): falling back to an elevated
/// start would reopen the hole.
#[cfg(windows)]
pub mod unelevated {
    use std::ffi::c_void;
    use std::io;
    use std::path::Path;

    use tessera_core::command::tokenize;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Security::{
        EqualSid, GetTokenInformation, TOKEN_ELEVATION, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
        TOKEN_USER, TokenElevation, TokenElevationType, TokenElevationTypeFull, TokenUser,
    };
    use windows::Win32::System::Threading::{
        CREATE_NEW_CONSOLE, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CreateProcessW, DETACHED_PROCESS,
        DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess,
        InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess, OpenProcessToken,
        PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, PROCESS_CREATE_PROCESS, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
        PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
        WaitForSingleObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};
    use windows::core::{HSTRING, PCWSTR, PWSTR};

    /// `STILL_ACTIVE`: the exit code of a process that has not exited.
    const STILL_ACTIVE: u32 = 259;

    /// Closes a handle when dropped.
    struct Owned(HANDLE);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the handle is owned by this value and closed once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn to_io(e: &windows::core::Error) -> io::Error {
        // `HRESULT_FROM_WIN32` codes carry the Win32 error in the low word.
        let code = e.code().0 as u32;
        if code & 0xFFFF_0000 == 0x8007_0000 {
            io::Error::from_raw_os_error((code & 0xFFFF) as i32)
        } else {
            io::Error::other(e.message())
        }
    }

    /// Whether the current process runs elevated.
    #[must_use]
    pub fn current_process_elevated() -> bool {
        let mut token = HANDLE::default();
        // SAFETY: GetCurrentProcess returns a pseudo handle; `token` is a valid out pointer and
        // is closed by `Owned`.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.is_err() {
            return false;
        }
        let token = Owned(token);
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        // SAFETY: the buffer is a TOKEN_ELEVATION of the size passed.
        unsafe {
            GetTokenInformation(
                token.0,
                TokenElevation,
                Some((&raw mut elevation).cast::<c_void>()),
                u32::try_from(std::mem::size_of::<TOKEN_ELEVATION>()).unwrap_or(4),
                &raw mut len,
            )
        }
        .is_ok()
            && elevation.TokenIsElevated != 0
    }

    /// Reads a variable sized token information class into a pointer aligned buffer.
    fn token_information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<u64>> {
        let mut len = 0u32;
        // SAFETY: the first call only reports the size needed (it fails with
        // ERROR_INSUFFICIENT_BUFFER, which is expected); `len` is a valid out pointer.
        let _ = unsafe { GetTokenInformation(token, class, None, 0, &raw mut len) };
        if len == 0 {
            return Err(io::Error::other("the token information has no size"));
        }
        let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: the buffer holds at least `len` writable bytes and is 8 byte aligned.
        unsafe { GetTokenInformation(token, class, Some(buffer.as_mut_ptr().cast::<c_void>()), len, &raw mut len) }
            .map_err(|e| to_io(&e))?;
        Ok(buffer)
    }

    /// Checks the token of the shell process (see [`super::shell_may_start_programs`]).
    fn verify_shell(shell: HANDLE) -> io::Result<()> {
        let mut shell_token = HANDLE::default();
        // SAFETY: `shell` is a process handle with PROCESS_QUERY_LIMITED_INFORMATION access;
        // `shell_token` is a valid out pointer and is closed by `Owned`.
        unsafe { OpenProcessToken(shell, TOKEN_QUERY, &raw mut shell_token) }.map_err(|e| to_io(&e))?;
        let shell_token = Owned(shell_token);
        let mut own_token = HANDLE::default();
        // SAFETY: as above, for the pseudo handle of the current process.
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut own_token) }.map_err(|e| to_io(&e))?;
        let own_token = Owned(own_token);
        let shell_user = token_information(shell_token.0, TokenUser)?;
        let own_user = token_information(own_token.0, TokenUser)?;
        // SAFETY: both buffers hold a TOKEN_USER structure (aligned) whose SID points into the
        // buffer, which is alive for the comparison.
        let same_user = unsafe {
            let shell_sid = (*shell_user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let own_sid = (*own_user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            EqualSid(shell_sid, own_sid).is_ok()
        };
        let mut kind = TOKEN_ELEVATION_TYPE::default();
        let mut len = 0u32;
        // SAFETY: the buffer is a TOKEN_ELEVATION_TYPE of the size passed.
        unsafe {
            GetTokenInformation(
                shell_token.0,
                TokenElevationType,
                Some((&raw mut kind).cast::<c_void>()),
                u32::try_from(std::mem::size_of::<TOKEN_ELEVATION_TYPE>()).unwrap_or(4),
                &raw mut len,
            )
        }
        .map_err(|e| to_io(&e))?;
        super::shell_may_start_programs(same_user, kind == TokenElevationTypeFull)
            .map_err(|reason| io::Error::new(io::ErrorKind::PermissionDenied, reason))
    }

    /// A process started by [`exec`] or [`spawn_companion`].
    #[derive(Debug)]
    pub struct ShellChild {
        process: HANDLE,
        pid: u32,
    }

    // SAFETY: the process handle may be used from any thread.
    unsafe impl Send for ShellChild {}

    impl ShellChild {
        /// The process id.
        #[must_use]
        pub const fn id(&self) -> u32 {
            self.pid
        }

        /// The exit code if the process has exited.
        pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
            // SAFETY: the handle is owned and valid.
            if unsafe { WaitForSingleObject(self.process, 0) } != WAIT_OBJECT_0 {
                return Ok(None);
            }
            let mut code = STILL_ACTIVE;
            // SAFETY: as above; `code` is a valid out pointer.
            unsafe { GetExitCodeProcess(self.process, &raw mut code) }.map_err(|e| to_io(&e))?;
            Ok(Some(code as i32))
        }

        /// Terminates the process and waits (briefly) until it has exited.
        pub fn kill(&mut self) {
            // SAFETY: the handle is owned and valid; the process may already have exited.
            unsafe {
                let _ = TerminateProcess(self.process, 1);
                let _ = WaitForSingleObject(self.process, 5_000);
            }
        }
    }

    impl Drop for ShellChild {
        fn drop(&mut self) {
            // SAFETY: the handle is owned by this value and closed once.
            unsafe {
                let _ = CloseHandle(self.process);
            }
        }
    }

    /// Frees an initialized attribute list.
    struct AttributeList(Vec<usize>);

    impl AttributeList {
        fn as_list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
            LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_mut_ptr().cast())
        }
    }

    impl Drop for AttributeList {
        fn drop(&mut self) {
            let list = self.as_list();
            // SAFETY: the list was initialized by InitializeProcThreadAttributeList.
            unsafe { DeleteProcThreadAttributeList(list) };
        }
    }

    /// Creates a process from `command_line` as a child of the user's shell.
    fn spawn(command_line: &str, flags: PROCESS_CREATION_FLAGS, directory: Option<&Path>) -> io::Result<ShellChild> {
        // SAFETY: no arguments.
        let shell = unsafe { GetShellWindow() };
        if shell.is_invalid() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the user's shell (explorer.exe) is not running; Tessera runs elevated and only starts programs with \
                 the user's normal rights, through the shell",
            ));
        }
        let mut shell_pid = 0u32;
        // SAFETY: `shell` is a window handle; `shell_pid` is a valid out pointer.
        unsafe { GetWindowThreadProcessId(shell, Some(&raw mut shell_pid)) };
        let access = PROCESS_CREATE_PROCESS | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: plain call; the returned handle is owned by `Owned`.
        let parent = Owned(unsafe { OpenProcess(access, false, shell_pid) }.map_err(|e| to_io(&e))?);
        // The new process gets the shell's token: it must be the user's normal one.
        verify_shell(parent.0)?;

        let mut size = 0usize;
        // SAFETY: the first call only reports the size needed (it fails with
        // ERROR_INSUFFICIENT_BUFFER, which is expected).
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &raw mut size) };
        // Allocated as pointers, so that the list is pointer aligned.
        let mut buffer = vec![0usize; size.div_ceil(std::mem::size_of::<usize>()).max(1)];
        // SAFETY: the buffer holds at least `size` writable bytes.
        unsafe {
            InitializeProcThreadAttributeList(
                Some(LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast())),
                1,
                None,
                &raw mut size,
            )
        }
        .map_err(|e| to_io(&e))?;
        // Initialized: deleted again when dropped.
        let mut attributes = AttributeList(buffer);
        let list = attributes.as_list();
        let parent_handle = parent.0;
        // SAFETY: the value is a HANDLE that stays valid (owned by `parent`) until CreateProcessW
        // returned; the size matches.
        unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                Some((&raw const parent_handle).cast::<c_void>()),
                std::mem::size_of::<HANDLE>(),
                None,
                None,
            )
        }
        .map_err(|e| to_io(&e))?;

        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = u32::try_from(std::mem::size_of::<STARTUPINFOEXW>()).unwrap_or(0);
        startup.lpAttributeList = list;
        let mut info = PROCESS_INFORMATION::default();
        let mut line: Vec<u16> = command_line.encode_utf16().chain(std::iter::once(0)).collect();
        let directory = directory.map(|d| HSTRING::from(d.as_os_str()));
        let directory_ptr = directory.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr()));
        // SAFETY: `line` is a writable NUL terminated buffer, `startup` and `info` are valid and
        // outlive the call, the attribute list and the parent handle are alive.
        unsafe {
            CreateProcessW(
                PCWSTR::null(),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                flags | EXTENDED_STARTUPINFO_PRESENT,
                None,
                directory_ptr,
                &raw const startup.StartupInfo,
                &raw mut info,
            )
        }
        .map_err(|e| to_io(&e))?;
        drop(Owned(info.hThread));
        Ok(ShellChild { process: info.hProcess, pid: info.dwProcessId })
    }

    /// Runs a command line like [`super::exec`], with the user's normal rights.
    pub fn exec(command_line: &str) -> io::Result<()> {
        let tokens = tokenize(command_line).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.message))?;
        let (program, args) =
            tokens.split_first().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command line"))?;
        let flags = if super::is_background_shell(program, args) {
            CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
        } else {
            CREATE_NEW_CONSOLE | CREATE_NEW_PROCESS_GROUP
        };
        let home = tessera_config::paths::home_dir();
        spawn(&super::command_line(program, args), flags, home.as_deref()).map(drop)
    }

    /// Starts a companion like [`super::spawn_companion`], with the user's normal rights.
    pub fn spawn_companion(path: &Path, args: &[&str]) -> io::Result<ShellChild> {
        let line = super::command_line(&path.display().to_string(), args);
        spawn(&line, DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_rejects_empty() {
        assert!(exec("").is_err());
        assert!(exec("\"unterminated").is_err());
    }

    #[test]
    fn only_the_users_own_unelevated_shell_starts_programs() {
        // N10 (phase 2, attempt 3): the shell's token is checked before it becomes the parent.
        assert_eq!(shell_may_start_programs(true, false), Ok(()));
        let other_user = shell_may_start_programs(false, false).unwrap_err();
        assert!(other_user.contains("another user"), "{other_user}");
        let elevated = shell_may_start_programs(true, true).unwrap_err();
        assert!(elevated.contains("elevated"), "{elevated}");
        assert!(shell_may_start_programs(false, true).is_err());
    }

    #[test]
    fn background_shells_are_recognized() {
        let yes: &[(&str, &[&str])] = &[
            ("pwsh", &["-NoProfile", "-WindowStyle", "Hidden", "-Command", "Start-Process x"]),
            ("PowerShell.exe", &["-c", "echo"]),
            ("C:\\Program Files\\PowerShell\\7\\pwsh.exe", &["-File", "script.ps1"]),
            ("powershell", &["-EncodedCommand", "ZQBjAGgAbwA="]),
            ("pwsh", &["-ec", "ZQBjAGgAbwA="]),
            ("pwsh", &["-com", "Get-Date"]),
            ("cmd", &["/C", "echo hi"]),
            ("cmd.exe", &["/c", "start", "x"]),
        ];
        for (program, args) in yes {
            assert!(is_background_shell(program, args), "{program} {args:?}");
        }
        let no: &[(&str, &[&str])] = &[
            ("pwsh", &[]),
            ("pwsh", &["-NoProfile"]),
            ("pwsh", &["-NoExit", "-Command", "Get-Date"]),
            ("cmd", &[]),
            ("cmd", &["/k", "dir"]),
            ("wt.exe", &["-c"]),
            ("notepad.exe", &["/c"]),
        ];
        for (program, args) in no {
            assert!(!is_background_shell(program, args), "{program} {args:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn exec_starts_programs() {
        assert!(exec("true").is_ok());
        assert!(exec("this-program-does-not-exist-tessera").is_err());
    }

    #[test]
    fn command_lines_split_back_into_the_same_arguments() {
        // The arguments of a program started unelevated go through a command line: Windows
        // programs split it with the CommandLineToArgvW rules, which `tokenize` implements.
        let args = [
            "plain",
            "with space",
            "",
            "quote\"inside",
            r"C:\path\",
            r"C:\path with space\",
            r#"back\\"slash"#,
            "tab\there",
            "--config=C:\\Users\\me\\tessera.toml",
        ];
        let line = command_line(r"C:\Program Files\Tessera\tessera-bar.exe", &args);
        let tokens = tokenize(&line).unwrap();
        assert_eq!(tokens[0], r"C:\Program Files\Tessera\tessera-bar.exe");
        assert_eq!(&tokens[1..], &args, "{line}");
        assert_eq!(quote_argument("simple"), "simple");
        assert_eq!(quote_argument("a b"), "\"a b\"");
    }

    #[test]
    fn companion_is_next_to_exe() {
        let p = companion_path("tessera-bar");
        assert!(p.file_name().unwrap().to_string_lossy().starts_with("tessera-bar"));
    }
}
