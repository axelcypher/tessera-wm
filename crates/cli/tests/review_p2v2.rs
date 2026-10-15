//! Regression tests for the CLI findings of the phase 2 review, attempt 2
//! (`docs/reviews/phase-2-attempt-2.md`), taken over from the reviewer's confirmation tests.
//! Every test runs the `tesserac` binary in a sandbox.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::time::Duration;

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("tesserac-rv2-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["config", "data", "machine", "home", "runtime"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        Self { root }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn command(&self, args: &[&str]) -> Process {
        let mut cmd = Process::new(env!("CARGO_BIN_EXE_tesserac"));
        cmd.args(args)
            .env("TESSERA_CONFIG_HOME", self.path("config"))
            .env("TESSERA_DATA_HOME", self.path("data"))
            .env("TESSERA_MACHINE_HOME", self.path("machine"))
            .env("HOME", self.path("home"))
            .env("USERPROFILE", self.path("home"))
            .env("KOMOREBI_CONFIG_HOME", self.path("home"))
            .env("WHKD_CONFIG_HOME", self.path("home/.config"))
            .env("XDG_RUNTIME_DIR", self.path("runtime"))
            .env(tessera_ipc::NAMESPACE_ENV, format!("tesserac-review-{}", std::process::id()))
            .env("RUST_BACKTRACE", "0")
            .env_remove("TESSERA_LOG");
        cmd
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// N6: writing to a closed stdout (`tesserac schema | head -c 10`) ended with a panic and exit
/// code 101; now `tesserac` ends quietly.
#[test]
fn review2_cli_ends_quietly_on_a_closed_pipe() {
    let sb = Sandbox::new("pipe");
    let mut child = sb.command(&["schema"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut first = [0u8; 10];
    stdout.read_exact(&mut first).unwrap();
    drop(stdout);
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked"), "stderr:\n{stderr}");
    assert_eq!(out.status.code(), Some(0), "stderr:\n{stderr}");
}

/// N7: `tesserac log -f` followed "the newest *.log file" of any program and printed whole files
/// again whenever another program wrote.
#[test]
fn review2_log_follow_stays_with_the_daemon_log() {
    let sb = Sandbox::new("logs");
    let logs = sb.path("data/logs");
    std::fs::create_dir_all(&logs).unwrap();
    let daemon = logs.join("tessera.2026-10-14.log");
    let bar = logs.join("tessera-bar.2026-10-14.log");
    std::fs::write(&bar, "bar-old\n").unwrap();
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(&daemon, "daemon-old\n").unwrap();
    let mut child = sb.command(&["log", "-f"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let append = |p: &Path, text: &str| {
        let mut f = std::fs::OpenOptions::new().append(true).open(p).unwrap();
        writeln!(f, "{text}").unwrap();
    };
    std::thread::sleep(Duration::from_millis(800));
    append(&bar, "bar-new");
    std::thread::sleep(Duration::from_millis(800));
    append(&daemon, "daemon-new");
    std::thread::sleep(Duration::from_millis(800));
    child.kill().unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("daemon-new"), "{text}");
    assert_eq!(text.matches("daemon-old").count(), 1, "old lines are printed again:\n{text}");
    assert!(!text.contains("bar-"), "the bar's log is not the daemon's:\n{text}");
    // `--app bar` shows the bar's log.
    let out = sb.command(&["log", "-n", "5", "--app", "bar"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("bar-new") && !text.contains("daemon"), "{text}");
}

/// N8: `tesserac check --config <file>` with a file that does not exist said "configuration is
/// valid" with exit code 0.
#[test]
fn review2_check_with_a_missing_explicit_file_fails() {
    let sb = Sandbox::new("check");
    let missing = sb.path("config/tesera.toml");
    let out = sb.command(&["check", "--config", missing.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "stdout: {}", String::from_utf8_lossy(&out.stdout));
    assert!(String::from_utf8_lossy(&out.stderr).contains("does not exist"));
    let out = sb.command(&["start", "--config", missing.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "start refuses a missing file before starting anything");
}

/// N9: a typo in a subcommand was only compared with the window manager commands
/// (`chek` → "did you mean 'exec'?").
#[test]
fn review2_subcommand_typos_suggest_subcommands() {
    let sb = Sandbox::new("typo");
    let out = sb.command(&["chek"]).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr.contains("'check'"), "{stderr}");
    let out = sb.command(&["migrte"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("'migrate'"));
}

/// M4 through the CLI: a policy that cannot be applied makes `check` fail and says what Tessera
/// runs with.
#[test]
fn review2_check_explains_a_broken_policy() {
    let sb = Sandbox::new("policy");
    std::fs::write(sb.path("config/tessera.toml"), "[general]\nresize_delta = 42\n").unwrap();
    std::fs::write(sb.path("machine/policy.toml"), "[general]\nfocus_follows_mouse = \"no\"\n").unwrap();
    let out = sb.command(&["check"]).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("cannot be applied") && stderr.contains("locked"), "{stderr}");
    // A key of a newer version is only a warning.
    std::fs::write(sb.path("machine/policy.toml"), "[general]\nfocus_follows_mouse = false\nnewer_key = 1\n").unwrap();
    let out = sb.command(&["check"]).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert!(
        stdout.contains("general.newer_key") && stdout.contains("locked by policy: general.focus_follows_mouse"),
        "{stdout}"
    );
}
