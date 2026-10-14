//! `whkdrc` → `[hotkeys]`.

use std::collections::BTreeMap;

use tessera_core::Command;
use tessera_core::command::tokenize;

use super::MigrationReport;
use crate::Config;
use crate::hotkey::{Actions, AppAction, AppBindings, Binding, Hotkey};

const SRC: &str = "whkdrc";

/// Shell used to run non-komorebic commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shell {
    Cmd,
    Pwsh,
    WindowsPowershell,
}

impl Shell {
    /// A command line that runs `command` in this shell without a window.
    pub(super) fn exec(self, command: &str) -> String {
        let escaped = command.replace('"', "\\\"");
        match self {
            Self::Cmd => format!("cmd /C {command}"),
            Self::Pwsh => format!("pwsh -NoProfile -WindowStyle Hidden -Command \"{escaped}\""),
            Self::WindowsPowershell => format!("powershell -NoProfile -WindowStyle Hidden -Command \"{escaped}\""),
        }
    }
}

/// Removes a trailing `# comment`: a `#` at the start or preceded by whitespace, outside of
/// single or double quotes.
pub(super) fn strip_comment(s: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut prev_space = true;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '#') if prev_space => return s[..i].trim_end(),
            (None, _) => {}
        }
        prev_space = c.is_whitespace();
    }
    s.trim_end()
}

/// Characters that make a command line need a shell (pipes, redirection, variables, ...).
const SHELL_SYNTAX: &[char] = &['|', '&', ';', '<', '>', '$', '(', ')', '{', '}', '`', '%', '@', '*', '?'];

/// Returns the command line to `exec` directly when `raw` is a plain program invocation
/// (`wt.exe`, `"C:\Program Files\app.exe" --flag`): no shell is started then, which is faster and
/// never shows a console window.
fn direct_program(raw: &str) -> Option<String> {
    if raw.contains(SHELL_SYNTAX) {
        return None;
    }
    let tokens = tokenize(raw).ok()?;
    let program = tokens.first()?;
    let lower = program.to_ascii_lowercase();
    let is_program = lower.ends_with(".exe") || lower.ends_with(".com");
    is_program.then(|| raw.trim().to_owned())
}

/// Converts the command part of a binding into Tessera commands.
pub(super) fn convert_command(raw: &str, shell: Shell) -> Result<Option<Vec<Command>>, String> {
    let raw = strip_comment(raw.trim()).trim();
    if raw.contains("whkd") {
        // Restarting or reloading whkd is not needed: Tessera reloads its hotkeys automatically.
        return Ok(None);
    }
    let parts: Vec<&str> =
        raw.split(';').flat_map(|p| p.split("&&")).map(str::trim).filter(|p| !p.is_empty()).collect();
    let all_komorebic = !parts.is_empty() && parts.iter().all(|p| p.starts_with("komorebic"));
    if all_komorebic {
        let mut out = Vec::new();
        for p in parts {
            out.push(Command::parse(p).map_err(|e| format!("'{p}': {e}"))?);
        }
        return Ok(Some(out));
    }
    let line = direct_program(raw).unwrap_or_else(|| shell.exec(raw));
    let cmd = Command::parse(&format!("exec {line}")).map_err(|e| e.to_string())?;
    Ok(Some(vec![cmd]))
}

/// Adds a binding (reporting duplicates and invalid key combinations).
pub(super) fn insert_binding(
    cfg: &mut Config,
    report: &mut MigrationReport,
    src: &'static str,
    keys: &str,
    commands: Vec<Command>,
) {
    let hotkey = match keys.parse::<Hotkey>() {
        Ok(h) => h,
        Err(e) => {
            report.skipped(src, format!("{keys}: {e}"));
            return;
        }
    };
    let actions = to_actions(commands);
    let summary = summarize(&actions);
    insert(cfg, report, src, &hotkey, Binding::Always(actions), &summary);
}

fn to_actions(commands: Vec<Command>) -> Actions {
    if commands.len() == 1 { Actions::One(commands[0].clone()) } else { Actions::Many(commands) }
}

fn summarize(actions: &Actions) -> String {
    actions.commands().iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

fn insert(
    cfg: &mut Config,
    report: &mut MigrationReport,
    src: &'static str,
    hotkey: &Hotkey,
    binding: Binding,
    summary: &str,
) {
    let key = hotkey.to_string();
    if cfg.hotkeys.bindings.insert(key.clone(), binding).is_some() {
        report.approximated(src, format!("{key} was bound twice; the last binding ({summary}) wins"));
    } else {
        report.migrated(src, format!("{key} → {summary}"));
    }
}

/// Converts whkd's application specific block `keys [ Process : command ... ]` (`ignore` passes the
/// key to the application, `Default` applies to all other applications).
fn app_block(
    cfg: &mut Config,
    report: &mut MigrationReport,
    keys: &str,
    entries: &[(usize, String, String)],
    shell: Shell,
) {
    let hotkey = match keys.parse::<Hotkey>() {
        Ok(h) => h,
        Err(e) => {
            report.skipped(SRC, format!("{keys}: {e}"));
            return;
        }
    };
    let mut app = AppBindings { default: None, apps: BTreeMap::new() };
    let mut parts = Vec::new();
    for (lineno, process, command) in entries {
        let action = if command.trim().eq_ignore_ascii_case("ignore") {
            AppAction::Pass
        } else {
            match convert_command(command, shell) {
                Ok(Some(c)) => AppAction::Run(to_actions(c)),
                Ok(None) => continue,
                Err(e) => {
                    report.skipped(SRC, format!("line {lineno}: {e}"));
                    continue;
                }
            }
        };
        let shown = match &action {
            AppAction::Pass => "pass".to_owned(),
            AppAction::Run(a) => summarize(a),
        };
        if process.eq_ignore_ascii_case("default") {
            match action {
                AppAction::Run(a) => app.default = Some(a),
                // `Default : ignore` is the same as no default: other applications get the key.
                AppAction::Pass => {}
            }
            parts.push(format!("default: {shown}"));
        } else {
            parts.push(format!("{process}: {shown}"));
            app.apps.insert(process.clone(), action);
        }
    }
    if app.default.is_none() && app.apps.is_empty() {
        report.skipped(SRC, format!("{keys}: the application specific block has no usable entry"));
        return;
    }
    insert(cfg, report, SRC, &hotkey, Binding::PerApp(app), &parts.join(", "));
}

pub(super) fn migrate(text: &str, cfg: &mut Config, report: &mut MigrationReport) {
    let mut shell = Shell::Pwsh;
    let mut lines = text.lines().enumerate().peekable();
    // whkdrc files fully replace the default bindings.
    cfg.hotkeys.bindings.clear();
    cfg.hotkeys.modes.clear();
    while let Some((n, line)) = lines.next() {
        // whkd supports trailing comments (`... : komorebic focus left # comment`).
        let line = strip_comment(line.trim());
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lineno = n + 1;
        if let Some(rest) = line.strip_prefix(".shell") {
            shell = match rest.trim() {
                "cmd" => Shell::Cmd,
                "powershell" => Shell::WindowsPowershell,
                _ => Shell::Pwsh,
            };
            continue;
        }
        if let Some(keys) = line.strip_prefix(".pause") {
            let keys = keys.trim();
            if !keys.is_empty() {
                report.approximated(
                    SRC,
                    format!(
                        "line {lineno}: '.pause {keys}' suspended whkd's hotkeys; it is bound to toggle-pause, which \
                         pauses window management (Tessera's hotkeys stay active)"
                    ),
                );
                insert_binding(cfg, report, SRC, keys, vec![Command::TogglePause]);
            }
            continue;
        }
        if line.starts_with('.') {
            report.skipped(SRC, format!("line {lineno}: directive '{line}' is not supported"));
            continue;
        }
        if line.ends_with('[') {
            // App specific bindings: `keys [ Process : command ... ]`.
            let keys = line.trim_end_matches('[').trim();
            let mut entries = Vec::new();
            for (n, inner) in lines.by_ref() {
                let inner = strip_comment(inner.trim());
                if inner.starts_with(']') {
                    break;
                }
                if inner.is_empty() || inner.starts_with('#') {
                    continue;
                }
                match inner.split_once(':') {
                    Some((process, cmd)) => entries.push((n + 1, process.trim().to_owned(), cmd.trim().to_owned())),
                    None => report.skipped(SRC, format!("line {}: cannot parse '{inner}'", n + 1)),
                }
            }
            app_block(cfg, report, keys, &entries, shell);
            continue;
        }
        let Some((keys, command)) = line.split_once(':') else {
            report.skipped(SRC, format!("line {lineno}: cannot parse '{line}'"));
            continue;
        };
        match convert_command(command, shell) {
            Ok(Some(c)) => insert_binding(cfg, report, SRC, keys.trim(), c),
            Ok(None) => report
                .approximated(SRC, format!("line {lineno}: '{}' manages whkd itself and is not needed", keys.trim())),
            Err(e) => report.skipped(SRC, format!("line {lineno}: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> (Config, MigrationReport) {
        let mut cfg = Config::default();
        let mut report = MigrationReport::default();
        migrate(text, &mut cfg, &mut report);
        (cfg, report)
    }

    #[test]
    fn comments_outside_quotes_only() {
        assert_eq!(strip_comment("komorebic focus left # comment"), "komorebic focus left");
        assert_eq!(strip_comment("# whole line"), "");
        assert_eq!(strip_comment("echo \"a # b\" # c"), "echo \"a # b\"");
        assert_eq!(strip_comment("echo 'a # b'"), "echo 'a # b'");
        assert_eq!(strip_comment("echo a#b"), "echo a#b", "a # inside a word is not a comment");
    }

    #[test]
    fn whkd_hash_inside_command() {
        // N7: `#` inside a quoted argument must not cut the command.
        let (cfg, report) = run("alt + t : komorebic focus-named-workspace \"C# dev\" # the C# workspace\n");
        assert_eq!(
            cfg.hotkeys.bindings["alt+t"].commands()[0],
            Command::FocusNamedWorkspace("C# dev".into()),
            "{}",
            report.to_markdown()
        );
    }

    #[test]
    fn plain_programs_are_executed_directly() {
        let (cfg, _) = run(
            "alt + return : wt.exe\nalt + e : \"C:\\Program Files\\App\\app.exe\" --new\nalt + p : Get-Process | Out-File x\n",
        );
        let b = &cfg.hotkeys.bindings;
        assert_eq!(b["alt+enter"].commands()[0].to_string(), "exec wt.exe");
        assert!(b["alt+e"].commands()[0].to_string().starts_with("exec \"C:\\Program Files\\App\\app.exe\""));
        assert!(b["alt+p"].commands()[0].to_string().starts_with("exec pwsh -NoProfile -WindowStyle Hidden -Command"));
    }

    #[test]
    fn pause_directive_is_bound_to_toggle_pause() {
        let (cfg, report) = run(".pause alt + shift + p\n");
        assert_eq!(cfg.hotkeys.bindings["alt+shift+p"].commands()[0], Command::TogglePause);
        assert!(report.to_markdown().contains("suspended whkd's hotkeys"));
    }
}
