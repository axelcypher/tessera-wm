//! `komorebi.ahk` (AutoHotkey v1/v2) → `[hotkeys]`.
//!
//! Recognized hotkey bodies:
//!
//! * single line: `!h::Komorebic("focus left")` (v2) or `!h::Run, komorebic.exe focus left, , Hide`
//!   (v1);
//! * multi line: `!h::` followed by a `{ ... }` block (v2) or by lines up to `return` (v1);
//! * the functions of komorebic's AutoHotkey library (`komorebic ahk-library`):
//!   `!h::Focus("left")`, `!1::FocusWorkspace(0)`, `!+r::ResizeAxis("horizontal", "increase")`.
//!
//! Every line with a hotkey that cannot be converted is reported.

use regex::Regex;
use tessera_core::Command;
use tessera_core::command::join_args;

use super::MigrationReport;
use super::whkd::insert_binding;
use crate::Config;

const SRC: &str = "komorebi.ahk";

/// AutoHotkey built-in functions that are never komorebic library calls.
const BUILTINS: &[&str] = &[
    "Run",
    "RunWait",
    "MsgBox",
    "Send",
    "SendInput",
    "SendEvent",
    "Sleep",
    "WinActivate",
    "WinClose",
    "WinMinimize",
    "WinMaximize",
    "WinRestore",
    "Format",
    "ToolTip",
    "TrayTip",
    "Reload",
    "ExitApp",
    "If",
    "Return",
    "SetTimer",
    "Komorebic",
];

/// Characters that need Shift on a US keyboard layout, with the key that produces them.
/// AutoHotkey hotkeys may name the character (`!+_`), Tessera names the key (`alt+shift+minus`).
const SHIFTED: &[(char, &str)] = &[
    ('_', "minus"),
    ('+', "equal"),
    ('{', "bracketleft"),
    ('}', "bracketright"),
    (':', "semicolon"),
    ('"', "quote"),
    ('<', "comma"),
    ('>', "period"),
    ('?', "slash"),
    ('~', "grave"),
    ('|', "backslash"),
    ('!', "1"),
    ('@', "2"),
    ('#', "3"),
    ('$', "4"),
    ('%', "5"),
    ('^', "6"),
    ('*', "8"),
    ('(', "9"),
    (')', "0"),
];

/// Converts an AutoHotkey key specification (`!+h`, `#^Enter`, `<!1`) to Tessera syntax. The
/// flag says that the key was a shifted character translated for a US layout (`!+_` →
/// `alt+shift+minus`).
fn convert_keys(spec: &str) -> Option<(String, bool)> {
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
    let mut chars = rest.chars();
    let shifted = match (chars.next(), chars.next()) {
        (Some(c), None) => SHIFTED.iter().find(|(s, _)| *s == c).map(|(_, base)| *base),
        _ => None,
    };
    if let Some(base) = shifted {
        if !mods.contains(&"shift") {
            mods.push("shift");
        }
        key = base.to_owned();
    }
    mods.push(&key);
    Some((mods.join("+"), shifted.is_some()))
}

/// `FocusWorkspace` → `focus-workspace`.
fn kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Removes an AutoHotkey comment (`;` at the start or after whitespace, outside of quotes).
fn strip_comment(line: &str) -> &str {
    let mut quote = false;
    let mut prev_space = true;
    for (i, c) in line.char_indices() {
        if c == '"' {
            quote = !quote;
        } else if c == ';' && !quote && prev_space {
            return line[..i].trim_end();
        }
        prev_space = c.is_whitespace();
    }
    line.trim_end()
}

struct Patterns {
    hotkey: Regex,
    v2: Regex,
    run: Regex,
    library: Regex,
}

impl Patterns {
    fn new() -> Option<Self> {
        Some(Self {
            // `keys::` followed by an optional body on the same line (not hotstrings `::abc::`).
            hotkey: Regex::new(r"^\s*([^:\s][^:]*?)\s*::(.*)$").ok()?,
            v2: Regex::new(r#"(?i)\bKomorebic\(\s*["'](.+?)["']\s*\)"#).ok()?,
            run: Regex::new(r#"(?i)\bkomorebic(?:\.exe)?\s+([^,"\r\n]+)"#).ok()?,
            library: Regex::new(r"\b([A-Z][A-Za-z0-9]*)\(([^()]*)\)").ok()?,
        })
    }

    /// The komorebic commands called by a hotkey body, in order of appearance.
    fn commands(&self, body: &str) -> Vec<String> {
        let mut found: Vec<(usize, usize, String)> = Vec::new();
        for c in self.v2.captures_iter(body) {
            if let Some(m) = c.get(0) {
                found.push((m.start(), m.end(), c[1].trim().to_owned()));
            }
        }
        let overlaps =
            |found: &[(usize, usize, String)], s: usize, e: usize| found.iter().any(|(a, b, _)| s < *b && *a < e);
        for c in self.run.captures_iter(body) {
            if let Some(m) = c.get(0)
                && !overlaps(&found, m.start(), m.end())
            {
                found.push((m.start(), m.end(), c[1].trim().to_owned()));
            }
        }
        for c in self.library.captures_iter(body) {
            let Some(m) = c.get(0) else { continue };
            if BUILTINS.contains(&&c[1]) || overlaps(&found, m.start(), m.end()) {
                continue;
            }
            let args: Vec<String> = c[2]
                .split(',')
                .map(|a| a.trim().trim_matches('"').trim_matches('\'').to_owned())
                .filter(|a| !a.is_empty())
                .collect();
            let line = if args.is_empty() { kebab(&c[1]) } else { format!("{} {}", kebab(&c[1]), join_args(&args)) };
            // Only calls that name a command are komorebic library functions.
            if Command::parse(&line).is_ok() {
                found.push((m.start(), m.end(), line));
            }
        }
        found.sort_by_key(|(start, _, _)| *start);
        found.into_iter().map(|(_, _, c)| c).collect()
    }
}

/// Collects the body of a multi line hotkey starting after line `start`. Returns the body and the
/// index of the last line that belongs to it.
fn multi_line_body(lines: &[&str], start: usize, braced: bool, patterns: &Patterns) -> (String, usize) {
    let mut body = String::new();
    let mut depth: i32 = i32::from(braced);
    let mut end = start;
    let mut i = start + 1;
    while i < lines.len() {
        let line = strip_comment(lines[i]).trim();
        if depth == 0 && !braced && body.trim().is_empty() && line == "{" {
            // v2: the opening brace on its own line.
            depth = 1;
            end = i;
            i += 1;
            continue;
        }
        if depth > 0 {
            depth += i32::try_from(line.matches('{').count()).unwrap_or(0);
            depth -= i32::try_from(line.matches('}').count()).unwrap_or(0);
            end = i;
            if depth <= 0 {
                body.push_str(line.trim_end_matches('}'));
                break;
            }
        } else {
            // v1: the body ends with `return` (or at the next hotkey).
            if patterns.hotkey.is_match(line) {
                break;
            }
            end = i;
            if line.eq_ignore_ascii_case("return") {
                break;
            }
        }
        body.push_str(line);
        body.push('\n');
        i += 1;
    }
    (body, end)
}

pub(super) fn migrate(text: &str, cfg: &mut Config, report: &mut MigrationReport) {
    let Some(patterns) = Patterns::new() else { return };
    cfg.hotkeys.bindings.clear();
    cfg.hotkeys.modes.clear();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let lineno = i + 1;
        let trimmed = strip_comment(lines[i]).trim();
        let Some(caps) = patterns.hotkey.captures(trimmed) else {
            i += 1;
            continue;
        };
        let spec = caps[1].to_owned();
        let rest = caps[2].trim().to_owned();
        let (body, end) =
            if rest.is_empty() || rest == "{" { multi_line_body(&lines, i, rest == "{", &patterns) } else { (rest, i) };
        i = end + 1;
        let Some((keys, shifted)) = convert_keys(&spec) else {
            report.skipped(SRC, format!("line {lineno}: unsupported hotkey '{spec}'"));
            continue;
        };
        if shifted {
            report.approximated(
                SRC,
                format!(
                    "line {lineno}: '{spec}' names a character that needs Shift; it is bound to the key that \
                     produces it on a US keyboard layout ({keys}). Check it if you use another layout"
                ),
            );
        }
        let commands = patterns.commands(&body);
        if commands.is_empty() {
            let summary: String = body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
            report.skipped(
                SRC,
                format!(
                    "line {lineno}: '{spec}::{summary}' does not call komorebic; convert it manually (e.g. exec ...)"
                ),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> (Config, MigrationReport) {
        let mut cfg = Config::default();
        let mut report = MigrationReport::default();
        migrate(text, &mut cfg, &mut report);
        (cfg, report)
    }

    fn bound(cfg: &Config, key: &str) -> Vec<String> {
        cfg.hotkeys
            .bindings
            .get(key)
            .map(|a| a.commands().iter().map(ToString::to_string).collect())
            .unwrap_or_default()
    }

    #[test]
    fn ahk_multiline_hotkeys_are_migrated() {
        // M5: v2 braces (on the hotkey line and on their own line) and v1 `return` blocks.
        let text = r#"#Requires AutoHotkey v2.0
!h:: {
    Komorebic("focus left")
}
!j::
{
    Komorebic("focus down") ; comment
    Komorebic("retile")
}
!k::
Run, komorebic.exe focus up, , Hide
return
!l::Komorebic("focus right")
!x::
{
    MsgBox("not komorebic")
}
"#;
        let (cfg, report) = run(text);
        let md = report.to_markdown();
        assert_eq!(bound(&cfg, "alt+h"), vec!["focus left"], "{md}");
        assert_eq!(bound(&cfg, "alt+j"), vec!["focus down", "retile"], "{md}");
        assert_eq!(bound(&cfg, "alt+k"), vec!["focus up"], "{md}");
        assert_eq!(bound(&cfg, "alt+l"), vec!["focus right"], "{md}");
        assert!(md.contains("line 14") && md.contains("MsgBox"), "unconvertible hotkeys are reported: {md}");
    }

    #[test]
    fn komorebic_library_calls_are_migrated() {
        let text = r#"#Include komorebic.lib.ahk
!h::Focus("left")
!+h::Move("left")
!1::FocusWorkspace(0)
!+1::MoveToWorkspace(0)
!q::Close()
!+r::ResizeAxis("horizontal", "increase")
!n::FocusNamedWorkspace("my web")
!t::MyOwnFunction()
"#;
        let (cfg, report) = run(text);
        let md = report.to_markdown();
        assert_eq!(bound(&cfg, "alt+h"), vec!["focus left"], "{md}");
        assert_eq!(bound(&cfg, "alt+shift+h"), vec!["move left"], "{md}");
        assert_eq!(bound(&cfg, "alt+1"), vec!["focus-workspace 0"], "{md}");
        assert_eq!(bound(&cfg, "alt+shift+1"), vec!["move-to-workspace 0"], "{md}");
        assert_eq!(bound(&cfg, "alt+q"), vec!["close"], "{md}");
        assert_eq!(bound(&cfg, "alt+shift+r"), vec!["resize-axis horizontal increase"], "{md}");
        assert_eq!(bound(&cfg, "alt+n"), vec!["focus-named-workspace \"my web\""], "{md}");
        assert!(!cfg.hotkeys.bindings.contains_key("alt+t"));
        assert!(md.contains("MyOwnFunction"), "{md}");
    }

    #[test]
    fn function_definitions_and_directives_are_not_hotkeys() {
        let text = "#SingleInstance Force\nKomorebic(cmd) {\n    RunWait(format(\"komorebic.exe {}\", cmd), , \"Hide\")\n}\n::btw::by the way\n";
        let (cfg, report) = run(text);
        assert!(cfg.hotkeys.bindings.is_empty());
        assert_eq!(report.entries.len(), 0, "{}", report.to_markdown());
    }

    #[test]
    fn shifted_characters_become_shift_and_their_key() {
        // komorebi's AutoHotkey sample binds `!+_` (alt+shift+minus on a US layout).
        let (cfg, report) = run(
            "!-::Komorebic(\"resize-axis horizontal decrease\")\n!+_::Komorebic(\"resize-axis vertical decrease\")\n!?::Komorebic(\"toggle-monocle\")\n",
        );
        assert_eq!(bound(&cfg, "alt+minus"), vec!["resize-axis horizontal decrease"]);
        assert_eq!(bound(&cfg, "alt+shift+minus"), vec!["resize-axis vertical decrease"]);
        assert_eq!(bound(&cfg, "alt+shift+slash"), vec!["toggle-monocle"], "shift is added when missing");
        let md = report.to_markdown();
        assert!(
            md.contains("line 2: '!+_' names a character that needs Shift") && md.contains("US keyboard layout"),
            "{md}"
        );
        assert_eq!(report.count(crate::migrate::ReportLevel::Skipped), 0, "{md}");
        assert_eq!(convert_keys("#^Enter"), Some(("win+ctrl+enter".to_owned(), false)));
    }

    #[test]
    fn kebab_case() {
        assert_eq!(kebab("FocusWorkspace"), "focus-workspace");
        assert_eq!(kebab("Close"), "close");
        assert_eq!(strip_comment("a ; b"), "a");
        assert_eq!(strip_comment("Send(\"a ; b\")"), "Send(\"a ; b\")");
    }
}
