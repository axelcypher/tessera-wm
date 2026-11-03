//! Tests of the follow-up review of phase 6, attempt 5 (`docs/reviews/phase-6-attempt-5.md`),
//! adopted from `review-tests/phase-6-attempt-5.rs`: the login entry shared by `tesserac
//! autostart` and the switch "Start Tessera when I sign in" of the settings application. The
//! file uses the public API of `tessera-common` and `tessera-settings`.
//!
//! `ok_*` tests check behaviour the review relies on; `bug_*` tests failed on the reviewed commit
//! and pass since the fixes (P6v5-N1).
//!
//! Changes against the reviewer's version: `bug_long_unc_prefix_is_the_same_path` also checks a
//! whole entry in the long UNC form; `ok_entries_with_variables_read_as_on_and_odd_paths_are_refused`
//! is new (P6v5-N3).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use tessera_common::autostart::{self, Entry, MemoryRunKey, Mismatch, RunKey, Status, Target, VALUE_NAME, same_path};
use tessera_common::process::quote_argument;
use tessera_settings::autostart::{Autostart, Request, State};

const EXE: &str = r"C:\Program Files\Tessera\tessera.exe";
const DEFAULT: &str = r"C:\Users\me\.config\tessera\tessera.toml";

fn target(exe: &str, config: Option<&str>) -> Target {
    Target { exe: PathBuf::from(exe), config: config.map(PathBuf::from), default_config: PathBuf::from(DEFAULT) }
}

/// Every pair of unusual but legal program and configuration paths is written and read back
/// unchanged, and the entry counts as "starts this installation with this file".
#[test]
fn ok_unusual_paths_round_trip() {
    let exes = [
        EXE,
        r"C:\Tools\tessera.exe",
        r"\\server\share\Tools\tessera.exe",
        r"\\server\share\My Tools\tessera.exe",
        r"D:\Ä Ö ü\テッセラ\tessera.exe",
        r"C:\a;b,c=d (x86)\tessera.exe",
        r"C:\100% & ^\tessera.exe",
    ];
    let configs = [
        None,
        Some(r"C:\My Files\tessera.toml"),
        Some(r"\\server\share\dir with space\t.toml"),
        Some(r"\\server\share\t.toml"),
        Some(r"\\?\C:\long\t.toml"),
        Some(r"C:\O'Brien\t.toml"),
        Some(r#"C:\a "b"\c\"#),
        Some("C:\\tab\there\\t.toml"),
        Some(r"C:\trailing space \t.toml"),
        Some(r"C:\back\\slash\\\"),
        Some(r"C:\100% & ^ | <>\t.toml"),
        Some(r"C:\-c\--config=x\t.toml"),
        Some(r"C:\emoji 🎉\t.toml"),
        Some(""),
    ];
    for exe in exes {
        for config in configs {
            let t = target(exe, config);
            let line = t.command_line();
            let entry = Entry::parse(&line);
            assert_eq!(entry.program, exe, "{line}");
            assert_eq!(entry.config(), config, "{line}");
            assert_eq!(entry.args.len(), if config.is_some() { 2 } else { 0 }, "{line}");
            assert!(entry.mismatches(&t).is_empty(), "{line}");
            let key = MemoryRunKey::default();
            let written = autostart::enable(&key, &t).unwrap();
            assert_eq!(autostart::status(&key, &t).unwrap(), Status::Enabled(Entry::parse(&written)));
        }
    }
}

/// `quote_argument` and the parser are inverse for random arguments made of the characters
/// that matter (quotes, backslashes, spaces, tabs). Newlines are left out: they are not legal in
/// Windows paths, and `Entry::parse` trims the line.
#[test]
fn ok_random_arguments_round_trip() {
    let alphabet = ['a', 'Z', ' ', '\t', '"', '\\', '\'', '%', 'ä', '-', '=', 'c'];
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..20_000 {
        let n = usize::try_from(next() % 4).unwrap();
        let args: Vec<String> = (0..n)
            .map(|_| {
                let len = usize::try_from(next() % 9).unwrap();
                (0..len).map(|_| alphabet[usize::try_from(next() % alphabet.len() as u64).unwrap()]).collect()
            })
            .collect();
        let mut line = format!("\"{EXE}\"");
        for arg in &args {
            line.push(' ');
            line.push_str(&quote_argument(arg));
        }
        let entry = Entry::parse(&line);
        assert_eq!(entry.program, EXE, "{line}");
        assert_eq!(entry.args, args, "{line}");
    }
}

/// A configuration path cannot add arguments to the entry (quotes, backslashes before quotes,
/// tabs, an attached `-c`).
#[test]
fn ok_config_path_cannot_inject_arguments() {
    for evil in [
        r#"C:\x" --clean --no-companions "y.toml"#,
        r#"C:\x\" --foreground "#,
        "C:\\x\"\t-c\tD:\\evil.toml",
        r#"C:\x\\" --clean"#,
        r#"" & calc.exe & ""#,
        r#"C:\x"" -cD:\evil.toml"#,
    ] {
        let t = target(EXE, Some(evil));
        let line = t.command_line();
        let entry = Entry::parse(&line);
        assert_eq!(entry.program, EXE, "{line}");
        assert_eq!(entry.args, ["--config", evil], "{line}");
        assert_eq!(entry.config(), Some(evil), "{line}");
    }
}

/// Entries written by `tesserac autostart enable` (with `--config` naming the default file) and
/// by hand in other spellings read as "On" in the settings application; another file or another
/// program reads as "Different" and the switch is on.
#[test]
fn ok_entries_of_the_cli_and_other_spellings_read_as_on() {
    let key = MemoryRunKey::default();
    autostart::enable(&key, &target(EXE, Some(DEFAULT))).unwrap();
    let mut a = Autostart::new(Box::new(key.clone()), target(EXE, Some(DEFAULT)).without_default_config());
    assert_eq!(a.config(), None);
    assert!(matches!(a.state(), State::On(_)), "{:?}", a.state());

    for same in [
        r#"c:/program files/tessera/TESSERA.exe "--config=C:/Users/ME/.config/tessera/tessera.toml""#,
        r"C:\Program Files\Tessera\tessera.exe -c C:\Users\me\.config\tessera\tessera.toml",
        r#""\\?\C:\Program Files\Tessera\tessera.exe" -cC:\Users\me\.config\tessera\tessera.toml"#,
        r#""C:\Program Files\Tessera\tessera.exe" --clean"#,
    ] {
        key.set(VALUE_NAME, same).unwrap();
        a.refresh();
        assert!(matches!(a.state(), State::On(_)), "{same}: {:?}", a.state());
    }

    key.set(VALUE_NAME, r#""C:\Program Files\Tessera\tessera.exe" -c=D:\dotfiles\tessera.toml"#).unwrap();
    a.refresh();
    assert!(a.state().is_on());
    assert!(
        matches!(a.state(), State::Different { mismatches, .. } if mismatches == &[Mismatch::Config(Some(r"D:\dotfiles\tessera.toml".into()))])
    );
    // Switching off removes the entry of the other file as well.
    assert!(a.apply(Request::Disable).ok);
    assert_eq!(key.value(VALUE_NAME), None);
}

/// A failed read is shown as such (not as "Off"); after it works again, the switch writes the
/// entry.
#[test]
fn ok_unreadable_entry_is_reported_and_recovers() {
    let key = MemoryRunKey::with(VALUE_NAME, r#""C:\Old\tessera.exe""#);
    key.fail(Some("Access is denied."));
    let mut a = Autostart::new(Box::new(key.clone()), target(EXE, None));
    assert_eq!(a.state(), &State::Unreadable("Access is denied.".into()));
    assert_eq!(a.status_text(), "Cannot read the sign-in entry: Access is denied.");
    key.fail(None);
    let outcome = a.apply(Request::Enable);
    assert!(outcome.ok, "{outcome:?}");
    assert_eq!(key.value(VALUE_NAME).as_deref(), Some(r#""C:\Program Files\Tessera\tessera.exe""#));
}

/// P6v5-N1: `same_path` drops `\\?\` but not the UNC form `\\?\UNC\server\share`, so an entry
/// of an installation on a network share written with the long path prefix reads as "another
/// program".
#[test]
fn bug_long_unc_prefix_is_the_same_path() {
    assert!(same_path(r"\\?\C:\Program Files\Tessera\tessera.exe", Path::new(EXE)));
    assert!(same_path(r"\\?\UNC\server\share\Tessera\tessera.exe", Path::new(r"\\server\share\Tessera\tessera.exe")));
    // A whole entry of an installation on a share: "On", no "Fix".
    let key = MemoryRunKey::with(
        VALUE_NAME,
        r#""\\?\UNC\server\share\Tessera\tessera.exe" --config "\\?\UNC\server\share\dir with space\t.toml""#,
    );
    let t = target(r"\\server\share\Tessera\tessera.exe", Some(r"\\server\share\dir with space\t.toml"));
    let a = Autostart::new(Box::new(key), t);
    assert!(matches!(a.state(), State::On(_)), "{:?}", a.state());
}

/// P6v5-N3: an entry with `%NAME%` (e.g. written by a script) reads as "On" when Windows would
/// start this installation with it; a configuration path that Windows would change is refused.
#[test]
fn ok_entries_with_variables_read_as_on_and_odd_paths_are_refused() {
    let key = MemoryRunKey::with(VALUE_NAME, r#""%ProgramFiles%\Tessera\tessera.exe" -c %USERPROFILE%\cfg.toml"#);
    key.set_variable("ProgramFiles", r"C:\Program Files");
    key.set_variable("USERPROFILE", r"C:\Users\me");
    let mut a = Autostart::new(Box::new(key.clone()), target(EXE, Some(r"C:\Users\me\cfg.toml")));
    assert!(matches!(a.state(), State::On(line) if line.starts_with(r#""%ProgramFiles%"#)), "{:?}", a.state());

    let mut odd = Autostart::new(Box::new(key.clone()), target(EXE, Some(r"C:\%USERPROFILE%\cfg.toml")));
    assert!(!odd.apply(Request::Fix).ok);
    assert!(key.value(VALUE_NAME).is_some_and(|v| v.contains("%ProgramFiles%")), "the entry is unchanged");
    assert!(a.apply(Request::Disable).ok);
}
