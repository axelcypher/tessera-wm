//! Hotkeys: turning captured key presses into key combinations, splitting and joining
//! combinations, command validation and the searchable command list.

use eframe::egui::{Key, Modifiers};
use tessera_core::Command;
use tessera_core::command::{COMMANDS, CommandSpec};
use toml::Value;

/// The Tessera key name of an egui key (`None` for keys Tessera cannot bind).
#[must_use]
pub fn key_name(key: Key) -> Option<&'static str> {
    use Key as K;
    Some(match key {
        K::ArrowDown => "down",
        K::ArrowLeft => "left",
        K::ArrowRight => "right",
        K::ArrowUp => "up",
        K::Escape => "escape",
        K::Tab => "tab",
        K::Backspace => "backspace",
        K::Enter => "enter",
        K::Space => "space",
        K::Insert => "insert",
        K::Delete => "delete",
        K::Home => "home",
        K::End => "end",
        K::PageUp => "pageup",
        K::PageDown => "pagedown",
        K::Comma => "comma",
        K::Backslash => "backslash",
        K::Slash => "slash",
        K::OpenBracket => "bracketleft",
        K::CloseBracket => "bracketright",
        K::Backtick => "grave",
        K::Minus => "minus",
        K::Period => "period",
        K::Equals => "equal",
        K::Semicolon => "semicolon",
        K::Quote => "quote",
        K::Num0 => "0",
        K::Num1 => "1",
        K::Num2 => "2",
        K::Num3 => "3",
        K::Num4 => "4",
        K::Num5 => "5",
        K::Num6 => "6",
        K::Num7 => "7",
        K::Num8 => "8",
        K::Num9 => "9",
        K::A => "a",
        K::B => "b",
        K::C => "c",
        K::D => "d",
        K::E => "e",
        K::F => "f",
        K::G => "g",
        K::H => "h",
        K::I => "i",
        K::J => "j",
        K::K => "k",
        K::L => "l",
        K::M => "m",
        K::N => "n",
        K::O => "o",
        K::P => "p",
        K::Q => "q",
        K::R => "r",
        K::S => "s",
        K::T => "t",
        K::U => "u",
        K::V => "v",
        K::W => "w",
        K::X => "x",
        K::Y => "y",
        K::Z => "z",
        K::F1 => "f1",
        K::F2 => "f2",
        K::F3 => "f3",
        K::F4 => "f4",
        K::F5 => "f5",
        K::F6 => "f6",
        K::F7 => "f7",
        K::F8 => "f8",
        K::F9 => "f9",
        K::F10 => "f10",
        K::F11 => "f11",
        K::F12 => "f12",
        K::F13 => "f13",
        K::F14 => "f14",
        K::F15 => "f15",
        K::F16 => "f16",
        K::F17 => "f17",
        K::F18 => "f18",
        K::F19 => "f19",
        K::F20 => "f20",
        K::F21 => "f21",
        K::F22 => "f22",
        K::F23 => "f23",
        K::F24 => "f24",
        _ => return None,
    })
}

/// A key combination from a captured key press, in canonical order (`win+ctrl+alt+shift+key`).
/// `win` comes from a separate toggle: the Windows key is not reported to applications as a
/// modifier.
#[must_use]
pub fn combo(key: Key, modifiers: Modifiers, win: bool) -> Option<String> {
    let name = key_name(key)?;
    let mut parts: Vec<&str> = Vec::new();
    if win {
        parts.push("win");
    }
    if modifiers.ctrl {
        parts.push("ctrl");
    }
    if modifiers.alt {
        parts.push("alt");
    }
    if modifiers.shift {
        parts.push("shift");
    }
    parts.push(name);
    Some(parts.join("+"))
}

/// Whether a combination string contains the Windows key modifier.
#[must_use]
pub fn has_win(combo: &str) -> bool {
    combo
        .split('+')
        .map(str::trim)
        .any(|p| matches!(p.to_ascii_lowercase().as_str(), "win" | "super" | "meta" | "cmd" | "lwin" | "rwin"))
}

/// Adds or removes the Windows key modifier of a combination.
#[must_use]
pub fn set_win(combo: &str, win: bool) -> String {
    let rest: Vec<&str> = combo
        .split('+')
        .map(str::trim)
        .filter(|p| !matches!(p.to_ascii_lowercase().as_str(), "win" | "super" | "meta" | "cmd" | "lwin" | "rwin"))
        .collect();
    if win { format!("win+{}", rest.join("+")) } else { rest.join("+") }
}

/// The commands bound to a key (a binding is a single command or a list).
#[must_use]
pub fn actions(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// The value of a binding (a plain string for one command).
#[must_use]
pub fn actions_value(commands: &[String]) -> Value {
    match commands {
        [one] => Value::String(one.clone()),
        many => Value::Array(many.iter().cloned().map(Value::String).collect()),
    }
}

/// What a key combination does in one application of a per-application binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEntry {
    /// The application receives the key combination itself.
    Pass,
    /// These commands run instead.
    Run(Vec<String>),
}

/// A hotkey binding: the same commands everywhere, or commands depending on the focused
/// application (`[hotkeys.bindings."alt+h"]` with `default` and `apps`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindingForm {
    /// The same commands in every application.
    Always(Vec<String>),
    /// Depends on the focused application.
    PerApp {
        /// Commands for all other applications (`None`: they receive the key).
        default: Option<Vec<String>>,
        /// Executable name → entry.
        apps: Vec<(String, AppEntry)>,
    },
}

/// Interprets a binding value (`None` if it has an unexpected shape; it is then edited as
/// TOML text).
#[must_use]
pub fn binding_form(v: &Value) -> Option<BindingForm> {
    match v {
        Value::String(_) | Value::Array(_) => Some(BindingForm::Always(actions(v))),
        Value::Table(t) => {
            if !t.keys().all(|k| k == "default" || k == "apps") {
                return None;
            }
            let default = t.get("default").map(actions);
            let mut apps = Vec::new();
            for (exe, entry) in t.get("apps").and_then(Value::as_table).into_iter().flatten() {
                let e = match entry.as_str() {
                    Some(s) if s.trim().eq_ignore_ascii_case("pass") || s.trim().eq_ignore_ascii_case("ignore") => {
                        AppEntry::Pass
                    }
                    _ => AppEntry::Run(actions(entry)),
                };
                apps.push((exe.clone(), e));
            }
            Some(BindingForm::PerApp { default, apps })
        }
        _ => None,
    }
}

/// The value of a binding.
#[must_use]
pub fn binding_value(form: &BindingForm) -> Value {
    match form {
        BindingForm::Always(commands) => actions_value(commands),
        BindingForm::PerApp { default, apps } => {
            let mut t = toml::Table::new();
            if let Some(d) = default {
                t.insert("default".into(), actions_value(d));
            }
            let mut a = toml::Table::new();
            for (exe, entry) in apps {
                let v = match entry {
                    AppEntry::Pass => Value::String("pass".into()),
                    AppEntry::Run(commands) => actions_value(commands),
                };
                a.insert(exe.clone(), v);
            }
            t.insert("apps".into(), Value::Table(a));
            Value::Table(t)
        }
    }
}

/// A short description of a binding for lists.
#[must_use]
pub fn binding_summary(form: &BindingForm) -> String {
    match form {
        BindingForm::Always(c) => c.join("; "),
        BindingForm::PerApp { default, apps } => {
            let d = default.as_ref().map_or_else(|| "pass".to_owned(), |c| c.join("; "));
            format!("{d} (+{} application specific)", apps.len())
        }
    }
}

/// Checks a command line with the parser the daemon uses.
pub fn check_command(text: &str) -> Result<(), String> {
    Command::parse(text).map(|_| ()).map_err(|e| e.to_string())
}

/// All commands.
#[must_use]
pub fn commands() -> &'static [CommandSpec] {
    COMMANDS
}

/// Commands matching a search text (name, category or description), best matches first.
#[must_use]
pub fn search(query: &str) -> Vec<&'static CommandSpec> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return COMMANDS.iter().collect();
    }
    let mut scored: Vec<(u8, &'static CommandSpec)> = COMMANDS
        .iter()
        .filter_map(|c| {
            let score = if c.name == q {
                0
            } else if c.name.starts_with(&q) {
                1
            } else if c.name.contains(&q) {
                2
            } else if c.description.to_lowercase().contains(&q) || c.category.to_lowercase().contains(&q) {
                3
            } else {
                return None;
            };
            Some((score, c))
        })
        .collect();
    scored.sort_by_key(|(s, c)| (*s, c.name));
    scored.into_iter().map(|(_, c)| c).collect()
}

/// The text inserted when a command is picked from the list: the name, followed by a space if
/// it takes arguments.
#[must_use]
pub fn template(spec: &CommandSpec) -> String {
    if spec.args.is_empty() { spec.name.to_owned() } else { format!("{} ", spec.name) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::config::{key_names, parse_hotkey};

    #[test]
    fn captured_combinations_are_valid_hotkeys() {
        let mods = Modifiers { alt: true, shift: true, ..Modifiers::NONE };
        assert_eq!(combo(Key::H, mods, false).as_deref(), Some("alt+shift+h"));
        assert_eq!(combo(Key::Enter, Modifiers::CTRL, true).as_deref(), Some("win+ctrl+enter"));
        assert_eq!(combo(Key::Exclamationmark, Modifiers::NONE, false), None);
        // Every key name produced by the mapping is understood by the configuration parser,
        // and the canonical form is kept.
        let names = key_names();
        for key in Key::ALL {
            if let Some(name) = key_name(*key) {
                assert!(names.contains(&name), "{name}");
                let c = combo(*key, Modifiers::ALT, true).unwrap();
                assert_eq!(parse_hotkey(&c).unwrap(), c);
            }
        }
    }

    #[test]
    fn win_toggle() {
        assert!(has_win("Win+Alt+H"));
        assert!(!has_win("alt+h"));
        assert_eq!(set_win("alt+h", true), "win+alt+h");
        assert_eq!(set_win("win+alt+h", false), "alt+h");
        assert_eq!(set_win("super + alt + h", false), "alt+h");
    }

    #[test]
    fn binding_values() {
        assert_eq!(actions(&Value::String("close".into())), ["close"]);
        let many = actions_value(&["focus left".into(), "retile".into()]);
        assert_eq!(actions(&many), ["focus left", "retile"]);
        assert_eq!(actions_value(&["close".into()]), Value::String("close".into()));
        assert!(actions(&Value::Integer(1)).is_empty());
    }

    #[test]
    fn per_application_bindings() {
        let v: Value = toml::from_str::<toml::Table>(
            "b = { default = \"focus left\", apps = { \"WindowsTerminal.exe\" = \"pass\", \"code.exe\" = [\"focus left\", \"retile\"] } }",
        )
        .unwrap()["b"]
            .clone();
        let form = binding_form(&v).unwrap();
        let BindingForm::PerApp { default, apps } = &form else { panic!("{form:?}") };
        assert_eq!(default.as_deref(), Some(&["focus left".to_owned()][..]));
        assert_eq!(apps[0], ("WindowsTerminal.exe".to_owned(), AppEntry::Pass));
        assert_eq!(apps[1].1, AppEntry::Run(vec!["focus left".into(), "retile".into()]));
        assert_eq!(binding_value(&form), v, "round trip");
        assert!(binding_summary(&form).contains("+2"));
        assert_eq!(binding_form(&Value::String("close".into())), Some(BindingForm::Always(vec!["close".into()])));
        let odd: Value = toml::from_str::<toml::Table>("b = { x = 1 }").unwrap()["b"].clone();
        assert_eq!(binding_form(&odd), None);
    }

    #[test]
    fn command_checks_and_search() {
        assert!(check_command("focus left").is_ok());
        assert!(check_command("move-to-workspace 2").is_ok());
        assert!(check_command("exec wt.exe").is_ok());
        assert!(check_command("focus nowhere").is_err());
        assert!(check_command("teleport").is_err());
        assert_eq!(search("focus-workspace")[0].name, "focus-workspace");
        assert!(search("FOCUS").iter().all(|c| {
            c.name.contains("focus")
                || c.description.to_lowercase().contains("focus")
                || c.category.to_lowercase() == "focus"
        }));
        assert!(search("scratchpad").iter().any(|c| c.name.contains("scratchpad")));
        assert_eq!(search("").len(), commands().len());
        let focus = commands().iter().find(|c| c.name == "focus").unwrap();
        assert_eq!(template(focus), "focus ");
        let retile = commands().iter().find(|c| c.name == "retile").unwrap();
        assert_eq!(template(retile), "retile");
    }
}
