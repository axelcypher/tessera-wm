//! Win32 helpers: console attachment, hard link counts, finding executables and their icons and
//! activating the window of a running instance.

use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use tessera_common::app_icon::IconImage;
use windows::Win32::Foundation::{CloseHandle, ERROR_NOT_FOUND, ERROR_SUCCESS, HANDLE, HWND, LPARAM};
use windows::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW, CredWriteW,
};
use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, FreeConsole, GetConsoleWindow};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_VALUE_TYPE, RRF_NOEXPAND,
    RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, MB_ICONERROR, MB_OK, MessageBoxW, SW_RESTORE,
    SetForegroundWindow, ShowWindow,
};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};

use super::PathMap;

/// Whether the generic credential `target` holds a value, by the rule of the tiles
/// ([`crate::credentials::presence`]: an empty value counts as missing). The value is in memory of
/// the system for a moment (`CredReadW` returns it); it is checked, then wiped and freed.
pub(super) fn credential_exists(target: &str) -> Result<bool, String> {
    let name: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: NUL-terminated target name; on success `credential` points to memory owned by the
    // system, freed with `CredFree` below.
    match unsafe { CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None, &raw mut credential) } {
        Ok(()) => {
            // SAFETY: `CredReadW` succeeded, so `credential` is valid until `CredFree`; the blob
            // has `CredentialBlobSize` bytes (or is null when empty), wiped before it is freed.
            unsafe {
                let c = &*credential;
                let blob = if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
                    &mut [][..]
                } else {
                    std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize)
                };
                let present = crate::credentials::presence(blob);
                for b in blob.iter_mut() {
                    std::ptr::write_volatile(b, 0);
                }
                CredFree(credential.cast_const().cast());
                present
            }
        }
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(false),
        Err(e) => Err(e.message()),
    }
}

/// Writes the generic credential `target` (persisted for this user on this computer) with the
/// user `latinum` and `value` as UTF-16LE, replacing an existing one.
pub(super) fn write_credential(target: &str, value: &crate::credentials::SecretValue) -> Result<(), String> {
    let mut name: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut user: Vec<u16> =
        tessera_config::credentials::CREDMAN_USER.encode_utf16().chain(std::iter::once(0)).collect();
    let mut blob = value.utf16le();
    let size = u32::try_from(blob.len()).map_err(|_| "the value is too long".to_owned())?;
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_mut_ptr()),
        CredentialBlobSize: size,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(user.as_mut_ptr()),
        ..CREDENTIALW::default()
    };
    // SAFETY: every pointer in `credential` points to a live, NUL-terminated buffer of this
    // function (the blob has `size` bytes); `CredWriteW` copies them and keeps no reference.
    let result = unsafe { CredWriteW(&raw const credential, 0) };
    blob.fill(0);
    std::hint::black_box(&blob);
    result.map_err(|e| e.message())
}

/// The bit mask of the drive letters in use (bit 0: `A:`), without touching the drives.
pub(super) fn logical_drives() -> u32 {
    // SAFETY: GetLogicalDrives takes no arguments and only reads the drive letters in use.
    unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() }
}

/// Shows the system's "Open" dialog (on the calling thread, which it blocks) for one existing
/// file of the kinds `extensions` (`label` names them). `Ok(None)` when cancelled.
pub(super) fn open_file_dialog(title: &str, label: &str, extensions: &[&str]) -> Result<Option<PathBuf>, String> {
    open_dialog(title, label, extensions, false).map(|paths| paths.into_iter().next())
}

/// [`open_file_dialog`] for one or more files (an empty list when cancelled).
pub(super) fn open_files_dialog(title: &str, label: &str, extensions: &[&str]) -> Result<Vec<PathBuf>, String> {
    open_dialog(title, label, extensions, true)
}

/// The "Open" dialog of [`open_file_dialog`]; with `multi`, several files can be chosen.
fn open_dialog(title: &str, label: &str, extensions: &[&str], multi: bool) -> Result<Vec<PathBuf>, String> {
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog,
        SIGDN_FILESYSPATH,
    };
    use windows::core::PCWSTR;

    // SAFETY: initializes COM (single-threaded apartment, as the dialog needs) for this thread;
    // balanced below when it succeeded.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
    let result = (|| -> windows::core::Result<Vec<PathBuf>> {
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
            let mut options = dialog.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM;
            if multi {
                options |= FOS_ALLOWMULTISELECT;
            }
            dialog.SetOptions(options)?;
            if let Err(e) = dialog.Show(None) {
                return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(Vec::new()) } else { Err(e) };
            }
            let items = dialog.GetResults()?;
            let mut paths = Vec::new();
            for i in 0..items.GetCount()? {
                let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                if let Ok(path) = name.to_string() {
                    paths.push(PathBuf::from(path));
                }
                CoTaskMemFree(Some(name.0.cast()));
            }
            Ok(paths)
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

/// The full paths of the running processes of the executables `names` (lower-case file names),
/// keyed by name: every process is looked at, so one that cannot be queried (a protected
/// process) does not hide another instance.
pub(super) fn running_paths(names: &[String]) -> PathMap {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut out = PathMap::new();
    // SAFETY: a snapshot of the process list; the handle is closed below.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return out };
    let mut entry =
        PROCESSENTRY32W { dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(0), ..Default::default() };
    // SAFETY: `entry` is a valid PROCESSENTRY32W with its size set; the snapshot handle is valid.
    let mut more = unsafe { Process32FirstW(snapshot, &raw mut entry) }.is_ok();
    while more {
        let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
        if names.contains(&name)
            && let Some(path) = process_image_path(entry.th32ProcessID)
        {
            add_path(&mut out, name, path);
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &raw mut entry) }.is_ok();
    }
    // SAFETY: the snapshot handle was returned by CreateToolhelp32Snapshot and is closed once.
    let _ = unsafe { CloseHandle(snapshot) };
    out
}

/// Adds `path` to the paths of `name` unless it is there already.
fn add_path(map: &mut PathMap, name: String, path: String) {
    let paths = map.entry(name).or_default();
    if !paths.iter().any(|p| p.eq_ignore_ascii_case(&path)) {
        paths.push(path);
    }
}

/// The icon of the file `path` (an executable, or an `.ico` file named by a shortcut), unless
/// it is missing or a shared host whose icon is not the app's.
pub(super) fn icon_of(path: &str, size: i32) -> Option<IconImage> {
    if tessera_common::app_icon::is_shared_host(path) || !Path::new(path).is_file() {
        return None;
    }
    tessera_common::app_icon::executable_icon(path, size).or_else(|| package_logo(path, size))
}

/// The logo of the packaged (Store) app whose executable is `path` (such executables often
/// have no icon of their own), from the manifest beside it.
fn package_logo(path: &str, size: i32) -> Option<IconImage> {
    let dir = Path::new(path).parent()?;
    let manifest = std::fs::read_to_string(dir.join("AppxManifest.xml")).ok()?;
    let exe = Path::new(path).file_name()?.to_string_lossy().into_owned();
    let logo = super::manifest_logo(&manifest, &exe)?;
    let logo_dir = dir.join(Path::new(&logo.replace('\\', "/")).parent()?);
    let files: Vec<String> =
        std::fs::read_dir(&logo_dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let px = u32::try_from(size).ok()?;
    let file = super::best_logo(&logo, &files, px)?;
    let image = image::open(logo_dir.join(file)).ok()?.to_rgba8();
    let image = image::imageops::resize(&image, px, px, image::imageops::FilterType::Triangle);
    let pixels: Vec<u8> = image
        .pixels()
        .flat_map(|p| {
            let [r, g, b, a] = p.0;
            let pre = |c: u8| u8::try_from(u16::from(c) * u16::from(a) / 255).unwrap_or(c);
            [pre(b), pre(g), pre(r), a]
        })
        .collect();
    pixels.chunks_exact(4).any(|p| p[3] != 0).then_some(IconImage { size: px, pixels })
}

const PACKAGES: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

/// The paths of the executables `names` in the folders of the user's packaged (Store) apps.
pub(super) fn package_paths(names: &[String]) -> PathMap {
    let mut out = PathMap::new();
    for package in reg_subkeys(HKEY_CURRENT_USER, PACKAGES) {
        let key = format!(r"{PACKAGES}\{package}");
        let Some(root) = reg_string(HKEY_CURRENT_USER, &key, Some("PackageRootFolder")) else { continue };
        for name in names {
            let path = Path::new(&root).join(name);
            if path.is_file() {
                add_path(&mut out, name.clone(), path.to_string_lossy().into_owned());
            }
        }
    }
    out
}

/// The string value `value` (the default value for `None`) of the registry key `sub` under
/// `root`; `REG_EXPAND_SZ` values are expanded.
fn reg_string(root: HKEY, sub: &str, value: Option<&str>) -> Option<String> {
    let sub = HSTRING::from(sub);
    let value = value.map(HSTRING::from);
    let value_ptr = value.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let mut buf = vec![0u16; 2048];
    let mut bytes = u32::try_from(buf.len() * 2).ok()?;
    let mut kind = REG_VALUE_TYPE::default();
    // SAFETY: `sub` and `value` are NUL terminated and outlive the call; `buf` provides `bytes`
    // writable bytes and `bytes` receives the length written. Nothing is expanded by the call.
    let err = unsafe {
        RegGetValueW(
            root,
            &sub,
            value_ptr,
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            Some(&raw mut kind),
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut bytes),
        )
    };
    if err != ERROR_SUCCESS {
        return None;
    }
    let len = (bytes as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..len]).trim_end_matches('\0').to_owned();
    Some(if kind == REG_EXPAND_SZ { super::expand_vars(&text, |n| std::env::var(n).ok()) } else { text })
}

/// The names of the sub keys of `sub` under `root`.
fn reg_subkeys(root: HKEY, sub: &str) -> Vec<String> {
    let mut key = HKEY::default();
    // SAFETY: `sub` is NUL terminated; `key` receives a handle that is closed below.
    if unsafe { RegOpenKeyExW(root, &HSTRING::from(sub), None, KEY_READ, &raw mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for index in 0u32.. {
        let mut name = [0u16; 256];
        let mut len = u32::try_from(name.len()).unwrap_or(0);
        // SAFETY: `name` provides `len` writable UTF-16 units; `len` receives the used length.
        let err =
            unsafe { RegEnumKeyExW(key, index, Some(PWSTR(name.as_mut_ptr())), &raw mut len, None, None, None, None) };
        if err != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&name[..(len as usize).min(name.len())]));
    }
    // SAFETY: `key` was opened above and is closed exactly once.
    let _ = unsafe { RegCloseKey(key) };
    out
}

const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";

/// The paths of the executables `names` registered under `App Paths` (for the user, then for
/// the machine): where installers record their programs for the "Run" dialog.
pub(super) fn registered_paths(names: &[String]) -> PathMap {
    let mut out = PathMap::new();
    for name in names {
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            if let Some(path) =
                reg_string(root, &format!(r"{APP_PATHS}\{name}"), None).as_deref().and_then(super::path_in)
                && super::file_name_lower(&path) == *name
            {
                add_path(&mut out, name.clone(), path);
            }
        }
    }
    out
}

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

/// The paths of the executables `names` among the installed programs: an entry's
/// `DisplayIcon` that is one of them, or one of them in an entry's `InstallLocation`.
pub(super) fn installed_paths(names: &[String]) -> PathMap {
    let mut out = PathMap::new();
    for (root, base) in
        [(HKEY_CURRENT_USER, UNINSTALL), (HKEY_LOCAL_MACHINE, UNINSTALL), (HKEY_LOCAL_MACHINE, UNINSTALL_32)]
    {
        for entry in reg_subkeys(root, base) {
            let key = format!(r"{base}\{entry}");
            if let Some(icon) = reg_string(root, &key, Some("DisplayIcon")).as_deref().and_then(super::path_in) {
                let name = super::file_name_lower(&icon);
                if names.contains(&name) {
                    add_path(&mut out, name, icon);
                }
            }
            if let Some(dir) = reg_string(root, &key, Some("InstallLocation")).as_deref().and_then(super::path_in) {
                for name in names {
                    let path = Path::new(&dir).join(name);
                    if path.is_file() {
                        add_path(&mut out, name.clone(), path.to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    out
}

/// The paths of the executables `names` that the shortcuts of the Start menu (the user's and
/// everyone's) start, read without changing them. A Squirrel launcher's shortcut
/// (`Update.exe --processStart App.exe`) counts for the app it starts: its newest `app-*`
/// version, then the shortcut's icon.
pub(super) fn start_menu_paths(names: &[String]) -> PathMap {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::{
        FOLDERID_CommonPrograms, FOLDERID_Programs, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    };

    let mut out = PathMap::new();
    let mut links = Vec::new();
    for folder in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
        // SAFETY: a known folder id; the returned string is freed below.
        let Ok(path) = (unsafe { SHGetKnownFolderPath(&raw const folder, KF_FLAG_DEFAULT, None) }) else { continue };
        // SAFETY: `path` is a NUL-terminated string from the shell.
        let dir = unsafe { path.to_string() }.ok();
        // SAFETY: allocated by SHGetKnownFolderPath with the COM allocator; freed once.
        unsafe { CoTaskMemFree(Some(path.0.cast())) };
        if let Some(dir) = dir {
            collect_links(Path::new(&dir), 0, &mut links);
        }
    }
    // SAFETY: initializes COM for this (background) thread; balanced below when it succeeded.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    for link in links {
        let Some(shortcut) = read_shortcut(&link) else { continue };
        let target = super::file_name_lower(&shortcut.target);
        if names.contains(&target) {
            add_path(&mut out, target, shortcut.target.clone());
        }
        if let Some(app) = super::process_start_arg(&shortcut.args).filter(|a| names.contains(a)) {
            for path in squirrel_paths(&shortcut.target, &app) {
                add_path(&mut out, app.clone(), path);
            }
            if !shortcut.icon.is_empty() {
                add_path(&mut out, app, shortcut.icon);
            }
        }
    }
    if initialized {
        // SAFETY: balances the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    out
}

/// The `.lnk` files under `dir`, at most a few folders deep.
fn collect_links(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() && depth < 4 {
            collect_links(&path, depth + 1, out);
        } else if kind.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            out.push(path);
        }
    }
}

/// What a shortcut starts.
struct Shortcut {
    target: String,
    args: String,
    icon: String,
}

/// Reads the shortcut `link` (COM must be initialized on this thread). The link is not
/// resolved, so a missing target is not searched for and the file is not written.
fn read_shortcut(link: &Path) -> Option<Shortcut> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::Interface;

    let text = |buf: &[u16]| {
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    };
    // SAFETY: the shell's in-process shortcut object, used on this thread only; every buffer
    // is passed with its length.
    unsafe {
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = shell_link.cast().ok()?;
        file.Load(&HSTRING::from(link.as_os_str()), STGM_READ).ok()?;
        let mut target = [0u16; 1024];
        shell_link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        let mut args = [0u16; 1024];
        let _ = shell_link.GetArguments(&mut args);
        let mut icon = [0u16; 1024];
        let mut index = 0i32;
        let _ = shell_link.GetIconLocation(&mut icon, &raw mut index);
        let target = text(&target);
        let icon = super::expand_vars(&text(&icon), |n| std::env::var(n).ok());
        (!target.is_empty()).then(|| Shortcut { target, args: text(&args), icon })
    }
}

/// The executable `app` in the version folders (`app-1.2.3`) beside the Squirrel launcher
/// `launcher`, newest first.
fn squirrel_paths(launcher: &str, app: &str) -> Vec<String> {
    let Some(dir) = Path::new(launcher).parent() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let folders: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("app-"))
        .collect();
    super::newest_first(folders)
        .into_iter()
        .map(|f| dir.join(f).join(app))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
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

/// The build number of Windows (`CurrentBuildNumber` in the registry; `GetVersionEx` reports
/// the version the program is manifested for).
pub(super) fn windows_build() -> Option<u32> {
    reg_string(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", Some("CurrentBuildNumber"))?
        .trim()
        .parse()
        .ok()
}

/// Gives the window `hwnd` the acrylic system backdrop (`DWMWA_SYSTEMBACKDROP_TYPE` =
/// `DWMSBT_TRANSIENTWINDOW`) and extends the frame over the whole client area, so that the
/// backdrop shows wherever egui paints translucent pixels. The error of the first call that
/// fails.
pub(super) fn apply_acrylic(hwnd: isize) -> Result<(), String> {
    use windows::Win32::Graphics::Dwm::{
        DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::Controls::MARGINS;
    let window = HWND(hwnd as *mut core::ffi::c_void);
    let kind = DWMSBT_TRANSIENTWINDOW;
    let size = u32::try_from(std::mem::size_of_val(&kind)).map_err(|e| e.to_string())?;
    // SAFETY: `window` is the live window of this process (eframe's), `kind` is a
    // DWM_SYSTEMBACKDROP_TYPE that outlives the call and `size` is its size.
    unsafe { DwmSetWindowAttribute(window, DWMWA_SYSTEMBACKDROP_TYPE, (&raw const kind).cast(), size) }
        .map_err(|e| format!("DwmSetWindowAttribute: {e}"))?;
    let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
    // SAFETY: as above; `margins` outlives the call.
    unsafe { DwmExtendFrameIntoClientArea(window, &raw const margins) }
        .map_err(|e| format!("DwmExtendFrameIntoClientArea: {e}"))
}
