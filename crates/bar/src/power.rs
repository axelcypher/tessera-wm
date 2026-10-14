//! The power menu: its entries (configurable with the power widget's `menu`) and how "sleep"
//! is done on the machine.
//!
//! Classic sleep (S3) is requested with `SetSuspendState`. Devices with Modern Standby (S0 low
//! power idle) have no S3; on them `SetSuspendState` fails or hibernates, so the bar turns the
//! display off instead, which is what lets Windows enter Modern Standby (P4-N11). Entries the
//! machine cannot do are shown disabled.

use tessera_config::bar::{PowerAction, PowerMenuItem};
use tessera_core::Command;

/// How the machine sleeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SleepMethod {
    /// Classic sleep (S3) with `SetSuspendState`.
    Suspend,
    /// Modern Standby: turning the display off lets Windows enter standby.
    DisplayOff,
    /// The machine cannot sleep (e.g. sleep is disabled by the firmware or a policy).
    Unavailable,
}

/// The sleep method for the power capabilities `SystemS3` (`s3`) and `AoAc` (`modern_standby`).
#[must_use]
pub const fn sleep_method(s3: bool, modern_standby: bool) -> SleepMethod {
    match (s3, modern_standby) {
        (true, _) => SleepMethod::Suspend,
        (false, true) => SleepMethod::DisplayOff,
        (false, false) => SleepMethod::Unavailable,
    }
}

/// What the machine can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Capabilities {
    /// How it sleeps.
    pub sleep: SleepMethod,
    /// It can hibernate (S4 supported and a hibernation file exists).
    pub hibernate: bool,
}

/// The text of a menu entry as Windows' menus take it (V2-N16): `&` marks the next character as
/// the entry's access key, so a literal `&` is doubled, and a tab separates the accelerator
/// column, so it becomes a space. "Restart & update" stays "Restart & update".
#[must_use]
pub fn menu_text(label: &str) -> String {
    label.replace('&', "&&").replace('\t', " ")
}

/// What an entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuRun {
    /// A separator line.
    Separator,
    /// A built-in action.
    Power(PowerAction),
    /// Tessera commands (run like the commands of a click).
    Commands(Vec<Command>),
}

/// One entry of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    /// Text (empty for a separator).
    pub label: String,
    /// What it does.
    pub run: MenuRun,
    /// The question asked before running it, if any.
    pub confirm: Option<String>,
    /// The machine can do it (otherwise it is shown disabled).
    pub enabled: bool,
}

/// The menu when the power widget has no `menu`.
pub const DEFAULT_MENU: [PowerAction; 6] = [
    PowerAction::Lock,
    PowerAction::Sleep,
    PowerAction::SignOut,
    PowerAction::Separator,
    PowerAction::Restart,
    PowerAction::ShutDown,
];

/// The default label of an action.
#[must_use]
pub const fn default_label(action: PowerAction) -> &'static str {
    match action {
        PowerAction::Lock => "Lock",
        PowerAction::Sleep => "Sleep",
        PowerAction::Hibernate => "Hibernate",
        PowerAction::SignOut => "Sign out",
        PowerAction::Restart => "Restart\u{2026}",
        PowerAction::ShutDown => "Shut down\u{2026}",
        PowerAction::DisplayOff => "Turn off the display",
        PowerAction::Separator => "",
    }
}

/// The default question of an action (only restart and shut down ask).
#[must_use]
pub const fn default_question(action: PowerAction) -> Option<&'static str> {
    match action {
        PowerAction::Restart => Some("Restart the computer now?"),
        PowerAction::ShutDown => Some("Shut down the computer now?"),
        _ => None,
    }
}

fn enabled(action: PowerAction, caps: &Capabilities) -> bool {
    match action {
        PowerAction::Sleep => caps.sleep != SleepMethod::Unavailable,
        PowerAction::Hibernate => caps.hibernate,
        _ => true,
    }
}

/// The entries of the menu for the widget's `menu` option (default: [`DEFAULT_MENU`]).
#[must_use]
pub fn menu(items: Option<&[PowerMenuItem]>, caps: &Capabilities) -> Vec<MenuEntry> {
    let builtin = |action: PowerAction, label: Option<&str>, confirm: Option<bool>| {
        let label = label.map(str::trim).filter(|l| !l.is_empty()).unwrap_or(default_label(action)).to_owned();
        let question = match confirm {
            Some(false) => None,
            Some(true) => Some(
                default_question(action)
                    .map_or_else(|| format!("{}?", label.trim_end_matches('\u{2026}')), str::to_owned),
            ),
            None => default_question(action).map(str::to_owned),
        };
        if action == PowerAction::Separator {
            return MenuEntry { label: String::new(), run: MenuRun::Separator, confirm: None, enabled: true };
        }
        MenuEntry { label, run: MenuRun::Power(action), confirm: question, enabled: enabled(action, caps) }
    };
    let Some(items) = items else {
        return DEFAULT_MENU.iter().map(|a| builtin(*a, None, None)).collect();
    };
    let mut entries: Vec<MenuEntry> = items
        .iter()
        .filter_map(|item| match item {
            PowerMenuItem::Action(a) => Some(builtin(*a, None, None)),
            PowerMenuItem::Entry(e) => match (&e.action, &e.command) {
                (Some(a), None) => Some(builtin(*a, e.label.as_deref(), e.confirm)),
                (None, Some(cmds)) => {
                    let label = e.label.as_deref().map(str::trim).filter(|l| !l.is_empty())?.to_owned();
                    let confirm =
                        e.confirm.unwrap_or(false).then(|| format!("{}?", label.trim_end_matches('\u{2026}')));
                    Some(MenuEntry { label, run: MenuRun::Commands(cmds.commands().to_vec()), confirm, enabled: true })
                }
                // Rejected by validation.
                _ => None,
            },
        })
        .collect();
    // No separators at the ends or next to each other.
    entries.dedup_by(|b, a| a.run == MenuRun::Separator && b.run == MenuRun::Separator);
    while entries.first().is_some_and(|e| e.run == MenuRun::Separator) {
        entries.remove(0);
    }
    while entries.last().is_some_and(|e| e.run == MenuRun::Separator) {
        entries.pop();
    }
    entries
}

#[cfg(test)]
mod tests {
    use tessera_config::bar::PowerMenuEntry;
    use tessera_config::hotkey::Actions;

    use super::*;

    const S3: Capabilities = Capabilities { sleep: SleepMethod::Suspend, hibernate: false };

    #[test]
    fn sleep_follows_the_power_capabilities() {
        assert_eq!(sleep_method(true, false), SleepMethod::Suspend);
        assert_eq!(sleep_method(true, true), SleepMethod::Suspend, "S3 wins when both are reported");
        assert_eq!(sleep_method(false, true), SleepMethod::DisplayOff, "Modern Standby");
        assert_eq!(sleep_method(false, false), SleepMethod::Unavailable);
    }

    /// V2-N16: `&` is shown, not taken as the access key marker.
    #[test]
    fn menu_texts_keep_ampersands() {
        assert_eq!(menu_text("Restart & update"), "Restart && update");
        assert_eq!(menu_text("A&&B\tC"), "A&&&&B C");
        assert_eq!(menu_text("Lock"), "Lock");
    }

    #[test]
    fn default_menu() {
        let m = menu(None, &S3);
        let labels: Vec<&str> = m.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(labels, ["Lock", "Sleep", "Sign out", "", "Restart\u{2026}", "Shut down\u{2026}"]);
        assert_eq!(m[4].confirm.as_deref(), Some("Restart the computer now?"));
        assert_eq!(m[0].confirm, None);
        assert!(m.iter().all(|e| e.enabled));
        let no_sleep = Capabilities { sleep: SleepMethod::Unavailable, hibernate: false };
        assert!(!menu(None, &no_sleep)[1].enabled, "shown disabled");
    }

    #[test]
    fn configured_menu() {
        let items = vec![
            PowerMenuItem::Action(PowerAction::Separator),
            PowerMenuItem::Entry(PowerMenuEntry {
                label: Some("Sperren".into()),
                action: Some(PowerAction::Lock),
                ..PowerMenuEntry::default()
            }),
            PowerMenuItem::Action(PowerAction::Separator),
            PowerMenuItem::Action(PowerAction::Separator),
            PowerMenuItem::Action(PowerAction::Hibernate),
            PowerMenuItem::Entry(PowerMenuEntry {
                label: Some("Firmware".into()),
                command: Some(Actions::One(Command::Exec("shutdown /r /fw /t 0".into()))),
                confirm: Some(true),
                ..PowerMenuEntry::default()
            }),
            PowerMenuItem::Entry(PowerMenuEntry {
                action: Some(PowerAction::ShutDown),
                confirm: Some(false),
                ..PowerMenuEntry::default()
            }),
            PowerMenuItem::Action(PowerAction::Separator),
        ];
        let m = menu(Some(&items), &S3);
        let labels: Vec<&str> = m.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(labels, ["Sperren", "", "Hibernate", "Firmware", "Shut down\u{2026}"], "separators tidied");
        assert!(!m[2].enabled, "no hibernation file");
        assert_eq!(m[3].run, MenuRun::Commands(vec![Command::Exec("shutdown /r /fw /t 0".into())]));
        assert_eq!(m[3].confirm.as_deref(), Some("Firmware?"));
        assert_eq!(m[4].confirm, None, "confirm = false");
    }
}
