//! Hotkey definitions: parsing of key combinations such as `alt+shift+h` into modifiers and a
//! Windows virtual-key code, plus the `[hotkeys]` configuration section.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tessera_core::Command;

/// Modifier keys of a hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Modifiers(u8);

impl Modifiers {
    /// No modifier.
    pub const NONE: Self = Self(0);
    /// The Alt key.
    pub const ALT: Self = Self(1);
    /// The Ctrl key.
    pub const CTRL: Self = Self(2);
    /// The Shift key.
    pub const SHIFT: Self = Self(4);
    /// The Windows key.
    pub const WIN: Self = Self(8);

    /// Whether all modifiers of `other` are set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The modifiers of both sets.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether no modifier is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The raw bits (ALT=1, CTRL=2, SHIFT=4, WIN=8 — identical to Win32 `MOD_*` values).
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0 as u32
    }
}

/// A key on the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    /// Windows virtual-key code.
    pub vk: u16,
    /// Canonical name.
    pub name: &'static str,
}

/// A key combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hotkey {
    /// Modifier keys that must be held.
    pub modifiers: Modifiers,
    /// The key that triggers the hotkey.
    pub key: Key,
}

/// Canonical key names, their Windows virtual-key codes and accepted aliases
/// (including whkd's `oem_*` names).
const KEYS: &[(&str, u16, &[&str])] = &[
    ("enter", 0x0D, &["return"]),
    ("space", 0x20, &[]),
    ("tab", 0x09, &[]),
    ("escape", 0x1B, &["esc"]),
    ("backspace", 0x08, &["back"]),
    ("delete", 0x2E, &["del"]),
    ("insert", 0x2D, &["ins"]),
    ("home", 0x24, &[]),
    ("end", 0x23, &[]),
    ("pageup", 0x21, &["prior", "page_up"]),
    ("pagedown", 0x22, &["next", "page_down"]),
    ("left", 0x25, &[]),
    ("up", 0x26, &[]),
    ("right", 0x27, &[]),
    ("down", 0x28, &[]),
    ("printscreen", 0x2C, &["print", "snapshot"]),
    ("pause", 0x13, &[]),
    ("numlock", 0x90, &[]),
    ("scrolllock", 0x91, &["scroll"]),
    ("semicolon", 0xBA, &["oem_1", ";"]),
    ("equal", 0xBB, &["oem_plus", "plus", "equals", "="]),
    ("comma", 0xBC, &["oem_comma", ","]),
    ("minus", 0xBD, &["oem_minus", "-"]),
    ("period", 0xBE, &["oem_period", "dot", "."]),
    ("slash", 0xBF, &["oem_2", "/"]),
    ("grave", 0xC0, &["oem_3", "backtick", "tilde", "`"]),
    ("bracketleft", 0xDB, &["oem_4", "lbracket", "["]),
    ("backslash", 0xDC, &["oem_5", "\\"]),
    ("bracketright", 0xDD, &["oem_6", "rbracket", "]"]),
    ("quote", 0xDE, &["oem_7", "apostrophe", "'"]),
    ("oem_102", 0xE2, &["intlbackslash"]),
    ("multiply", 0x6A, &["numpad_multiply"]),
    ("add", 0x6B, &["numpad_add"]),
    ("subtract", 0x6D, &["numpad_subtract"]),
    ("decimal", 0x6E, &["numpad_decimal"]),
    ("divide", 0x6F, &["numpad_divide"]),
    ("volume_mute", 0xAD, &["mute"]),
    ("volume_down", 0xAE, &[]),
    ("volume_up", 0xAF, &[]),
    ("media_next", 0xB0, &["media_next_track"]),
    ("media_prev", 0xB1, &["media_prev_track", "media_previous"]),
    ("media_stop", 0xB2, &[]),
    ("media_play_pause", 0xB3, &["play_pause"]),
];

const LETTERS: [&str; 26] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w",
    "x", "y", "z",
];
const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
const NUMPAD: [&str; 10] =
    ["numpad0", "numpad1", "numpad2", "numpad3", "numpad4", "numpad5", "numpad6", "numpad7", "numpad8", "numpad9"];
const FKEYS: [&str; 24] = [
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14", "f15", "f16", "f17",
    "f18", "f19", "f20", "f21", "f22", "f23", "f24",
];

impl Key {
    /// Looks up a key by name (case-insensitive, accepts aliases).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let n = name.trim().to_ascii_lowercase();
        if let Some(i) = LETTERS.iter().position(|l| *l == n) {
            return Some(Self { vk: 0x41 + i as u16, name: LETTERS[i] });
        }
        if let Some(i) = DIGITS.iter().position(|d| *d == n) {
            return Some(Self { vk: 0x30 + i as u16, name: DIGITS[i] });
        }
        if let Some(i) = NUMPAD.iter().position(|d| *d == n || d.replace("numpad", "num") == n) {
            return Some(Self { vk: 0x60 + i as u16, name: NUMPAD[i] });
        }
        if let Some(i) = FKEYS.iter().position(|f| *f == n) {
            return Some(Self { vk: 0x70 + i as u16, name: FKEYS[i] });
        }
        KEYS.iter()
            .find(|(canonical, _, aliases)| *canonical == n || aliases.contains(&n.as_str()))
            .map(|(c, vk, _)| Self { vk: *vk, name: c })
    }

    /// Looks up a key by virtual-key code.
    #[must_use]
    pub fn from_vk(vk: u16) -> Option<Self> {
        match vk {
            0x41..=0x5A => Some(Self { vk, name: LETTERS[usize::from(vk - 0x41)] }),
            0x30..=0x39 => Some(Self { vk, name: DIGITS[usize::from(vk - 0x30)] }),
            0x60..=0x69 => Some(Self { vk, name: NUMPAD[usize::from(vk - 0x60)] }),
            0x70..=0x87 => Some(Self { vk, name: FKEYS[usize::from(vk - 0x70)] }),
            _ => KEYS.iter().find(|(_, k, _)| *k == vk).map(|(c, vk, _)| Self { vk: *vk, name: c }),
        }
    }

    /// All canonical key names (for documentation and the settings UI).
    #[must_use]
    pub fn all_names() -> Vec<&'static str> {
        let mut v: Vec<&'static str> = Vec::new();
        v.extend(LETTERS);
        v.extend(DIGITS);
        v.extend(FKEYS);
        v.extend(NUMPAD);
        v.extend(KEYS.iter().map(|(c, _, _)| *c));
        v
    }
}

/// Error parsing a hotkey.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid hotkey '{input}': {reason}")]
pub struct HotkeyError {
    /// The text that was parsed.
    pub input: String,
    /// Why it is invalid.
    pub reason: String,
}

impl FromStr for Hotkey {
    type Err = HotkeyError;

    /// Parses `alt+shift+h`, `Ctrl + Alt + Enter`, `win+oem_4` etc.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |reason: &str| HotkeyError { input: s.to_owned(), reason: reason.to_owned() };
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(err("empty"));
        }
        // Split on '+' but allow a trailing literal '+' key ("ctrl++" is not supported; use "equal").
        let parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
        if parts.iter().any(|p| p.is_empty()) {
            return Err(err("empty component (write the plus key as 'equal' or 'oem_plus')"));
        }
        let (key_part, mod_parts) = parts.split_last().ok_or_else(|| err("empty"))?;
        let mut modifiers = Modifiers::NONE;
        for m in mod_parts {
            let flag = match m.to_ascii_lowercase().as_str() {
                "alt" | "lalt" | "ralt" | "menu" => Modifiers::ALT,
                "ctrl" | "control" | "lctrl" | "rctrl" => Modifiers::CTRL,
                "shift" | "lshift" | "rshift" => Modifiers::SHIFT,
                "win" | "super" | "meta" | "cmd" | "lwin" | "rwin" => Modifiers::WIN,
                other => return Err(err(&format!("unknown modifier '{other}' (expected alt, ctrl, shift or win)"))),
            };
            if modifiers.contains(flag) {
                return Err(err(&format!("modifier '{m}' given twice")));
            }
            modifiers = modifiers.union(flag);
        }
        let key = Key::from_name(key_part).ok_or_else(|| err(&format!("unknown key '{key_part}'")))?;
        Ok(Self { modifiers, key })
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (flag, name) in
            [(Modifiers::WIN, "win"), (Modifiers::CTRL, "ctrl"), (Modifiers::ALT, "alt"), (Modifiers::SHIFT, "shift")]
        {
            if self.modifiers.contains(flag) {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(self.key.name)
    }
}

/// One or more commands bound to a hotkey or bar action.
///
/// Written as a single command string or as an array of command strings. Deserialization is
/// implemented by hand so that the error of the command parser (e.g. "unknown command 'focuss'
/// (did you mean 'focus'?)") reaches the user instead of serde's generic "data did not match any
/// variant of untagged enum".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Actions {
    /// A single command.
    One(Command),
    /// Several commands executed in order.
    Many(Vec<Command>),
}

impl<'de> Deserialize<'de> for Actions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ActionsVisitor;

        impl<'de> serde::de::Visitor<'de> for ActionsVisitor {
            type Value = Actions;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a command such as \"focus left\" or an array of commands")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Actions, E> {
                Command::parse(v).map(Actions::One).map_err(|e| E::custom(e.message))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Actions, A::Error> {
                let mut commands = Vec::new();
                while let Some(text) = seq.next_element::<String>()? {
                    let command = Command::parse(&text).map_err(|e| {
                        serde::de::Error::custom(format!("command {} of the list: {}", commands.len() + 1, e.message))
                    })?;
                    commands.push(command);
                }
                Ok(Actions::Many(commands))
            }
        }

        deserializer.deserialize_any(ActionsVisitor)
    }
}

impl Actions {
    /// The commands in execution order.
    #[must_use]
    pub fn commands(&self) -> &[Command] {
        match self {
            Self::One(c) => std::slice::from_ref(c),
            Self::Many(v) => v,
        }
    }
}

/// What a hotkey does in a given application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum AppAction {
    /// `"pass"` (or whkd's `"ignore"`): the application receives the key combination itself.
    #[schemars(with = "String")]
    #[serde(serialize_with = "serialize_pass")]
    Pass,
    /// Commands executed instead.
    Run(Actions),
}

fn serialize_pass<S: serde::Serializer>(s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str("pass")
}

impl<'de> Deserialize<'de> for AppAction {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        if let toml::Value::String(s) = &value
            && (s.trim().eq_ignore_ascii_case("pass") || s.trim().eq_ignore_ascii_case("ignore"))
        {
            return Ok(Self::Pass);
        }
        Actions::deserialize(value).map(Self::Run).map_err(serde::de::Error::custom)
    }
}

/// A binding whose effect depends on the focused application (like whkd's application specific
/// bindings):
///
/// ```toml
/// [hotkeys.bindings."alt+h"]
/// default = "focus left"
/// apps = { "WindowsTerminal.exe" = "pass", "code.exe" = ["focus left", "retile"] }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppBindings {
    /// Commands for every application not listed in `apps`. Without it, the key combination is
    /// passed to those applications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Actions>,
    /// Executable name of the focused window (case-insensitive; `.exe` may be omitted) → commands,
    /// or `"pass"` to let the application receive the key combination.
    #[serde(default)]
    pub apps: BTreeMap<String, AppAction>,
}

/// What a hotkey binding does.
///
/// Written as a command, an array of commands, or a table with per-application entries
/// ([`AppBindings`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Binding {
    /// The same commands in every application.
    Always(Actions),
    /// Depends on the focused application.
    PerApp(AppBindings),
}

impl<'de> Deserialize<'de> for Binding {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        if matches!(value, toml::Value::Table(_)) {
            AppBindings::deserialize(value).map(Self::PerApp).map_err(serde::de::Error::custom)
        } else {
            Actions::deserialize(value).map(Self::Always).map_err(serde::de::Error::custom)
        }
    }
}

impl From<Actions> for Binding {
    fn from(actions: Actions) -> Self {
        Self::Always(actions)
    }
}

/// What a key press does in the focused application, see [`Binding::for_app`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingAction<'a> {
    /// Execute these commands.
    Run(&'a [Command]),
    /// Let the application receive the key combination.
    Pass,
}

/// Whether an executable name from a binding refers to `exe` (case-insensitive, `.exe` optional).
fn same_exe(pattern: &str, exe: &str) -> bool {
    let strip = |s: &str| {
        let s = s.trim();
        let lower = s.to_ascii_lowercase();
        if lower.ends_with(".exe") { lower[..lower.len() - 4].to_owned() } else { lower }
    };
    strip(pattern) == strip(exe)
}

impl Binding {
    /// The commands for applications without a specific entry (empty if those get the key).
    #[must_use]
    pub fn commands(&self) -> &[Command] {
        match self {
            Self::Always(a) => a.commands(),
            Self::PerApp(p) => p.default.as_ref().map_or(&[], Actions::commands),
        }
    }

    /// What a press does while a window of `exe` (the executable name, `None` if unknown) has the
    /// focus.
    #[must_use]
    pub fn for_app(&self, exe: Option<&str>) -> BindingAction<'_> {
        match self {
            Self::Always(a) => BindingAction::Run(a.commands()),
            Self::PerApp(p) => {
                let specific = exe.and_then(|exe| p.apps.iter().find(|(name, _)| same_exe(name, exe)));
                match specific {
                    Some((_, AppAction::Pass)) => BindingAction::Pass,
                    Some((_, AppAction::Run(a))) => BindingAction::Run(a.commands()),
                    None => p.default.as_ref().map_or(BindingAction::Pass, |a| BindingAction::Run(a.commands())),
                }
            }
        }
    }

    /// Every command the binding can run, in any application.
    pub fn all_commands(&self) -> impl Iterator<Item = &Command> {
        let (always, default, apps) = match self {
            Self::Always(a) => (Some(a), None, None),
            Self::PerApp(p) => (None, p.default.as_ref(), Some(&p.apps)),
        };
        always.into_iter().chain(default).flat_map(Actions::commands).chain(
            apps.into_iter().flat_map(|m| m.values()).flat_map(|a| match a {
                AppAction::Run(a) => a.commands(),
                AppAction::Pass => &[],
            }),
        )
    }

    /// Whether the key combination is passed to some applications.
    #[must_use]
    pub fn passes_through(&self) -> bool {
        match self {
            Self::Always(_) => false,
            Self::PerApp(p) => p.default.is_none() || p.apps.values().any(|a| *a == AppAction::Pass),
        }
    }
}

/// A modal set of bindings (like i3/sway binding modes), e.g. a "resize" mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HotkeyMode {
    /// Hotkey that enters the mode.
    pub enter: String,
    /// Hotkeys that leave the mode (default: escape and enter).
    #[serde(default = "default_exit")]
    pub exit: Vec<String>,
    /// Leave the mode after the first command.
    #[serde(default)]
    pub oneshot: bool,
    /// Key combination → command(s) while the mode is active.
    #[serde(default)]
    pub bindings: BTreeMap<String, Binding>,
}

fn default_exit() -> Vec<String> {
    vec!["escape".into(), "enter".into()]
}

/// The `[hotkeys]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct HotkeySettings {
    /// Register the built-in hotkeys (disable when using whkd/AutoHotkey).
    pub enabled: bool,
    /// Key combination → command(s), e.g. `"alt+h" = "focus left"`, or a table with
    /// per-application entries (see [`AppBindings`]).
    pub bindings: BTreeMap<String, Binding>,
    /// Binding modes by name (`[hotkeys.modes.<name>]`).
    pub modes: BTreeMap<String, HotkeyMode>,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self { enabled: true, bindings: BTreeMap::new(), modes: BTreeMap::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_display() {
        let h: Hotkey = "alt+shift+h".parse().unwrap();
        assert_eq!(h.modifiers, Modifiers::ALT.union(Modifiers::SHIFT));
        assert_eq!(h.key.vk, 0x48);
        assert_eq!(h.to_string(), "alt+shift+h");
        let h: Hotkey = "Shift + Win + Return".parse().unwrap();
        assert_eq!(h.to_string(), "win+shift+enter");
        let h: Hotkey = "alt + oem_4".parse().unwrap();
        assert_eq!(h.key.name, "bracketleft");
        assert_eq!("ctrl+f12".parse::<Hotkey>().unwrap().key.vk, 0x7B);
        assert_eq!("alt+numpad5".parse::<Hotkey>().unwrap().key.vk, 0x65);
        assert_eq!("h".parse::<Hotkey>().unwrap().modifiers, Modifiers::NONE);
    }

    #[test]
    fn errors() {
        assert!("".parse::<Hotkey>().is_err());
        assert!("alt+".parse::<Hotkey>().is_err());
        assert!("hyper+h".parse::<Hotkey>().is_err());
        assert!("alt+alt+h".parse::<Hotkey>().is_err());
        assert!("alt+nokey".parse::<Hotkey>().is_err());
    }

    #[test]
    fn vk_roundtrip() {
        for name in Key::all_names() {
            let k = Key::from_name(name).unwrap();
            assert_eq!(Key::from_vk(k.vk).unwrap(), k, "{name}");
        }
    }

    #[test]
    fn actions_deserialize() {
        let a: Actions = serde_json::from_str("\"focus left\"").unwrap();
        assert_eq!(a.commands().len(), 1);
        let a: Actions = serde_json::from_str("[\"move-to-workspace 1\", \"focus-workspace 1\"]").unwrap();
        assert_eq!(a.commands().len(), 2);
        assert!(serde_json::from_str::<Actions>("\"nonsense\"").is_err());
    }

    #[test]
    fn unknown_command_in_binding_has_helpful_message() {
        // M6: the message of the command parser must survive deserialization.
        let err = serde_json::from_str::<Actions>("\"focuss left\"").unwrap_err().to_string();
        assert!(err.contains("unknown command 'focuss'") && err.contains("did you mean 'focus'"), "{err}");
        let err = serde_json::from_str::<Actions>("[\"focus left\", \"moev right\"]").unwrap_err().to_string();
        assert!(err.contains("command 2 of the list") && err.contains("'moev'"), "{err}");
        let err = serde_json::from_str::<Actions>("5").unwrap_err().to_string();
        assert!(err.contains("a command such as"), "{err}");
        let cfg =
            crate::parse_str("[hotkeys.bindings]\n\"alt+h\" = \"focuss left\"\n", "test").unwrap_err().to_string();
        assert!(cfg.contains("did you mean 'focus'") && cfg.contains("line 2"), "{cfg}");
        let bar =
            crate::parse_str("[bar.widgets.clock]\non_click = \"tooggle-pause\"\n", "test").unwrap_err().to_string();
        assert!(bar.contains("unknown command 'tooggle-pause'"), "{bar}");
    }

    #[test]
    fn application_specific_bindings() {
        let text = r#"
[hotkeys.bindings]
"alt+j" = "focus down"
[hotkeys.bindings."alt+h"]
default = "focus left"
apps = { "WindowsTerminal.exe" = "pass", "code" = ["focus left", "retile"], "vim.exe" = "ignore" }
[hotkeys.bindings."alt+l"]
apps = { "firefox.exe" = "focus right" }
"#;
        let cfg: crate::Config = toml::from_str(text).unwrap();
        let b = &cfg.hotkeys.bindings;
        assert_eq!(b["alt+j"].for_app(Some("x.exe")), BindingAction::Run(&[Command::parse("focus down").unwrap()]));
        let h = &b["alt+h"];
        assert_eq!(h.for_app(Some("windowsterminal.EXE")), BindingAction::Pass, "case-insensitive");
        assert_eq!(h.for_app(Some("vim.exe")), BindingAction::Pass, "whkd's ignore");
        assert!(matches!(h.for_app(Some("Code.exe")), BindingAction::Run(c) if c.len() == 2), ".exe is optional");
        assert!(matches!(h.for_app(Some("other.exe")), BindingAction::Run(c) if c.len() == 1));
        assert!(matches!(h.for_app(None), BindingAction::Run(c) if c.len() == 1), "unknown application: default");
        assert_eq!(h.commands().len(), 1);
        assert!(h.passes_through());
        assert_eq!(h.all_commands().count(), 3);
        // Without a default, other applications receive the keys.
        assert_eq!(b["alt+l"].for_app(Some("other.exe")), BindingAction::Pass);
        assert!(b["alt+l"].commands().is_empty());
        // Round trip through the minimal TOML.
        let back: crate::Config = toml::from_str(&cfg.to_minimal_toml().unwrap()).unwrap();
        assert_eq!(back.hotkeys, cfg.hotkeys);
    }

    #[test]
    fn application_specific_binding_errors_are_precise() {
        let err =
            toml::from_str::<crate::Config>("[hotkeys.bindings.\"alt+h\"]\napps = { \"a.exe\" = \"focuss left\" }\n")
                .unwrap_err()
                .to_string();
        assert!(err.contains("focus"), "{err}");
        let err = toml::from_str::<crate::Config>("[hotkeys.bindings.\"alt+h\"]\nfoo = 1\n").unwrap_err().to_string();
        assert!(err.contains("foo"), "{err}");
    }
}
