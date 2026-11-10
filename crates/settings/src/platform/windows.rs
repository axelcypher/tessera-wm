//! Win32 helpers: console attachment, hard link counts, the paths of running executables and
//! activating the window of a running instance.

use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM};
use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, FreeConsole, GetConsoleWindow};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, MB_ICONERROR, MB_OK, MessageBoxW, SW_RESTORE,
    SetForegroundWindow, ShowWindow,
};
use windows::core::{BOOL, HSTRING, PWSTR};

/// The bit mask of the drive letters in use (bit 0: `A:`), without touching the drives.
pub(super) fn logical_drives() -> u32 {
    // SAFETY: GetLogicalDrives takes no arguments and only reads the drive letters in use.
    unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() }
}

/// Shows the system's "Open" dialog (on the calling thread, which it blocks) for one existing
/// file of the kinds `extensions` (`label` names them). `Ok(None)` when cancelled.
pub(super) fn open_file_dialog(title: &str, label: &str, extensions: &[&str]) -> Result<Option<PathBuf>, String> {
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
    };
    use windows::core::PCWSTR;

    // SAFETY: initializes COM (single-threaded apartment, as the dialog needs) for this thread;
    // balanced below when it succeeded.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
    let result = (|| -> windows::core::Result<Option<PathBuf>> {
        let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
        let (name, spec, all, any) =
            (HSTRING::from(label), HSTRING::from(patterns.join(";")), HSTRING::from("All files"), HSTRING::from("*.*"));
        let filters = [
            COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) },
            COMDLG_FILTERSPEC { pszName: PCWSTR(all.as_ptr()), pszSpec: PCWSTR(any.as_ptr()) },
        ];
        // SAFETY: the in-process file dialog of the shell; the strings behind the filters
        // outlive the dialog, which is used on this thread only.
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            dialog.SetFileTypes(&filters)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
            if let Err(e) = dialog.Show(None) {
                return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(e) };
            }
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string().map(PathBuf::from).ok();
            CoTaskMemFree(Some(name.0.cast()));
            Ok(path)
        }
    })();
    if initialized {
        // SAFETY: balances the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    result.map_err(|e| format!("cannot show the file dialog: {e}"))
}

pub(super) fn message_box(title: &str, text: &str) {
    let title = HSTRING::from(title);
    let text = HSTRING::from(text);
    // SAFETY: both strings are NUL terminated and outlive the (modal, blocking) call.
    unsafe { MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR) };
}

pub(super) fn with_parent_console<T>(f: impl FnOnce() -> T) -> T {
    // SAFETY: no preconditions; fails harmlessly when the parent has no console or this process
    // already has one (debug builds), in which case nothing is detached below.
    let attached = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok();
    let result = f();
    if attached {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        // SAFETY: detaches the console attached above; no handle of it is used afterwards.
        let _ = unsafe { FreeConsole() };
    }
    result
}

pub(super) fn has_console() -> bool {
    // SAFETY: no preconditions; returns a null handle without a console.
    !unsafe { GetConsoleWindow() }.is_invalid()
}

pub(super) fn link_count(path: &Path) -> Option<u64> {
    let file = std::fs::File::open(path).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle belongs to `file`, which outlives the call; `info` is a valid output
    // location.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &raw mut info) }.ok()?;
    Some(u64::from(info.nNumberOfLinks))
}

/// Search state passed through `EnumWindows`.
struct Search {
    title: Vec<u16>,
    exe: String,
    found: Option<HWND>,
}

/// The full path of the executable of the process `pid`.
fn process_image_path(pid: u32) -> Option<String> {
    // SAFETY: plain query; the handle is closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = vec![0u16; 1024];
    let mut len = u32::try_from(buf.len()).unwrap_or(0);
    // SAFETY: `buf` provides `len` writable UTF-16 units; `len` receives the used length.
    let ok = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &raw mut len) };
    // SAFETY: `handle` was returned by OpenProcess and is closed exactly once.
    let _ = unsafe { CloseHandle(handle) };
    ok.ok()?;
    Some(String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]))
}

fn process_exe_name(pid: u32) -> Option<String> {
    let path = process_image_path(pid)?;
    Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned())
}

/// The full paths of the running executables named `names` (file names, compared ignoring case),
/// keyed by the lower-case name. Names that no running process has are missing.
pub(super) fn executable_paths(names: &[String]) -> std::collections::HashMap<String, String> {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let wanted: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let mut out = std::collections::HashMap::new();
    // SAFETY: a snapshot of the process list; the handle is closed below.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return out };
    let mut entry =
        PROCESSENTRY32W { dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(0), ..Default::default() };
    // SAFETY: `entry` is a valid PROCESSENTRY32W with its size set; the snapshot handle is valid.
    let mut more = unsafe { Process32FirstW(snapshot, &raw mut entry) }.is_ok();
    while more && out.len() < wanted.len() {
        let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
        if wanted.contains(&name)
            && !out.contains_key(&name)
            && let Some(path) = process_image_path(entry.th32ProcessID)
        {
            out.insert(name, path);
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &raw mut entry) }.is_ok();
    }
    // SAFETY: the snapshot handle was returned by CreateToolhelp32Snapshot and is closed once.
    let _ = unsafe { CloseHandle(snapshot) };
    out
}

unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `&mut Search` passed to EnumWindows by `activate_window`, which
    // outlives the enumeration.
    let search = unsafe { &mut *(data.0 as *mut Search) };
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is a valid output buffer for the duration of the call.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    let len = usize::try_from(len).unwrap_or(0);
    if buf[..len.min(buf.len())] != search.title[..] {
        return true.into();
    }
    let mut pid = 0u32;
    // SAFETY: `pid` is a valid output location.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    if pid == std::process::id() {
        return true.into();
    }
    match process_exe_name(pid) {
        Some(name) if name.eq_ignore_ascii_case(&search.exe) => {
            search.found = Some(hwnd);
            false.into()
        }
        _ => true.into(),
    }
}

pub(super) fn activate_window(title: &str, exe: &str) -> bool {
    let mut search = Search { title: title.encode_utf16().collect(), exe: exe.to_owned(), found: None };
    // SAFETY: the callback only accesses `search`, which outlives the call. EnumWindows reports
    // an error when the callback stops early, which is expected.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut search as isize)) };
    let Some(hwnd) = search.found else { return false };
    // SAFETY: `hwnd` was just enumerated; the calls fail harmlessly if it is gone by now.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    true
}
