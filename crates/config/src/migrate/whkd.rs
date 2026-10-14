//! `whkdrc` → `[hotkeys]`.

use tessera_core::Command;

use super::MigrationReport;
use crate::Config;
use crate::hotkey::{Actions, Hotkey};

const SRC: &str = "whkdrc";

/// Shell used to run non-komorebic commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shell {
    Cmd,
    Pwsh,
    WindowsPowershell,
}

impl Shell {
    pub(super) fn exec(self, command: &str) -> String {
        let escaped = command.replace('"', "\\\"");
        match self {
            Self::Cmd => format!("cmd /C {command}"),
            Self::Pwsh => format!("pwsh -NoProfile -WindowStyle Hidden -Command \"{escaped}\""),
            Self::WindowsPowershell => format!("powershell -NoProfile -WindowStyle Hidden -Command \"{escaped}\""),
        }
    }
}

/// Removes a trailing `# comment` that is preceded by whitespace.
fn strip_comment(s: &str) -> &str {
    s.find(" #").map_or(s, |i| &s[..i]).trim_end()
}

/// Converts the command part of a binding into Tessera commands.
pub(super) fn convert_command(raw: &str, shell: Shell) -> Result<Option<Vec<Command>>, String> {
    let raw = raw.trim();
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
            out.push(Command::parse(strip_comment(p)).map_err(|e| format!("'{p}': {e}"))?);
        }
        return Ok(Some(out));
    }
    let cmd = Command::parse(&format!("exec {}", shell.exec(raw))).map_err(|e| e.to_string())?;
    Ok(Some(vec![cmd]))
}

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
    let key = hotkey.to_string();
    let actions = if commands.len() == 1 { Actions::One(commands[0].clone()) } else { Actions::Many(commands) };
    let summary = actions.commands().iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
    if cfg.hotkeys.bindings.insert(key.clone(), actions).is_some() {
        report.approximated(src, format!("{key} was bound twice; the last binding ({summary}) wins"));
    } else {
        report.migrated(src, format!("{key} → {summary}"));
    }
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
            shell = match strip_comment(rest).trim() {
                "cmd" => Shell::Cmd,
                "powershell" => Shell::WindowsPowershell,
                _ => Shell::Pwsh,
            };
            continue;
        }
        if line.starts_with('.') {
            report.skipped(SRC, format!("line {lineno}: directive '{line}' is not supported"));
            continue;
        }
        if line.ends_with('[') {
            // App specific bindings: `keys [ Process : command ... ]`.
            let keys = line.trim_end_matches('[').trim();
            let mut default_cmd = None;
            for (_, inner) in lines.by_ref() {
                let inner = strip_comment(inner.trim());
                if inner.starts_with(']') {
                    break;
                }
                if let Some((proc_name, cmd)) = inner.split_once(':')
                    && proc_name.trim().eq_ignore_ascii_case("default")
                {
                    default_cmd = Some(cmd.trim().to_owned());
                }
            }
            report.approximated(
                SRC,
                format!(
                    "line {lineno}: application specific bindings for '{keys}' are not supported{}",
                    if default_cmd.is_some() { "; the Default entry was migrated" } else { "" }
                ),
            );
            if let Some(cmd) = default_cmd {
                match convert_command(&cmd, shell) {
                    Ok(Some(c)) => insert_binding(cfg, report, SRC, keys, c),
                    Ok(None) => {}
                    Err(e) => report.skipped(SRC, format!("line {lineno}: {e}")),
                }
            }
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
