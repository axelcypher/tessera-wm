//! Review of phase 2, attempt 3 (`docs/reviews/phase-2-attempt-3.md`): confirmation and
//! robustness tests of the reviewer.
//!
//! * `review3_finding_*` tests **fail** while the finding they confirm is open.
//! * The other `review3_*` tests are regression and robustness checks that pass.
//! * `review3_inner_*` tests are `#[ignore]`d helpers that the outer tests run in a child process
//!   (with another user id or with environment variables that must not leak into this process).
//!
//! The file is not part of the workspace. To run it, add temporarily to `crates/cli/Cargo.toml`:
//!
//! ```toml
//! [[test]]
//! name = "review_p2v3"
//! path = "../../review-tests/phase-2-attempt-3.rs"
//!
//! [dev-dependencies]
//! tessera-daemon = { path = "../daemon" }
//! toml.workspace = true
//! tokio.workspace = true
//! proptest.workspace = true
//! ```
//!
//! and run `cargo test -p tessera-cli --test review_p2v3` (the performance test with
//! `--release -- --ignored review3_perf --nocapture`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use tessera_config::hotkey::{BindingAction, FocusedApp};
use tessera_config::migrate::{MigrationInput, MigrationReport, ReportLevel, migrate};
use tessera_config::{
    Config, Hotkey, LoadOptions, LoadedConfig, Severity, Sources, load_from_with, load_from_with_fallback,
    locked_setting_for, validate,
};
use tessera_core::rules::RuleAction;
use tessera_core::{Command, Effect, Layout, MonitorInfo, Point, Rect, WindowId, WindowInfo, WmSettings};
use tessera_daemon::hotkeys::KeyBinding;
use tessera_daemon::manager::{Manager, Options, load_config};
use tessera_daemon::msg::Msg;
use tessera_daemon::platform::{Companion, Platform, TrayStatus};

// ------------------------------------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------------------------------------

/// A fresh directory below the temp directory (mode 0755 on Unix).
fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-rv3-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    set_mode(&dir, 0o755);
    dir
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn cmd(text: &str) -> Command {
    Command::parse(text).unwrap_or_else(|e| panic!("{text}: {}", e.message))
}

fn unverified(sources: &Sources) -> Result<LoadedConfig, tessera_config::ConfigError> {
    load_from_with(sources, &LoadOptions::unverified())
}

fn policy_sources(dir: &Path, user: &str, policy: &str) -> Sources {
    let user_path = dir.join("tessera.toml");
    let policy_path = dir.join("policy.toml");
    std::fs::write(&user_path, user).unwrap();
    std::fs::write(&policy_path, policy).unwrap();
    Sources { machine_defaults: None, user: user_path, policy: Some(policy_path) }
}

/// Number of property test cases: `REVIEW3_CASES` or the given default.
fn cases(default: u32) -> u32 {
    std::env::var("REVIEW3_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn whkd(text: &str) -> (Config, MigrationReport) {
    migrate(&MigrationInput { whkdrc: Some(text.into()), ..MigrationInput::default() })
}

/// Runs one `#[ignore]`d test of this binary in a child process and returns whether it passed
/// and its output. `wrap` puts a program in front (e.g. `setpriv` to change the user).
fn run_inner(name: &str, envs: &[(&str, &Path)], wrap: &[&str]) -> (bool, String) {
    let exe = std::env::current_exe().unwrap();
    let mut process = match wrap.split_first() {
        Some((program, args)) => {
            let mut p = Process::new(program);
            p.args(args).arg(&exe);
            p
        }
        None => Process::new(&exe),
    };
    process.args(["--exact", name, "--ignored", "--nocapture", "--test-threads=1"]);
    for (key, value) in envs {
        process.env(key, value);
    }
    let out = process.output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success() && text.contains("1 passed"), text)
}

/// A desktop with one monitor and no windows (enough to observe workspaces and locks).
struct EmptyDesktop;

impl Platform for EmptyDesktop {
    fn now_ms(&self) -> u64 {
        0
    }
    fn window_info(&mut self, _window: WindowId) -> Option<WindowInfo> {
        None
    }
    fn is_window(&mut self, _window: WindowId) -> bool {
        false
    }
    fn is_maximized(&mut self, _window: WindowId) -> bool {
        false
    }
    fn top_level_windows(&mut self) -> Vec<WindowId> {
        Vec::new()
    }
    fn foreground_window(&mut self) -> Option<WindowId> {
        None
    }
    fn monitors(&mut self) -> Vec<MonitorInfo> {
        vec![MonitorInfo {
            id: "MON0".into(),
            name: "Monitor".into(),
            serial: String::new(),
            rect: Rect::new(0, 0, 1920, 1080),
            work_area: Rect::new(0, 0, 1920, 1040),
            dpi: 96,
            primary: true,
        }]
    }
    fn cursor_position(&mut self) -> Point {
        Point::default()
    }
    fn elevated(&self) -> bool {
        false
    }
    fn configure(&mut self, _settings: &WmSettings) {}
    fn apply(&mut self, _effect: &Effect) {}
    fn set_hotkeys(&mut self, _hotkeys: Vec<KeyBinding>) {}
    fn pass_through(&mut self, _key: Hotkey) {}
    fn set_focus_follows_mouse(&mut self, _enabled: bool) {}
    fn set_watched_processes(&mut self, _pids: Vec<u32>) {}
    fn set_tray_status(&mut self, _status: &TrayStatus) {}
    fn notify(&mut self, _title: &str, _body: &str) {}
    fn exec(&mut self, _command_line: &str) -> io::Result<()> {
        Ok(())
    }
    fn open_path(&mut self, _path: &Path) {}
    fn spawn_companion(&mut self, _name: &str, _args: &[String]) -> io::Result<Box<dyn Companion>> {
        Err(io::Error::other("no companions in this test"))
    }
    fn quit(&mut self) {}
}

fn options(dir: &Path, config: Option<PathBuf>) -> Options {
    Options {
        config_path: config,
        session_file: dir.join("session.json"),
        recovery_file: dir.join("recovery.json"),
        quicksave_file: dir.join("quicksave.json"),
        restore_session: false,
        companions: false,
        hidden_mirror: std::sync::Arc::default(),
        stop: tessera_daemon::msg::StopSignal::default(),
    }
}

fn manager(dir: &Path, loaded: LoadedConfig) -> Manager<EmptyDesktop> {
    let (tx, _) = tokio::sync::broadcast::channel(4);
    let config = Some(loaded.path.clone());
    let mut m = Manager::new(EmptyDesktop, loaded, options(dir, config), tx, None).unwrap();
    m.start();
    m
}

// ------------------------------------------------------------------------------------------------
// M1 (new): per-workspace values in the user file bypass locked global values
// ------------------------------------------------------------------------------------------------

/// The policy locks the global layout and paddings. The runtime commands that set the same
/// values per workspace are refused (`policy.rs` counts them for `layout.*`), but the user file
/// sets them per workspace without any error or warning, and the window manager uses them.
#[test]
fn review3_finding_workspace_values_in_the_user_file_bypass_global_locks() {
    let dir = tmp("ws-bypass");
    let sources = policy_sources(
        &dir,
        "[[monitors]]\n[[monitors.workspaces]]\nname = \"1\"\nlayout = \"rows\"\ncontainer_padding = 40\nworkspace_padding = 33\n",
        "[layout]\ndefault = \"columns\"\ncontainer_padding = 0\nworkspace_padding = 0\n",
    );
    let loaded = unverified(&sources).unwrap();
    let runtime = loaded.runtime_locked_keys();
    // The runtime equivalents are refused ...
    for text in ["container-padding 0 0 40", "workspace-padding 0 0 33", "workspace-layout 0 0 rows"] {
        assert!(locked_setting_for(&cmd(text), &runtime).is_some(), "{text} is refused");
    }
    // ... and the window manager runs with exactly these values from the file.
    let m = manager(&dir, loaded.clone());
    let layout = m.wm().snapshot().monitors[0].workspaces[0].layout.clone();
    let _ = std::fs::remove_dir_all(&dir);
    let ws = &loaded.config.monitors[0].workspaces[0];
    let bypassed = ws.layout.is_some() || ws.container_padding.is_some() || ws.workspace_padding.is_some();
    assert!(
        !bypassed && layout == Layout::Columns,
        "the policy locks layout.default = columns and the paddings = 0, yet workspace 1 runs with layout \
         {layout:?} and the user's paddings {:?}/{:?}; locked keys {:?}; no warning: {:?}",
        ws.container_padding,
        ws.workspace_padding,
        loaded.locked_keys,
        loaded.warnings
    );
}

/// The same for `general.default_workspaces`: `new-workspace`/`workspace-name` are refused, but
/// `[[monitors]]` in the user file replaces the workspaces the policy prescribes.
#[test]
fn review3_finding_monitors_in_the_user_file_bypass_locked_default_workspaces() {
    let dir = tmp("ws-names");
    let sources = policy_sources(
        &dir,
        "[[monitors]]\nworkspaces = [{ name = \"mine\" }]\n",
        "[general]\ndefault_workspaces = [\"corp-1\", \"corp-2\"]\n",
    );
    let loaded = unverified(&sources).unwrap();
    assert!(locked_setting_for(&cmd("workspace-name 0 0 mine"), &loaded.runtime_locked_keys()).is_some());
    let m = manager(&dir, loaded);
    let names: Vec<String> = m.wm().snapshot().monitors[0].workspaces.iter().map(|w| w.name.clone()).collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(names, vec!["corp-1", "corp-2"], "the policy's workspaces are replaced by the user's");
}

// ------------------------------------------------------------------------------------------------
// M2 (new): a protected policy that the user cannot read is ignored (fail open)
// ------------------------------------------------------------------------------------------------

/// `docs/configuration.md` ("When a file cannot be applied"): a protected policy that is
/// *unreadable* fails closed. The trust check, however, needs to read the permissions first
/// (Windows: `GetNamedSecurityInfoW` needs `READ_CONTROL`; Unix: `stat` needs search permission
/// on the directory). When it cannot, the file counts as "not protected" and is ignored, so a
/// policy that the administrator made readable for administrators only does not apply to users.
///
/// Demonstrated on Linux: the machine directory is owned by root with mode 0700 (protected,
/// nobody else can even look into it); the loader runs as `nobody`.
#[cfg(unix)]
#[test]
fn review3_finding_unreadable_protected_policy_fails_open() {
    // SAFETY: getuid has no preconditions.
    if unsafe { getuid() } != 0 || !Path::new("/usr/bin/setpriv").exists() {
        eprintln!("skipped: needs root and setpriv to create root-owned files and drop privileges");
        return;
    }
    let base = tmp("unreadable");
    let machine = base.join("machine");
    std::fs::create_dir_all(&machine).unwrap();
    std::fs::write(machine.join("policy.toml"), "[general]\nfocus_follows_mouse = false\n").unwrap();
    set_mode(&machine.join("policy.toml"), 0o600);
    set_mode(&machine, 0o700);
    std::fs::write(base.join("tessera.toml"), "[general]\nfocus_follows_mouse = true\n").unwrap();
    set_mode(&base.join("tessera.toml"), 0o644);
    let (passed, output) = run_inner(
        "review3_inner_unreadable_policy",
        &[("REVIEW3_DIR", &base)],
        &["/usr/bin/setpriv", "--reuid=65534", "--regid=65534", "--clear-groups"],
    );
    let _ = std::fs::remove_dir_all(&base);
    assert!(passed, "inner test (run as nobody):\n{output}");
}

#[cfg(unix)]
unsafe extern "C" {
    fn getuid() -> u32;
}

/// Same setup: a machine directory that the user cannot look into also switches off the hot
/// reload of the **user** file — `watch_files` fails as a whole when one directory cannot be
/// watched, and the daemon then disables watching ("hot reload is disabled").
#[cfg(unix)]
#[test]
fn review3_finding_unreadable_machine_directory_disables_hot_reload_of_the_user_file() {
    // SAFETY: getuid has no preconditions.
    if unsafe { getuid() } != 0 || !Path::new("/usr/bin/setpriv").exists() {
        eprintln!("skipped: needs root and setpriv");
        return;
    }
    let base = tmp("unwatchable");
    let machine = base.join("machine");
    std::fs::create_dir_all(&machine).unwrap();
    set_mode(&machine, 0o700);
    std::fs::write(base.join("tessera.toml"), "").unwrap();
    set_mode(&base.join("tessera.toml"), 0o644);
    let (passed, output) = run_inner(
        "review3_inner_unwatchable_machine_dir",
        &[("REVIEW3_DIR", &base)],
        &["/usr/bin/setpriv", "--reuid=65534", "--regid=65534", "--clear-groups"],
    );
    let _ = std::fs::remove_dir_all(&base);
    assert!(passed, "inner test (run as nobody):\n{output}");
}

#[test]
#[ignore = "helper of review3_finding_unreadable_machine_directory_disables_hot_reload_of_the_user_file"]
fn review3_inner_unwatchable_machine_dir() {
    let base = PathBuf::from(std::env::var_os("REVIEW3_DIR").unwrap());
    let files = [base.join("tessera.toml"), base.join("machine").join("policy.toml")];
    let watcher = tessera_config::watch::watch_files(&files, || {});
    println!("watch_files: {:?}", watcher.as_ref().err());
    assert!(watcher.is_ok(), "the user file is not watched either");
}

#[test]
#[ignore = "helper of review3_finding_unreadable_protected_policy_fails_open"]
fn review3_inner_unreadable_policy() {
    let base = PathBuf::from(std::env::var_os("REVIEW3_DIR").unwrap());
    let sources = Sources {
        machine_defaults: None,
        user: base.join("tessera.toml"),
        policy: Some(base.join("machine").join("policy.toml")),
    };
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::default());
    println!("error: {error:?}");
    println!("locked: {:?}", loaded.locked_keys);
    println!("warnings: {:?}", loaded.warnings.iter().map(ToString::to_string).collect::<Vec<_>>());
    println!("focus_follows_mouse: {}", loaded.config.general.focus_follows_mouse);
    assert!(
        error.is_some() && !loaded.config.general.focus_follows_mouse && !loaded.locked_keys.is_empty(),
        "an existing, protected but unreadable policy must fail closed; instead it was ignored as \
         'not protected' and the user's value applies"
    );
}

// ------------------------------------------------------------------------------------------------
// N1 (new): hot reload is strict — a policy deployed at runtime that cannot be applied is not
// enforced until a restart, and a conflicting policy drops the whole user file at the next start
// ------------------------------------------------------------------------------------------------

/// Runs in a child process: `TESSERA_MACHINE_HOME` (debug builds) relocates the machine files.
#[test]
fn review3_finding_hot_reload_does_not_fail_closed() {
    let base = tmp("reload");
    std::fs::create_dir_all(base.join("machine")).unwrap();
    let (passed, output) = run_inner(
        "review3_inner_hot_reload",
        &[("REVIEW3_DIR", &base), ("TESSERA_MACHINE_HOME", &base.join("machine"))],
        &[],
    );
    let _ = std::fs::remove_dir_all(&base);
    assert!(passed, "inner test:\n{output}");
}

#[test]
#[ignore = "helper of review3_finding_hot_reload_does_not_fail_closed"]
fn review3_inner_hot_reload() {
    let base = PathBuf::from(std::env::var_os("REVIEW3_DIR").unwrap());
    let user = base.join("tessera.toml");
    let policy = base.join("machine").join("policy.toml");
    std::fs::write(&user, "[general]\nresize_delta = 42\n").unwrap();
    let (loaded, error) = load_config(Some(&user));
    assert!(error.is_none() && loaded.locked_keys.is_empty());
    let mut m = manager(&base, loaded);

    // The administrator deploys a policy with a typo while the user is logged on.
    std::fs::write(&policy, "[general]\nfocus_follows_mouse = \"no\"\n").unwrap();
    m.handle(Msg::ConfigChanged);
    let (restart, _) = load_config(Some(&user));
    assert_eq!(restart.locked_keys, vec!["general.focus_follows_mouse"], "a restart fails closed");
    let runtime = m.run_command(&cmd("focus-follows-mouse enable"));
    println!("after the hot reload: {runtime:?}");
    assert!(
        runtime.is_err(),
        "after the reload the setting the broken policy names is not locked (fail open until the next start)"
    );
}

/// The policy binds `alt+r`, the user's mode is entered with `alt+r` (as in the default
/// template). Each file is valid, together they are not. At the start the **whole** user file is
/// left out (docs: "the user file applies to everything else").
#[test]
fn review3_finding_a_conflicting_policy_drops_the_whole_user_file() {
    let dir = tmp("conflict");
    let sources = policy_sources(
        &dir,
        "[general]\nresize_delta = 42\n[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n\
         [hotkeys.modes.resize]\nenter = \"alt+r\"\n[hotkeys.modes.resize.bindings]\nh = \"resize-axis horizontal decrease\"\n",
        "[hotkeys.bindings]\n\"alt+r\" = \"retile\"\n",
    );
    assert!(unverified(&sources).is_err(), "strict loading (and therefore every hot reload) fails");
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    println!("{}", error.clone().unwrap_or_default());
    assert_eq!(
        loaded.config.general.resize_delta,
        42,
        "one conflicting key combination leaves out the whole user file (resize_delta, all hotkeys, rules, bar)"
    );
}

// ------------------------------------------------------------------------------------------------
// N2 (new): time of check / time of use of machine files
// ------------------------------------------------------------------------------------------------

/// The trust check and the read open the path separately. A directory link that is switched
/// between a protected and an unprotected directory makes Tessera apply a file it never checked.
/// (On Windows the same needs a junction `C:\ProgramData\Tessera`, which any user can create while
/// the directory does not exist, i.e. without the MSI.)
#[cfg(unix)]
#[test]
fn review3_finding_machine_file_is_read_from_another_place_than_checked() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    // SAFETY: getuid has no preconditions.
    if unsafe { getuid() } != 0 {
        eprintln!("skipped: needs root (the trusted directory must be owned by root)");
        return;
    }
    let base = tmp("toctou");
    let trusted = base.join("trusted");
    let evil = base.join("evil");
    std::fs::create_dir_all(&trusted).unwrap();
    std::fs::create_dir_all(&evil).unwrap();
    std::fs::write(trusted.join("policy.toml"), "[general]\nresize_delta = 11\n").unwrap();
    set_mode(&trusted.join("policy.toml"), 0o644);
    std::fs::write(evil.join("policy.toml"), "[general]\nresize_delta = 99\n").unwrap();
    set_mode(&evil, 0o777);
    set_mode(&evil.join("policy.toml"), 0o666);
    let link = base.join("machine");
    std::os::unix::fs::symlink(&trusted, &link).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let flipper = {
        let (stop, base, trusted, evil, link) = (Arc::clone(&stop), base.clone(), trusted, evil, link.clone());
        std::thread::spawn(move || {
            let mut i = 0u64;
            while !stop.load(Ordering::Relaxed) {
                let target = if i % 2 == 0 { &evil } else { &trusted };
                let tmp_link = base.join(format!("link-{i}"));
                let _ = std::os::unix::fs::symlink(target, &tmp_link);
                let _ = std::fs::rename(&tmp_link, &link);
                i += 1;
            }
        })
    };
    let sources = Sources { machine_defaults: None, user: base.join("none.toml"), policy: Some(link.join("policy.toml")) };
    let (mut applied_unchecked, mut rounds) = (0, 0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && applied_unchecked == 0 {
        rounds += 1;
        if let Ok(loaded) = load_from_with(&sources, &LoadOptions::default())
            && loaded.config.general.resize_delta == 99
        {
            applied_unchecked += 1;
        }
    }
    stop.store(true, Ordering::Relaxed);
    flipper.join().unwrap();
    let _ = std::fs::remove_dir_all(&base);
    assert_eq!(
        applied_unchecked, 0,
        "a file in a world writable directory was applied as a protected machine file ({rounds} rounds)"
    );
}

// ------------------------------------------------------------------------------------------------
// N3 (new): unknown keys in a policy rule are dropped, which widens the rule
// ------------------------------------------------------------------------------------------------

/// A policy written for a newer version narrows a rule with a condition this version does not
/// know. The key is dropped with a warning — and the rule now matches every window of the
/// executable (here: every Chrome window is left unmanaged instead of only the picture-in-picture
/// window). Dropping keys is safe for settings, but not inside a rule.
#[test]
fn review3_finding_unknown_condition_in_a_policy_rule_widens_the_rule() {
    let dir = tmp("rule-widened");
    let sources = policy_sources(
        &dir,
        "",
        "[[rules]]\nexe = \"chrome.exe\"\ntitle_v2 = { equals = \"Picture-in-Picture\" }\naction = \"ignore\"\n",
    );
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(error, None, "only a warning: {:?}", loaded.warnings);
    let widened: Vec<_> = loaded
        .config
        .rules
        .iter()
        .filter(|r| r.action == Some(RuleAction::Ignore) && r.title.is_none() && r.class.is_none())
        .collect();
    assert!(widened.is_empty(), "the rule now ignores every chrome.exe window: {widened:?}");
}

// ------------------------------------------------------------------------------------------------
// N4, N5 (new): whkd
// ------------------------------------------------------------------------------------------------

/// A pause hook that pauses komorebi together with whkd (`komorebic toggle-pause`) becomes a
/// second `toggle-pause`: the pause key toggles twice and does nothing.
#[test]
fn review3_finding_whkd_pause_hook_with_toggle_pause_cancels_out() {
    let (cfg, report) = whkd(".pause alt + shift + p\n.pause_hook komorebic toggle-pause\nalt + h : komorebic focus left\n");
    let commands = cfg.hotkeys.bindings["alt+shift+p"].commands().to_vec();
    assert_ne!(
        commands,
        vec![Command::TogglePause, Command::TogglePause],
        "the pause key pauses and resumes in one press:\n{}",
        report.to_markdown()
    );
}

/// `Default : Ignore` swallowed the keys in every other application in whkd. Tessera passes them
/// on — the same change that is reported for `<App> : Ignore`, but here without a report entry.
#[test]
fn review3_finding_whkd_default_ignore_is_not_reported() {
    let (cfg, report) = whkd("alt + q [\n  Default : Ignore\n  Firefox : komorebic close\n]\n");
    let q = &cfg.hotkeys.bindings["alt+q"];
    assert_eq!(q.for_focused(Some(FocusedApp::exe("notepad.exe"))), BindingAction::Pass);
    let flagged = report
        .entries
        .iter()
        .any(|e| e.level != ReportLevel::Migrated && e.message.to_ascii_lowercase().contains("default"));
    assert!(flagged, "the behaviour change for all other applications is not reported:\n{}", report.to_markdown());
}

// ------------------------------------------------------------------------------------------------
// N6 (new): `tesserac migrate` blames the migration for a broken policy
// ------------------------------------------------------------------------------------------------

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        // Short names: the Unix socket path must stay below 108 bytes.
        let root = std::env::temp_dir().join(format!("rv3-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["config", "data", "machine", "home/.config", "run"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        Self { root }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn command(&self, args: &[&str]) -> Process {
        let mut c = Process::new(env!("CARGO_BIN_EXE_tesserac"));
        c.args(args)
            .env("TESSERA_CONFIG_HOME", self.path("config"))
            .env("TESSERA_DATA_HOME", self.path("data"))
            .env("TESSERA_MACHINE_HOME", self.path("machine"))
            .env("HOME", self.path("home"))
            .env("USERPROFILE", self.path("home"))
            .env("KOMOREBI_CONFIG_HOME", self.path("home"))
            .env("WHKD_CONFIG_HOME", self.path("home/.config"))
            .env("XDG_RUNTIME_DIR", self.path("run"))
            .env("RUST_BACKTRACE", "0")
            .env_remove("TESSERA_LOG");
        c
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn review3_finding_migrate_refuses_a_valid_migration_because_of_a_broken_policy() {
    let sb = Sandbox::new("migpol");
    std::fs::write(sb.path("machine/policy.toml"), "[general]\nfocus_follows_mouse = \"no\"\n").unwrap();
    std::fs::write(sb.path("home/.config/whkdrc"), "alt + h : komorebic focus left\n").unwrap();
    let whkdrc = sb.path("home/.config/whkdrc");
    let out = sb.command(&["migrate", "--whkd", whkdrc.to_str().unwrap()]).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("the migrated configuration is invalid"),
        "the migrated file is valid; the machine policy is broken (exit {:?}):\n{stderr}",
        out.status.code()
    );
}

// ------------------------------------------------------------------------------------------------
// Regression and robustness checks (pass)
// ------------------------------------------------------------------------------------------------

/// Keys this version does not know are removed exactly, wherever they are: in tables, arrays of
/// tables, inline tables inside arrays, dotted keys, hotkey bindings (hand written
/// deserializer), modes and unknown top-level tables. The result equals the policy without them.
#[test]
fn review3_unknown_keys_are_removed_exactly() {
    const SLOTS: usize = 13;
    let base = |unknown: &dyn Fn(usize) -> String| -> String {
        format!(
            "[general]\nfocus_follows_mouse = false\n{}\n\
             [layout]\ncontainer_padding = 3\n{}\n{}\n\
             [[monitors]]\n{}\n\
             [[monitors.workspaces]]\nname = \"a\"\n{}\n\
             [[monitors.workspaces]]\nname = \"b\"\n{}\n\
             [[monitors]]\nworkspaces = [{{ name = \"c\"{} }}]\n\
             [[rules]]\nexe = \"a.exe\"\naction = \"float\"\n{}\n\
             [[rules]]\nexe = \"b.exe\"\naction = \"ignore\"\n{}\n\
             [hotkeys.bindings.\"alt+q\"]\ndefault = \"close\"\n{}\n\
             [hotkeys.modes.resize]\nenter = \"alt+r\"\n{}\n\
             [bar]\nheight = 30\n{}\n\
             {}\n",
            unknown(0),
            unknown(1),
            unknown(2),
            unknown(3),
            unknown(4),
            unknown(5),
            unknown(6),
            unknown(7),
            unknown(8),
            unknown(9),
            unknown(10),
            unknown(11),
            unknown(12),
        )
    };
    let text_for = |mask: u32| {
        base(&|slot| {
            if mask & (1 << slot) == 0 {
                return String::new();
            }
            match slot {
                // `name` is a known key elsewhere (workspaces, rules), not in [layout].
                1 => "name = \"x\"".to_owned(),
                2 => "future_dotted.inner = 1".to_owned(),
                6 => ", future_inline = 1".to_owned(),
                12 => "[future_section]\nx = 1".to_owned(),
                n => format!("future_{n} = {n}"),
            }
        })
    };
    let dir = tmp("unknown-keys");
    let policy = dir.join("policy.toml");
    let sources = Sources { machine_defaults: None, user: dir.join("none.toml"), policy: Some(policy.clone()) };
    std::fs::write(&policy, text_for(0)).unwrap();
    let expected = unverified(&sources).unwrap();
    let mut failures = Vec::new();
    // Every single slot, all slots, and a sample of combinations.
    let masks: Vec<u32> = (0..SLOTS)
        .map(|s| 1u32 << s)
        .chain([(1u32 << SLOTS) - 1, 0b1010_1010_1010, 0b0101_0101_0101, 0b1_1100_0011_1001])
        .collect();
    for mask in masks {
        std::fs::write(&policy, text_for(mask)).unwrap();
        match unverified(&sources) {
            Ok(loaded) => {
                let unknown = loaded.warnings.iter().filter(|w| w.message.contains("not supported")).count();
                if loaded.config != expected.config || unknown != mask.count_ones() as usize {
                    failures.push(format!("mask {mask:#b}: {unknown} warnings {:?}", loaded.warnings));
                }
                if loaded.locked_keys != expected.locked_keys {
                    failures.push(format!("mask {mask:#b}: locked {:?}", loaded.locked_keys));
                }
            }
            Err(e) => failures.push(format!("mask {mask:#b}: {e}")),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The fallback never lets a user value through for a key the policy names, and keeps the user's
/// values for everything else (random policies with valid and invalid values).
#[test]
fn review3_fail_closed_property() {
    #[derive(Debug, Clone)]
    struct Case {
        /// Per key: not in the policy, a valid policy value, or an invalid one.
        policy: [Option<(bool, i64)>; 4],
        user: [i64; 4],
    }
    let key = |i: usize| ["general.focus_follows_mouse", "general.mouse_follows_focus", "general.resize_delta", "layout.container_padding"][i];
    let value = |i: usize, v: i64| if i < 2 { (v % 2 == 0).to_string() } else { v.to_string() };
    let effective = |c: &Config, i: usize| match i {
        0 => i64::from(c.general.focus_follows_mouse),
        1 => i64::from(c.general.mouse_follows_focus),
        2 => i64::from(c.general.resize_delta),
        _ => i64::from(c.layout.container_padding),
    };
    let as_value = |i: usize, v: i64| if i < 2 { i64::from(v % 2 == 0) } else { v };
    let toml_of = |entries: &[(usize, String)]| {
        let mut general = String::from("[general]\n");
        let mut layout = String::from("[layout]\n");
        for (i, v) in entries {
            let line = format!("{} = {v}\n", key(*i).split('.').nth(1).unwrap());
            if *i < 3 { general.push_str(&line) } else { layout.push_str(&line) }
        }
        format!("{general}{layout}")
    };
    let dir = tmp("fail-closed-prop");
    let defaults = Config::default();
    let strategy = (
        proptest::array::uniform4(proptest::option::of((any::<bool>(), 1i64..60))),
        proptest::array::uniform4(1i64..60),
    )
        .prop_map(|(policy, user)| Case { policy, user });
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig { cases: cases(300), ..ProptestConfig::default() });
    let result = runner.run(&strategy, |case| {
        let user: Vec<(usize, String)> = (0..4).map(|i| (i, value(i, case.user[i]))).collect();
        let policy: Vec<(usize, String)> = case
            .policy
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.map(|(valid, v)| (i, if valid { value(i, v) } else { "\"bad\"".to_owned() })))
            .collect();
        let sources = policy_sources(&dir, &toml_of(&user), &toml_of(&policy));
        let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
        let broken = case.policy.iter().flatten().any(|(valid, _)| !valid);
        prop_assert_eq!(error.is_some(), broken);
        for i in 0..4 {
            let got = effective(&loaded.config, i);
            let expected = match case.policy[i] {
                None => as_value(i, case.user[i]),
                Some((_, v)) if !broken => as_value(i, v),
                Some(_) => effective(&defaults, i),
            };
            prop_assert_eq!(got, expected, "key {}", key(i));
            let locked = loaded.locked_keys.iter().any(|k| k == key(i));
            prop_assert_eq!(locked, case.policy[i].is_some(), "lock of {}", key(i));
        }
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&dir);
    result.unwrap();
}

/// Fuzzing of the fallback with policies and user files assembled from valid, unknown, invalid
/// and broken fragments: it never panics, it reports an error exactly when strict loading fails,
/// and it never leaves a key the policy names unlocked.
#[test]
fn review3_fallback_fuzz() {
    const FRAGMENTS: &[&str] = &[
        "[general]\nfocus_follows_mouse = false\n",
        "[general]\nresize_delta = 7\n",
        "[general]\nresize_delta = \"x\"\n",
        "[general]\nfuture = 1\n",
        "[layout]\ndefault = \"rows\"\n",
        "[layout]\ndefault = \"custom:missing\"\n",
        "[layout]\nfuture.inner = [1, 2]\n",
        "[[rules]]\nexe = \"a.exe\"\naction = \"float\"\n",
        "[[rules]]\naction = \"float\"\n",
        "[[rules]]\nexe = \"b.exe\"\naction = \"ignore\"\nfuture = true\n",
        "[[rules]]\nexe = { regex = \"(\" }\naction = \"float\"\n",
        "[hotkeys.bindings]\n\"alt+q\" = \"close\"\n",
        "[hotkeys.bindings]\n\"Alt + Q\" = \"minimize\"\n",
        "[hotkeys.bindings]\n\"alt+r\" = \"retile\"\n",
        "[hotkeys.bindings.\"alt+w\"]\ndefault = \"close\"\napps = { \"Code\" = \"pass\", \"code.exe\" = \"retile\" }\n",
        "[hotkeys.modes.resize]\nenter = \"alt+r\"\n",
        "[[monitors]]\nworkspaces = [{ name = \"a\", future = 1 }]\n",
        "[policy]\nappend = [\"rules\"]\n",
        "[future_section]\nx = 1\n",
        "[general\n",
        "\u{0}",
        "",
    ];
    let dir = tmp("fallback-fuzz");
    let pick = proptest::collection::vec(0..FRAGMENTS.len(), 0..6);
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig { cases: cases(400), ..ProptestConfig::default() });
    let result = runner.run(&(pick.clone(), pick), |(policy, user)| {
        let text = |ids: &[usize]| ids.iter().map(|i| FRAGMENTS[*i]).collect::<String>();
        let sources = policy_sources(&dir, &text(&user), &text(&policy));
        let strict = unverified(&sources);
        let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
        prop_assert_eq!(error.is_some(), strict.is_err(), "error {:?} / strict {:?}", error, strict.err());
        if let Ok(strict) = strict {
            prop_assert_eq!(&strict.config, &loaded.config);
        }
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&dir);
    result.unwrap();
}

/// A policy that is not even TOML locks everything and leaves out the user file; every command of
/// the command table that changes a setting is refused.
#[test]
fn review3_lock_all_refuses_every_setting_command() {
    let dir = tmp("lock-all");
    let sources = policy_sources(&dir, "[general]\nresize_delta = 42\n", "[general\n");
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(error.unwrap().contains("all settings are locked"));
    assert!(loaded.all_settings_locked());
    assert_eq!(loaded.config.general.resize_delta, Config::default().general.resize_delta);
    for (text, refused) in [
        ("resize-delta 5", true),
        ("toggle-float-override", true),
        ("float-rule exe a.exe", true),
        ("named-workspace-tiling 1 disable", true),
        ("monitor-work-area-offset 0 1 1 1 1", true),
        ("focus left", false),
        ("toggle-pause", false),
        ("manage", false),
        ("clear-all-workspace-rules", false),
    ] {
        assert_eq!(locked_setting_for(&cmd(text), &loaded.runtime_locked_keys()).is_some(), refused, "{text}");
    }
}

/// whkd's `$wshell` shortcut: the generated command line splits into one PowerShell script
/// argument that defines `$wshell` and keeps the quotes of the original command.
#[test]
fn review3_whkd_wshell_command_line_is_one_script_argument() {
    let (cfg, _) = whkd(".shell pwsh\nalt + f : if ($wshell.AppActivate('Firefox') -eq $False) { start \"firefox\" }\n");
    let Command::Exec(line) = &cfg.hotkeys.bindings["alt+f"].commands()[0] else { panic!("not an exec") };
    let tokens = tessera_core::command::tokenize(line).unwrap();
    assert_eq!(tokens[0], "pwsh");
    let script = tokens.last().unwrap();
    assert_eq!(
        script,
        "$wshell = New-Object -ComObject wscript.shell; if ($wshell.AppActivate('Firefox') -eq $False) { start \"firefox\" }"
    );
    assert!(tessera_common::process::is_background_shell(&tokens[0], &tokens[1..]));
}

/// Application entries: the executable wins over the description, the description is matched
/// case-insensitively, and two entries for the same application are an error.
#[test]
fn review3_application_entries_precedence() {
    let cfg: Config = toml::from_str(
        "[hotkeys.bindings.\"alt+q\"]\ndefault = \"close\"\napps = { \"Visual Studio Code\" = \"pass\", \"code\" = \"retile\" }\n",
    )
    .unwrap();
    let q = &cfg.hotkeys.bindings["alt+q"];
    let vscode = FocusedApp::exe("Code.exe").with_description(Some("Visual Studio Code"));
    assert_eq!(q.for_focused(Some(vscode)), BindingAction::Run(&[Command::Retile]));
    let insiders = FocusedApp::exe("Code - Insiders.exe").with_description(Some("visual studio code"));
    assert_eq!(q.for_focused(Some(insiders)), BindingAction::Pass);
    let bad: Config = toml::from_str("[hotkeys.bindings.\"alt+q\"]\napps = { \"Code\" = \"pass\", \"CODE.EXE\" = \"retile\" }\n").unwrap();
    assert!(validate(&bad).iter().any(|d| d.severity == Severity::Error && d.message.contains("same application")));
}

/// The three tests of the attempt-2 reviewer that fail by design now: the behaviour they check
/// changed on purpose (`!+_` migrates, a newer key is a warning, the daemon watches every source).
#[test]
fn review3_changed_by_design() {
    let (cfg, report) = migrate(&MigrationInput {
        ahk: Some("!+_::Komorebic(\"resize-axis vertical decrease\")\n".into()),
        ..MigrationInput::default()
    });
    assert_eq!(cfg.hotkeys.bindings["alt+shift+minus"].commands()[0].to_string(), "resize-axis vertical decrease");
    assert!(report.entries.iter().any(|e| e.level == ReportLevel::Approximated && e.message.contains("US keyboard")));
    let dir = tmp("watch-paths");
    let sources = Sources {
        machine_defaults: Some(dir.join("defaults.toml")),
        user: dir.join("tessera.toml"),
        policy: Some(dir.join("policy.toml")),
    };
    let loaded = unverified(&sources).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(loaded.watch_paths().len(), 3);
}

/// CLI: closed pipes end quietly also for clap's help and the state tree; typos.
#[test]
fn review3_cli_closed_pipe_and_typos() {
    use std::io::Read;
    use std::process::Stdio;
    let sb = Sandbox::new("cli");
    for args in [&["--help"][..], &["commands"], &["migrate", "--help"], &["schema"]] {
        let mut child = sb.command(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let mut first = [0u8; 4];
        stdout.read_exact(&mut first).unwrap();
        drop(stdout);
        let out = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
        assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
    }
    for (typo, hint) in [("chek", "'check'"), ("migrat", "'migrate'"), ("focuss", "'focus'"), ("stat", "'start'")] {
        let out = sb.command(&[typo]).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{typo}");
        assert!(String::from_utf8_lossy(&out.stderr).contains(hint), "{typo}");
    }
    // `log --app` only accepts the known programs.
    let out = sb.command(&["log", "--app", "nope"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

// ------------------------------------------------------------------------------------------------
// Performance (release: `cargo test --release ... -- --ignored review3_perf --nocapture`)
// ------------------------------------------------------------------------------------------------

#[test]
#[ignore = "performance measurement"]
fn review3_perf_unknown_keys_and_fallback() {
    let dir = tmp("perf");
    // A large policy with the maximum number of unknown keys (each one costs a parse).
    let mut policy = String::from("[general]\nfocus_follows_mouse = false\n");
    for i in 0..63 {
        policy.push_str(&format!("future_{i} = {i}\n"));
    }
    for i in 0..1000 {
        policy.push_str(&format!("[[rules]]\nexe = \"app{i}.exe\"\ntitle = {{ regex = \"^Window {i} .*$\" }}\naction = \"float\"\n"));
    }
    let mut user = String::new();
    for i in 0..600 {
        user.push_str(&format!("[[rules]]\nclass = {{ regex = \"^Class{i}[0-9]+$\" }}\naction = \"ignore\"\n"));
    }
    let sources = policy_sources(&dir, &user, &policy);
    let start = Instant::now();
    let loaded = unverified(&sources).unwrap();
    println!(
        "strict load, policy {} KiB with 63 unknown keys + 1000 rules, user 600 regex rules: {:?} ({} warnings)",
        policy.len() / 1024,
        start.elapsed(),
        loaded.warnings.len()
    );
    // The same without unknown keys (one parse instead of 64).
    let known_only: String = policy.lines().filter(|l| !l.starts_with("future_")).map(|l| format!("{l}\n")).collect();
    std::fs::write(sources.policy.as_ref().unwrap(), &known_only).unwrap();
    let start = Instant::now();
    unverified(&sources).unwrap();
    println!("strict load, the same without unknown keys: {:?}", start.elapsed());
    std::fs::write(sources.policy.as_ref().unwrap(), &policy).unwrap();
    // A broken policy: the fallback assembles and validates several candidates.
    std::fs::write(sources.policy.as_ref().unwrap(), format!("{policy}[layout]\ndefault = \"custom:missing\"\n")).unwrap();
    let start = Instant::now();
    let (loaded, error) = load_from_with_fallback(&sources, &LoadOptions::unverified());
    println!("fallback with a semantically broken policy: {:?} (locked {})", start.elapsed(), loaded.locked_keys.len());
    assert!(error.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
