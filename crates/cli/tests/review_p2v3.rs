//! Regression tests for the CLI findings of the phase 2 review, attempt 3
//! (`docs/reviews/phase-2-attempt-3.md`), taken over from the reviewer's tests
//! (`review-tests/phase-2-attempt-3.rs`). Every test runs the `tesserac` binary in a sandbox.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::process::Command as Process;

use tessera_config::migrate::{MigrationInput, migrate};
use tessera_core::Command;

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
            .env(tessera_ipc::NAMESPACE_ENV, format!("tesserac-review-{}", std::process::id()))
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

/// N7: a broken machine policy is not the migration's fault. The migration is validated on its
/// own and written; the policy problem is reported separately as a warning.
#[test]
fn review3_migrate_writes_a_valid_migration_despite_a_broken_policy() {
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
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("machine configuration") && stderr.contains("focus_follows_mouse"), "{stderr}");
    assert!(sb.path("config/tessera.toml").is_file(), "{stderr}");
}

/// Conflicts with a valid policy still stop the migration (they are the migrated file's problem),
/// and the message says what it conflicts with.
#[test]
fn review3_migrate_still_refuses_a_conflict_with_a_valid_policy() {
    let sb = Sandbox::new("migconf");
    std::fs::write(sb.path("machine/policy.toml"), "[hotkeys.modes.admin]\nenter = \"alt+h\"\n").unwrap();
    std::fs::write(sb.path("home/.config/whkdrc"), "alt + h : komorebic focus left\n").unwrap();
    let whkdrc = sb.path("home/.config/whkdrc");
    let out = sb.command(&["migrate", "--whkd", whkdrc.to_str().unwrap()]).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("conflicts with the machine configuration") && stderr.contains("not written"), "{stderr}");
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

/// whkd's `$wshell` shortcut: the generated command line splits into one PowerShell script
/// argument that defines `$wshell` and keeps the quotes of the original command.
#[test]
fn review3_whkd_wshell_command_line_is_one_script_argument() {
    let (cfg, _) = migrate(&MigrationInput {
        whkdrc: Some(
            ".shell pwsh\nalt + f : if ($wshell.AppActivate('Firefox') -eq $False) { start \"firefox\" }\n".into(),
        ),
        ..MigrationInput::default()
    });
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
