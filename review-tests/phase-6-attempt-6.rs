//! Tests of the follow-up review of phase 6, attempt 6 (`docs/reviews/phase-6-attempt-6.md`):
//! the fixes of P6v5-N1 to N4 (commit `e7f59ab`) for the login entry shared by `tesserac
//! autostart` and the switch "Start Tessera when I sign in" of the settings application.
//!
//! The file uses the public API of `tessera-common` and `tessera-settings`; the Windows tests
//! also call `windows` (its COM and registry features are enabled through `tessera-common`):
//!
//! ```text
//! cp review-tests/phase-6-attempt-6.rs crates/settings/tests/review_p6a6.rs
//! cargo test -p tessera-settings --test review_p6a6 -- --nocapture
//! rm crates/settings/tests/review_p6a6.rs
//! ```
//!
//! On Windows some tests use the real system, but never the Run key and never a scheduled task
//! for writing:
//! * `ExpandEnvironmentStringsW` through `RegistryRunKey::expand` (no registry access);
//! * the Task Scheduler, read only (`find_elevated_task`);
//! * a private key `HKCU\Software\Tessera\Review6-<name>-<pid>`, deleted by a guard at the end
//!   (and `Software\Tessera` when the guard created it).
//!
//! `ok_*` tests check behaviour the review relies on and pass. `obs_*` tests pin down a
//! boundary of the behaviour that is not counted as a finding.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

use std::path::{Path, PathBuf};

use tessera_common::autostart::{
    self, MemoryRunKey, Mismatch, ScheduledTask, Status, Target, VALUE_NAME, expand_variables, same_path,
};
use tessera_settings::autostart::{Autostart, Request, State};

const EXE: &str = r"C:\Program Files\Tessera\tessera.exe";
const DEFAULT: &str = r"C:\Users\me\.config\tessera\tessera.toml";

fn target(exe: &str, config: Option<&str>) -> Target {
    Target { exe: PathBuf::from(exe), config: config.map(PathBuf::from), default_config: PathBuf::from(DEFAULT) }
}

/// P6v5-N1: the long UNC form is the same path as the short one, in any case and spelling of the
/// prefix, with any case of server and share, and with or without a trailing separator.
#[test]
fn ok_long_unc_forms_are_the_same_path() {
    let short = Path::new(r"\\server\share\Tools\tessera.exe");
    for same in [
        r"\\?\UNC\server\share\Tools\tessera.exe",
        r"\\?\unc\server\share\Tools\tessera.exe",
        r"\\?\Unc\SERVER\Share\tools\TESSERA.EXE",
        r"//?/UNC/server/share/Tools/tessera.exe",
        r"//?/unc\server/share\Tools/tessera.exe",
        r"\\?\UNC\server\share\Tools\tessera.exe\",
        r#""\\?\UNC\server\share\Tools\tessera.exe""#,
        r"  \\?\UNC\server\share\Tools\tessera.exe  ",
    ] {
        assert!(same_path(same, short), "{same}");
    }
    // Both in the long form, in different case.
    assert!(same_path(r"\\?\UNC\server\share\x", Path::new(r"\\?\unc\SERVER\SHARE\X\")));
    // The share root.
    assert!(same_path(r"\\?\UNC\server\share", Path::new(r"\\server\share\")));
    for other in [
        r"\\?\UNC\server\other\Tools\tessera.exe",
        r"\\?\UNC\other\share\Tools\tessera.exe",
        r"\\?\C:\server\share\Tools\tessera.exe",
        r"C:\UNC\server\share\Tools\tessera.exe",
        r"\\?\UNC\server\share\Tools\tessera.exe.bak",
    ] {
        assert!(!same_path(other, short), "{other}");
    }
    // A local folder named UNC is still a local folder.
    assert!(same_path(r"\\?\C:\UNC\x\tessera.exe", Path::new(r"C:\unc\X\tessera.exe")));
    assert!(!same_path(r"\\?\C:\UNC\x\tessera.exe", Path::new(r"\\x\tessera.exe")));
}

/// P6v5-N1 in the switch: an installation, its file and the default file on a share, all written
/// in the long form (mixed case, all spellings of the option): "On", nothing to fix.
#[test]
fn ok_long_unc_entries_read_as_on_in_the_switch() {
    let exe = r"\\server\share\Tessera\tessera.exe";
    let t = Target {
        exe: PathBuf::from(exe),
        config: Some(PathBuf::from(r"\\server\share\cfg dir\tessera.toml")),
        default_config: PathBuf::from(r"\\server\home\me\.config\tessera\tessera.toml"),
    };
    for line in [
        r#""\\?\UNC\server\share\Tessera\tessera.exe" --config "\\?\unc\SERVER\share\cfg dir\tessera.toml""#,
        r#""\\?\Unc\server\share\Tessera\TESSERA.exe" "--config=//?/UNC/server/share/cfg dir/tessera.toml""#,
        r#"\\?\UNC\server\share\Tessera\tessera.exe -c "\\?\UNC\server\share\cfg dir\tessera.toml""#,
    ] {
        let key = MemoryRunKey::with(VALUE_NAME, line);
        let a = Autostart::new(Box::new(key), t.clone());
        assert!(matches!(a.state(), State::On(_)), "{line}: {:?}", a.state());
    }
    // `--config` naming the default file in the long form is the default file, both ways.
    let key = MemoryRunKey::with(
        VALUE_NAME,
        r#""\\?\UNC\server\share\Tessera\tessera.exe" -c \\?\UNC\server\home\me\.config\tessera\tessera.toml"#,
    );
    let plain = Target { config: None, ..t.clone() };
    assert!(matches!(autostart::status(&key, &plain).unwrap(), Status::Enabled(_)));
    let long_default =
        Target { config: Some(PathBuf::from(r"\\?\UNC\server\home\me\.config\tessera\tessera.toml")), ..t.clone() }
            .without_default_config();
    assert_eq!(long_default.config, None, "the settings application leaves `--config` out");
    // Another share is still another file, and "Fix" rewrites it in the short form.
    let key =
        MemoryRunKey::with(VALUE_NAME, r#""\\?\UNC\server\share\Tessera\tessera.exe" -c \\?\UNC\server\x\t.toml"#);
    let mut a = Autostart::new(Box::new(key.clone()), t);
    assert!(
        matches!(a.state(), State::Different { mismatches, .. } if mismatches == &[Mismatch::Config(Some(r"\\?\UNC\server\x\t.toml".into()))]),
        "{:?}",
        a.state()
    );
    assert!(a.apply(Request::Fix).ok);
    assert_eq!(
        key.value(VALUE_NAME).as_deref(),
        Some(r#""\\server\share\Tessera\tessera.exe" --config "\\server\share\cfg dir\tessera.toml""#)
    );
}

/// Boundary (not a finding): the Win32 device namespace `\\.\` is not the long path prefix and is
/// not normalised; such entries read as "another program" (nobody writes them into a Run key).
#[test]
fn obs_device_namespace_paths_are_not_normalised() {
    assert!(!same_path(r"\\.\UNC\server\share\x\tessera.exe", Path::new(r"\\server\share\x\tessera.exe")));
    assert!(!same_path(r"\\.\C:\x\tessera.exe", Path::new(r"C:\x\tessera.exe")));
}

/// P6v5-N2: the rules for "starts Tessera elevated at sign-in", beyond the cases of the commit.
#[test]
fn ok_elevated_task_rules() {
    let documented = ScheduledTask {
        path: r"\Tessera".into(),
        enabled: true,
        highest: true,
        at_logon: true,
        programs: vec![r#""C:\Program Files\Tessera\tessera.exe""#.into()],
    };
    for programs in [
        vec![r"tessera.exe".to_owned()],
        vec![r"C:/Tools/Tessera.EXE".to_owned()],
        vec![r#""%LOCALAPPDATA%\Programs\Tessera\tessera.exe""#.to_owned()],
        vec![r"\\server\share\Tessera\tessera.exe".to_owned()],
    ] {
        let t = ScheduledTask { path: r"\WM".into(), programs, ..documented.clone() };
        assert!(t.starts_tessera_elevated(), "{t:?}");
    }
    let lower = ScheduledTask { path: r"\tessera".into(), programs: Vec::new(), ..documented.clone() };
    assert!(lower.starts_tessera_elevated(), "the name is compared without case");
    for not in [
        ScheduledTask { path: r"\WM".into(), programs: vec![r"C:\x\tessera.exe.bak".into()], ..documented.clone() },
        ScheduledTask { path: r"\WM".into(), programs: vec![r"C:\tessera.exe\start.cmd".into()], ..documented.clone() },
        ScheduledTask { path: r"\Tessera Updater".into(), programs: Vec::new(), ..documented.clone() },
        ScheduledTask::default(),
    ] {
        assert!(!not.starts_tessera_elevated(), "{not:?}");
    }
    // The advice of the switch: off, on, and gone again.
    let key = MemoryRunKey::default();
    let mut a = Autostart::new(Box::new(key.clone()), target(EXE, None));
    a.set_elevated_task(Some(r"\Tessera".into()));
    assert!(a.task_text().is_some_and(|t| t.ends_with("Leave this switch off.")));
    assert!(a.apply(Request::Enable).ok);
    assert!(a.task_text().is_some_and(|t| t.contains("turn this switch off")));
    assert!(a.apply(Request::Disable).ok);
    assert!(a.task_text().is_some_and(|t| t.ends_with("Leave this switch off.")));
}

/// P6v5-N3, model: `expand_variables` (used by `MemoryRunKey`) keeps the order of the scan; the
/// value of a variable is not expanded again.
#[test]
fn ok_expand_model_does_not_expand_values_again() {
    let env = |name: &str| match name.to_ascii_lowercase().as_str() {
        "a" => Some("%b%".to_owned()),
        "b" => Some("B".to_owned()),
        "e" => Some(String::new()),
        _ => None,
    };
    for (text, expanded) in [
        ("%a%", "%b%"),
        ("%a%%b%", "%b%B"),
        ("%e%x", "x"),
        ("x%e%%e%y", "xy"),
        ("%nope%e%", "%nope"),
        ("%%e%%", "%%"),
        ("%%a%", "%%b%"),
    ] {
        assert_eq!(expand_variables(text, env), expanded, "{text}");
    }
}

/// A small deterministic generator (no extra dependency).
#[cfg(windows)]
struct Rng(u64);

#[cfg(windows)]
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap()
    }
}

/// P6v5-N3, model against Windows: 30 000 random texts of `%`, names of defined and undefined
/// variables (also in other case, with an empty value, with `%` in the value, non-ASCII) and
/// other characters are expanded by `expand_variables` exactly like `ExpandEnvironmentStringsW`.
#[cfg(windows)]
#[test]
fn ok_expand_model_matches_windows_on_random_text() {
    use tessera_common::autostart::{RegistryRunKey, RunKey};

    // SAFETY: on Windows the process environment is guarded by the PEB lock and the lock of the
    // standard library; no other test of this file reads these names.
    unsafe {
        std::env::set_var("TESSERA_REVIEW6_PCT", "%PATH%x%");
        std::env::set_var("TESSERA_REVIEW6_EMPTY", "");
        std::env::set_var("TÄSSERA_REVIEW6_Ü", "ä🎉");
    }
    let windows = RegistryRunKey::run();
    let tokens = [
        "%",
        "%",
        "%",
        "%%",
        "SystemRoot",
        "systemROOT",
        "TESSERA_REVIEW6_PCT",
        "tessera_review6_empty",
        "TÄSSERA_REVIEW6_Ü",
        "tässera_review6_ü",
        "NOPE_REVIEW6",
        "ProgramFiles(x86)",
        "a",
        " ",
        "\\",
        "\"",
        "=",
        "ä",
        "🎉",
        "x",
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let env = |name: &str| std::env::var(name).ok();
    for case in 0..30_000 {
        let len = 1 + rng.below(12);
        let text: String = (0..len).map(|_| tokens[rng.below(tokens.len())]).collect();
        let model = expand_variables(&text, env);
        let real = windows.expand(&text);
        assert_eq!(model, real, "case {case}: {text:?}");
    }
    // SAFETY: as above.
    unsafe {
        std::env::remove_var("TESSERA_REVIEW6_PCT");
        std::env::remove_var("TESSERA_REVIEW6_EMPTY");
        std::env::remove_var("TÄSSERA_REVIEW6_Ü");
    }
}

/// A private registry key used like the Run key; dropping it deletes it (also after a failed
/// assertion), and `Software\Tessera` when this guard created it.
#[cfg(windows)]
struct PrivateKey {
    key: tessera_common::autostart::RegistryRunKey,
    parent_existed: bool,
}

#[cfg(windows)]
impl PrivateKey {
    const PARENT: &str = r"Software\Tessera";

    fn new(name: &str) -> Self {
        let parent_existed = Self::exists(Self::PARENT);
        let subkey = format!(r"{}\Review6-{name}-{}", Self::PARENT, std::process::id());
        Self::delete(&subkey);
        Self { key: tessera_common::autostart::RegistryRunKey::at(subkey), parent_existed }
    }

    fn exists(subkey: &str) -> bool {
        use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW};
        let mut key = HKEY::default();
        // SAFETY: the string outlives the call; an opened key is closed at once.
        let rc = unsafe {
            RegOpenKeyExW(HKEY_CURRENT_USER, &windows::core::HSTRING::from(subkey), None, KEY_READ, &raw mut key)
        };
        if rc.is_ok() {
            // SAFETY: opened above, not used afterwards.
            let _ = unsafe { RegCloseKey(key) };
        }
        rc.is_ok()
    }

    fn delete(subkey: &str) {
        // SAFETY: the string outlives the call; RegDeleteKeyW refuses keys with subkeys.
        let _ = unsafe {
            windows::Win32::System::Registry::RegDeleteKeyW(
                windows::Win32::System::Registry::HKEY_CURRENT_USER,
                &windows::core::HSTRING::from(subkey),
            )
        };
    }
}

#[cfg(windows)]
impl Drop for PrivateKey {
    fn drop(&mut self) {
        Self::delete(self.key.subkey());
        if !self.parent_existed {
            Self::delete(Self::PARENT);
        }
    }
}

/// P6v5-N3 against the registry (a private key): paths that Windows would change are refused
/// and nothing is written; `%` that Windows leaves alone is written and read back as "On", also
/// when a `%` of the program pairs with one of the configuration file, and in a value longer
/// than the first read buffer that contains a variable.
#[cfg(windows)]
#[test]
fn ok_enable_in_a_private_key_refuses_what_windows_would_change() {
    use tessera_common::autostart::{RunKey, disable, enable, read, status};

    let guard = PrivateKey::new("enable");
    let key = &guard.key;
    assert!(key.subkey().starts_with(r"Software\Tessera\Review6-"));
    let root = std::env::var("SystemRoot").unwrap();

    for (exe, config, named) in [
        (EXE, Some(r"C:\%SystemRoot%\t.toml"), "%SystemRoot%"),
        (EXE, Some(r"C:\%systemroot%\t.toml"), "%systemroot%"),
        (EXE, Some(r"C:\x%y_REVIEW6%SystemRoot%\t.toml"), "%SystemRoot%"),
        (r"C:\%SystemRoot%\tessera.exe", None, "%SystemRoot%"),
    ] {
        let e = enable(key, &target(exe, config)).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "{exe} {config:?}");
        assert!(e.to_string().contains(named), "{e}");
        assert_eq!(key.get(VALUE_NAME).unwrap(), None, "nothing is written");
    }

    for (exe, config) in [
        (EXE, Some(r"C:\100% sure\t.toml")),
        (EXE, Some(r"C:\%NOPE_REVIEW6%\t.toml")),
        (EXE, Some(r"C:\%%\t.toml")),
        (EXE, Some(r"C:\a%b_REVIEW6%c\t.toml")),
        (r"C:\Tools 50%\tessera.exe", Some(r"D:\x%\t.toml")),
    ] {
        let t = target(exe, config);
        let line = enable(key, &t).unwrap();
        assert_eq!(key.get(VALUE_NAME).unwrap().as_deref(), Some(line.as_str()));
        assert!(matches!(status(key, &t).unwrap(), Status::Enabled(_)), "{line}");
    }

    // Longer than the first buffer of 1024 characters, with a variable: read as stored (the
    // retry uses the size of the unexpanded value) and compared expanded.
    let long_dir = "d".repeat(3000);
    let stored = format!(r#""%SystemRoot%\{long_dir}\tessera.exe" --config "%SystemRoot%\{long_dir}\t.toml""#);
    key.set(VALUE_NAME, &stored).unwrap();
    let entry = read(key).unwrap().unwrap();
    assert_eq!(entry.command_line, stored);
    let t = Target {
        exe: PathBuf::from(format!(r"{root}\{long_dir}\tessera.exe")),
        config: Some(PathBuf::from(format!(r"{root}\{long_dir}\t.toml"))),
        default_config: PathBuf::from(DEFAULT),
    };
    assert!(matches!(status(key, &t).unwrap(), Status::Enabled(_)));
    disable(key).unwrap();
    assert_eq!(key.get(VALUE_NAME).unwrap(), None);
}

/// Initialises COM on this thread with `model` and returns the HRESULT.
#[cfg(windows)]
fn co_init(model: windows::Win32::System::Com::COINIT) -> windows::core::HRESULT {
    // SAFETY: no reserved pointer; every success is balanced by `co_uninit` in the test.
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, model) }
}

#[cfg(windows)]
fn co_uninit() {
    // SAFETY: balances a successful `co_init` of this thread.
    unsafe { windows::Win32::System::Com::CoUninitialize() };
}

/// P6v5-N2 on the real Task Scheduler (read only): the search works on a fresh thread, on a thread
/// in a single threaded apartment (as a UI or dialog thread might be) and in the multithreaded
/// apartment, leaves the apartment of the caller as it was, and takes well below a second.
#[cfg(windows)]
#[test]
fn ok_elevated_task_search_keeps_com_of_the_thread() {
    use std::time::{Duration, Instant};

    use tessera_common::autostart::find_elevated_task;
    use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};

    // A fresh thread: the search initialises COM itself and leaves the thread uninitialised
    // (an STA can be entered afterwards).
    std::thread::spawn(|| {
        let mut times = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let found = find_elevated_task();
            times.push(start.elapsed());
            assert!(found.is_ok(), "{found:?}");
            eprintln!("elevated task: {:?}", found.ok().flatten().map(|t| t.path));
        }
        eprintln!("find_elevated_task: {times:?}");
        assert!(times.iter().all(|t| *t < Duration::from_secs(1)), "{times:?}");
        assert_eq!(co_init(COINIT_APARTMENTTHREADED), S_OK, "the search left COM initialised");
        co_uninit();
    })
    .join()
    .unwrap();

    // A thread in a single threaded apartment: RPC_E_CHANGED_MODE is accepted; the apartment stays.
    std::thread::spawn(|| {
        assert_eq!(co_init(COINIT_APARTMENTTHREADED), S_OK);
        assert!(find_elevated_task().is_ok());
        assert_eq!(co_init(COINIT_APARTMENTTHREADED), S_FALSE, "still a single threaded apartment");
        assert_eq!(co_init(COINIT_MULTITHREADED), RPC_E_CHANGED_MODE);
        co_uninit();
        co_uninit();
    })
    .join()
    .unwrap();

    // A thread in the multithreaded apartment: its own initialisation is kept.
    std::thread::spawn(|| {
        assert_eq!(co_init(COINIT_MULTITHREADED), S_OK);
        assert!(find_elevated_task().is_ok());
        assert_eq!(co_init(COINIT_MULTITHREADED), S_FALSE, "still in the multithreaded apartment");
        co_uninit();
        co_uninit();
    })
    .join()
    .unwrap();
}
