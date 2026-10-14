//! `komorebi.ahk` (AutoHotkey v1/v2) → `[hotkeys]`.

use regex::Regex;
use tessera_core::Command;

use super::MigrationReport;
use super::whkd::insert_binding;
use crate::Config;

const SRC: &str = "komorebi.ahk";

/// Converts an AutoHotkey key specification (`!+h`, `#^Enter`, `<!1`) to Tessera syntax.
fn convert_keys(spec: &str) -> Option<String> {
    let mut mods = Vec::new();
    let mut rest = spec;
    loop {
        let c = rest.chars().next()?;
        match c {
            '!' => mods.push("alt"),
            '^' => mods.push("ctrl"),
            '+' => mods.push("shift"),
            '#' => mods.push("win"),
            '<' | '>' | '*' | '~' | '$' => {}
            _ => break,
        }
        rest = &rest[c.len_utf8()..];
    }
    if rest.is_empty() || rest.contains(' ') || rest.contains('&') {
        return None;
    }
    let mut key = rest.to_owned();
    if key.eq_ignore_ascii_case("Enter") {
        key = "enter".into();
    }
    mods.push(&key);
    Some(mods.join("+"))
}

pub(super) fn migrate(text: &str, cfg: &mut Config, report: &mut MigrationReport) {
    // `!h::Komorebic("focus left")` (v2) and `!h::Run, komorebic.exe focus left, , Hide` (v1).
    let (Ok(line_re), Ok(v2_re), Ok(v1_re)) = (
        Regex::new(r"^\s*([^:\s]+)::\s*(.+)$"),
        Regex::new(r#"(?i)Komorebic\(\s*["'](.+?)["']\s*\)"#),
        Regex::new(r"(?i)komorebic(?:\.exe)?\s+([^,]+)"),
    ) else {
        return;
    };
    cfg.hotkeys.bindings.clear();
    cfg.hotkeys.modes.clear();
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        let Some(caps) = line_re.captures(trimmed) else { continue };
        let lineno = n + 1;
        let spec = &caps[1];
        let body = &caps[2];
        let Some(keys) = convert_keys(spec) else {
            report.skipped(SRC, format!("line {lineno}: unsupported hotkey '{spec}'"));
            continue;
        };
        let commands: Vec<String> = v2_re
            .captures_iter(body)
            .map(|c| c[1].to_owned())
            .chain(if v2_re.is_match(body) { None } else { v1_re.captures(body).map(|c| c[1].trim().to_owned()) })
            .collect();
        if commands.is_empty() {
            report.skipped(
                SRC,
                format!("line {lineno}: '{trimmed}' does not call komorebic; convert it manually (e.g. exec ...)"),
            );
            continue;
        }
        let parsed: Result<Vec<Command>, String> =
            commands.iter().map(|c| Command::parse(c).map_err(|e| format!("'{c}': {e}"))).collect();
        match parsed {
            Ok(cmds) => insert_binding(cfg, report, SRC, &keys, cmds),
            Err(e) => report.skipped(SRC, format!("line {lineno}: {e}")),
        }
    }
}
