//! Hotkey bindings, binding modes (like i3/sway binding modes) and application specific
//! bindings (like whkd's `[ app : command ]` blocks).
//!
//! The engine decides which key combinations must be registered with the operating system in
//! the current mode and what a key press does. It is pure logic; the platform layer registers
//! the keys and reports presses.

use std::collections::BTreeMap;

use tessera_config::hotkey::{Binding, BindingAction, FocusedApp};
use tessera_config::{Hotkey, HotkeySettings};
use tessera_core::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Mode {
    bindings: BTreeMap<Hotkey, Binding>,
    exit: Vec<Hotkey>,
    oneshot: bool,
}

/// A key combination to register with the operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyBinding {
    /// The key combination.
    pub key: Hotkey,
    /// Holding the keys repeats the binding (all its commands are incremental, see
    /// [`Command::is_repeatable`]).
    pub repeat: bool,
}

/// What a key press did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Press {
    /// Commands to execute, in order.
    pub commands: Vec<Command>,
    /// The mode changed; the registered key set must be updated.
    pub mode_changed: bool,
    /// The focused application receives the key combination itself (application specific
    /// binding).
    pub pass_through: bool,
}

/// Resolves a binding for the focused application.
fn resolve(binding: &Binding, app: Option<FocusedApp<'_>>, mode_changed: bool) -> Press {
    match binding.for_focused(app) {
        BindingAction::Run(commands) => Press { commands: commands.to_vec(), mode_changed, pass_through: false },
        BindingAction::Pass => Press { commands: Vec::new(), mode_changed, pass_through: true },
    }
}

/// Whether holding the keys may repeat the binding: every command it can run is incremental
/// (passing the keys to the application repeats like the application expects).
fn repeatable(binding: &Binding) -> bool {
    let mut any = binding.passes_through();
    for c in binding.all_commands() {
        if !c.is_repeatable() {
            return false;
        }
        any = true;
    }
    any
}

/// Binding state machine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HotkeyEngine {
    enabled: bool,
    base: BTreeMap<Hotkey, Binding>,
    enter: BTreeMap<Hotkey, String>,
    modes: BTreeMap<String, Mode>,
    current: Option<String>,
}

fn parse_key(text: &str, errors: &mut Vec<String>) -> Option<Hotkey> {
    match text.parse::<Hotkey>() {
        Ok(k) => Some(k),
        Err(e) => {
            errors.push(format!("invalid hotkey '{text}': {e}"));
            None
        }
    }
}

impl HotkeyEngine {
    /// Builds the engine from the configuration. Invalid entries are skipped and described in
    /// the returned messages (the configuration validator reports them too).
    #[must_use]
    pub fn new(settings: &HotkeySettings) -> (Self, Vec<String>) {
        let mut errors = Vec::new();
        let mut engine = Self { enabled: settings.enabled, ..Self::default() };
        for (key, actions) in &settings.bindings {
            if let Some(k) = parse_key(key, &mut errors) {
                engine.base.insert(k, actions.clone());
            }
        }
        for (name, mode) in &settings.modes {
            let Some(enter) = parse_key(&mode.enter, &mut errors) else { continue };
            if engine.base.contains_key(&enter) || engine.enter.contains_key(&enter) {
                errors.push(format!("hotkey '{enter}' that enters mode '{name}' is already bound"));
                continue;
            }
            let mut bindings = BTreeMap::new();
            for (key, actions) in &mode.bindings {
                if let Some(k) = parse_key(key, &mut errors) {
                    bindings.insert(k, actions.clone());
                }
            }
            let exit: Vec<Hotkey> = mode.exit.iter().filter_map(|k| parse_key(k, &mut errors)).collect();
            if exit.is_empty() && !mode.oneshot {
                errors.push(format!("mode '{name}' has no exit key; 'escape' is used"));
            }
            engine.enter.insert(enter, name.clone());
            engine.modes.insert(name.clone(), Mode { bindings, exit, oneshot: mode.oneshot });
        }
        (engine, errors)
    }

    /// The active mode (`None` for the default bindings).
    #[must_use]
    pub fn mode(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// Key combinations that must be registered in the current state.
    #[must_use]
    pub fn active_keys(&self) -> Vec<Hotkey> {
        self.registrations().into_iter().map(|b| b.key).collect()
    }

    /// Key combinations that must be registered in the current state, with their repeat
    /// behaviour.
    #[must_use]
    pub fn registrations(&self) -> Vec<KeyBinding> {
        if !self.enabled {
            return Vec::new();
        }
        let mut keys: BTreeMap<Hotkey, bool> = BTreeMap::new();
        match self.current.as_ref().and_then(|m| self.modes.get(m)) {
            Some(mode) => {
                // A oneshot mode is left by the first press; repeating would run base bindings.
                for (k, binding) in &mode.bindings {
                    keys.insert(*k, !mode.oneshot && repeatable(binding));
                }
                for k in self.exit_keys(mode) {
                    keys.entry(k).or_insert(false);
                }
            }
            None => {
                for (k, binding) in &self.base {
                    keys.insert(*k, repeatable(binding));
                }
                for k in self.enter.keys() {
                    keys.entry(*k).or_insert(false);
                }
            }
        }
        keys.into_iter().map(|(key, repeat)| KeyBinding { key, repeat }).collect()
    }

    fn exit_keys(&self, mode: &Mode) -> Vec<Hotkey> {
        if mode.exit.is_empty() { "escape".parse::<Hotkey>().ok().into_iter().collect() } else { mode.exit.clone() }
    }

    /// Leaves the current mode (e.g. when the configuration is reloaded or the session locks).
    pub fn reset(&mut self) -> bool {
        self.current.take().is_some()
    }

    /// Whether any binding depends on the focused application (the caller only needs to look up
    /// the focused application then).
    #[must_use]
    pub fn has_app_bindings(&self) -> bool {
        let per_app = |b: &Binding| matches!(b, Binding::PerApp(_));
        self.base.values().any(per_app) || self.modes.values().any(|m| m.bindings.values().any(per_app))
    }

    /// Handles a key press while `app` (`None` if unknown) has the focus.
    pub fn press(&mut self, key: Hotkey, app: Option<FocusedApp<'_>>) -> Press {
        if !self.enabled {
            return Press::default();
        }
        let Some(mode_name) = self.current.clone() else {
            if let Some(binding) = self.base.get(&key) {
                return resolve(binding, app, false);
            }
            if let Some(name) = self.enter.get(&key) {
                tracing::debug!(mode = %name, "entering hotkey mode");
                self.current = Some(name.clone());
                return Press { mode_changed: true, ..Press::default() };
            }
            return Press::default();
        };
        let Some(mode) = self.modes.get(&mode_name) else {
            self.current = None;
            return Press { mode_changed: true, ..Press::default() };
        };
        // Bindings win over exit keys so that a mode may bind `enter` to a final command.
        if let Some(binding) = mode.bindings.get(&key) {
            let leave = mode.oneshot;
            let press = resolve(binding, app, leave);
            if leave {
                self.current = None;
            }
            return press;
        }
        if self.exit_keys(mode).contains(&key) {
            tracing::debug!(mode = %mode_name, "leaving hotkey mode");
            self.current = None;
            return Press { mode_changed: true, ..Press::default() };
        }
        Press::default()
    }
}

#[cfg(test)]
mod tests {
    use tessera_config::hotkey::HotkeyMode;

    use super::*;

    fn key(s: &str) -> Hotkey {
        s.parse().unwrap()
    }

    fn settings() -> HotkeySettings {
        let mut s = HotkeySettings::default();
        s.bindings.insert("alt+h".into(), serde_json::from_str("\"focus left\"").unwrap());
        s.bindings.insert("alt+1".into(), serde_json::from_str("[\"focus-workspace 0\"]").unwrap());
        let mut resize = HotkeyMode {
            enter: "alt+r".into(),
            exit: vec!["escape".into(), "enter".into()],
            oneshot: false,
            bindings: BTreeMap::new(),
        };
        resize.bindings.insert("h".into(), serde_json::from_str("\"resize-axis horizontal decrease\"").unwrap());
        s.modes.insert("resize".into(), resize);
        let mut once = HotkeyMode { enter: "alt+m".into(), exit: vec![], oneshot: true, bindings: BTreeMap::new() };
        once.bindings.insert("1".into(), serde_json::from_str("\"move-to-workspace 0\"").unwrap());
        s.modes.insert("move".into(), once);
        s
    }

    #[test]
    fn base_bindings_and_mode_switching() {
        let (mut e, errors) = HotkeyEngine::new(&settings());
        assert!(errors.is_empty(), "{errors:?}");
        let base = e.active_keys();
        assert!(base.contains(&key("alt+h")) && base.contains(&key("alt+r")) && base.contains(&key("alt+m")));
        assert!(!base.contains(&key("h")));

        assert_eq!(e.press(key("alt+h"), None).commands.len(), 1);
        let p = e.press(key("alt+r"), None);
        assert!(p.mode_changed && p.commands.is_empty());
        assert_eq!(e.mode(), Some("resize"));
        let keys = e.active_keys();
        assert!(keys.contains(&key("h")) && keys.contains(&key("escape")) && keys.contains(&key("enter")));
        assert!(!keys.contains(&key("alt+h")), "base bindings are inactive inside a mode");

        let p = e.press(key("h"), None);
        assert_eq!(p.commands.len(), 1);
        assert!(!p.mode_changed);
        assert_eq!(e.mode(), Some("resize"));
        // Unbound keys do nothing.
        assert_eq!(e.press(key("alt+h"), None), Press::default());
        let p = e.press(key("escape"), None);
        assert!(p.mode_changed);
        assert_eq!(e.mode(), None);
    }

    #[test]
    fn oneshot_modes_leave_after_one_command() {
        let (mut e, _) = HotkeyEngine::new(&settings());
        e.press(key("alt+m"), None);
        assert_eq!(e.mode(), Some("move"));
        assert!(e.active_keys().contains(&key("escape")), "a oneshot mode without exit keys still has escape");
        let p = e.press(key("1"), None);
        assert_eq!(p.commands.len(), 1);
        assert!(p.mode_changed);
        assert_eq!(e.mode(), None);
    }

    #[test]
    fn invalid_entries_are_reported_and_skipped() {
        let mut s = settings();
        s.bindings.insert("hyper+x".into(), serde_json::from_str("\"focus left\"").unwrap());
        let clash = HotkeyMode { enter: "alt+h".into(), exit: vec![], oneshot: false, bindings: BTreeMap::new() };
        s.modes.insert("clash".into(), clash);
        let (e, errors) = HotkeyEngine::new(&s);
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(!e.modes.contains_key("clash"));
    }

    #[test]
    fn disabled_engine_registers_nothing() {
        let mut s = settings();
        s.enabled = false;
        let (mut e, _) = HotkeyEngine::new(&s);
        assert!(e.active_keys().is_empty());
        assert_eq!(e.press(key("alt+h"), None), Press::default());
    }

    #[test]
    fn only_incremental_bindings_repeat() {
        let (mut e, _) = HotkeyEngine::new(&settings());
        let base = e.registrations();
        let get = |list: &[KeyBinding], k: &str| list.iter().find(|b| b.key == key(k)).unwrap().repeat;
        assert!(get(&base, "alt+h"), "focus left repeats");
        assert!(!get(&base, "alt+1"), "workspace switches do not repeat");
        assert!(!get(&base, "alt+r"), "mode entry keys do not repeat");
        e.press(key("alt+r"), None);
        let resize = e.registrations();
        assert!(get(&resize, "h"), "resizing repeats inside a mode");
        assert!(!get(&resize, "escape"));
        e.press(key("escape"), None);
        e.press(key("alt+m"), None);
        assert!(!get(&e.registrations(), "1"), "oneshot modes never repeat");
    }

    #[test]
    fn application_specific_bindings_pass_or_run() {
        let mut s = settings();
        s.bindings.insert(
            "alt+l".into(),
            serde_json::from_str(r#"{ "default": "focus right", "apps": { "term.exe": "pass" } }"#).unwrap(),
        );
        let (mut e, errors) = HotkeyEngine::new(&s);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(e.has_app_bindings());
        let p = e.press(key("alt+l"), Some(FocusedApp::exe("term.exe")));
        assert!(p.pass_through && p.commands.is_empty());
        let p = e.press(key("alt+l"), Some(FocusedApp::exe("other.exe")));
        assert!(!p.pass_through && p.commands.len() == 1);
        let p = e.press(key("alt+l"), None);
        assert_eq!(p.commands.len(), 1, "unknown application: default");
        let reg = e.registrations();
        assert!(reg.iter().find(|b| b.key == key("alt+l")).unwrap().repeat, "focus right and passing repeat");
    }

    #[test]
    fn application_bindings_match_the_file_description() {
        // whkd's application names ("Google Chrome") are file descriptions, not executables.
        let mut s = settings();
        s.bindings.insert(
            "alt+q".into(),
            serde_json::from_str(r#"{ "default": "close", "apps": { "Google Chrome": "pass", "Firefox": [] } }"#)
                .unwrap(),
        );
        let (mut e, _) = HotkeyEngine::new(&s);
        let chrome = FocusedApp::exe("chrome.exe").with_description(Some("Google Chrome"));
        let p = e.press(key("alt+q"), Some(chrome));
        assert!(p.pass_through && p.commands.is_empty(), "{p:?}");
        let p = e.press(key("alt+q"), Some(FocusedApp::exe("chrome.exe")));
        assert_eq!(p.commands, vec![Command::Close], "without the description only the executable name counts");
        let p = e.press(key("alt+q"), Some(FocusedApp::exe("firefox.exe").with_description(Some("Firefox"))));
        assert!(!p.pass_through && p.commands.is_empty(), "an empty list swallows the keys: {p:?}");
    }

    #[test]
    fn reset_leaves_the_mode() {
        let (mut e, _) = HotkeyEngine::new(&settings());
        e.press(key("alt+r"), None);
        assert!(e.reset());
        assert!(!e.reset());
        assert_eq!(e.mode(), None);
    }
}
