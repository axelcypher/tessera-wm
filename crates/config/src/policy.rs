//! Runtime enforcement of settings locked by the machine policy.
//!
//! Keys set in `policy.toml` cannot be changed in the user file (the policy is merged last). Some
//! settings can also be changed at runtime with commands, e.g. `focus-follows-mouse enable` or
//! `container-padding 0 0 20`. [`locked_setting_for`] maps such commands to the configuration keys
//! they change, so that the daemon can refuse them while the key is locked.
//!
//! Commands that only change the arrangement of windows (`change-layout`, `toggle-float`, moving
//! and resizing windows, ...) are not settings and are never refused.

use tessera_core::Command;

/// The configuration keys (dotted paths) a command changes at runtime. Empty for commands that do
/// not change a setting.
#[must_use]
pub fn settings_changed_by(command: &Command) -> &'static [&'static str] {
    match command {
        Command::FocusFollowsMouse(_) | Command::ToggleFocusFollowsMouse => &["general.focus_follows_mouse"],
        Command::MouseFollowsFocus(_) | Command::ToggleMouseFollowsFocus => &["general.mouse_follows_focus"],
        Command::CrossMonitorMoveBehaviour(_) | Command::ToggleCrossMonitorMoveBehaviour => {
            &["general.cross_monitor_move"]
        }
        Command::ToggleWindowContainerBehaviour => &["general.new_window"],
        Command::ResizeDelta(_) => &["general.resize_delta"],
        // Per-workspace paddings override the global value, and they are part of `[[monitors]]`.
        Command::ContainerPadding(..) | Command::AdjustContainerPadding(..) => {
            &["layout.container_padding", "monitors"]
        }
        Command::WorkspacePadding(..) | Command::AdjustWorkspacePadding(..) => {
            &["layout.workspace_padding", "monitors"]
        }
        // The set and the names of the workspaces.
        Command::NewWorkspace(_) | Command::CloseWorkspace | Command::WorkspaceName(..) => {
            &["general.default_workspaces", "monitors"]
        }
        _ => &[],
    }
}

/// Whether the locked key `locked` covers the setting `setting` (the same key, a parent table or a
/// key inside it).
fn covers(locked: &str, setting: &str) -> bool {
    locked == setting
        || setting.strip_prefix(locked).is_some_and(|rest| rest.starts_with('.'))
        || locked.strip_prefix(setting).is_some_and(|rest| rest.starts_with('.'))
}

/// Returns the policy-locked key that `command` would change, if any.
///
/// `locked_keys` is [`crate::LoadedConfig::locked_keys`].
#[must_use]
pub fn locked_setting_for(command: &Command, locked_keys: &[String]) -> Option<String> {
    settings_changed_by(command)
        .iter()
        .find_map(|setting| locked_keys.iter().find(|locked| covers(locked, setting)))
        .cloned()
}

#[cfg(test)]
mod tests {
    use tessera_core::Direction;

    use super::*;

    fn locked(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| (*k).to_owned()).collect()
    }

    fn parse(text: &str) -> Command {
        Command::parse(text).unwrap()
    }

    #[test]
    fn locked_settings_refuse_their_commands() {
        let keys = locked(&[
            "general.focus_follows_mouse",
            "general.mouse_follows_focus",
            "general.resize_delta",
            "general.cross_monitor_move",
            "general.new_window",
            "layout.container_padding",
            "layout.workspace_padding",
        ]);
        for (text, key) in [
            ("focus-follows-mouse enable", "general.focus_follows_mouse"),
            ("toggle-focus-follows-mouse", "general.focus_follows_mouse"),
            ("mouse-follows-focus disable", "general.mouse_follows_focus"),
            ("toggle-mouse-follows-focus", "general.mouse_follows_focus"),
            ("resize-delta 10", "general.resize_delta"),
            ("cross-monitor-move-behaviour swap", "general.cross_monitor_move"),
            ("toggle-cross-monitor-move-behaviour", "general.cross_monitor_move"),
            ("toggle-window-container-behaviour", "general.new_window"),
            ("container-padding 0 0 20", "layout.container_padding"),
            ("adjust-container-padding increase 5", "layout.container_padding"),
            ("workspace-padding 0 0 20", "layout.workspace_padding"),
            ("adjust-workspace-padding decrease 5", "layout.workspace_padding"),
        ] {
            assert_eq!(locked_setting_for(&parse(text), &keys).as_deref(), Some(key), "{text}");
        }
    }

    #[test]
    fn unlocked_settings_and_other_commands_are_allowed() {
        let keys = locked(&["general.resize_delta", "hotkeys.bindings.alt+h", "rules"]);
        assert_eq!(locked_setting_for(&parse("focus-follows-mouse enable"), &keys), None);
        assert_eq!(locked_setting_for(&Command::Focus(Direction::Left), &keys), None);
        assert_eq!(locked_setting_for(&parse("change-layout bsp"), &keys), None);
        assert_eq!(locked_setting_for(&parse("exec notepad.exe"), &keys), None);
        assert_eq!(locked_setting_for(&parse("resize-delta 10"), &[]), None);
    }

    #[test]
    fn parent_tables_and_monitor_entries_lock_too() {
        assert_eq!(
            locked_setting_for(&parse("resize-delta 10"), &locked(&["general"])).as_deref(),
            Some("general"),
            "a locked parent table covers its keys"
        );
        assert_eq!(
            locked_setting_for(&parse("container-padding 0 1 4"), &locked(&["monitors"])).as_deref(),
            Some("monitors"),
            "per-workspace paddings are part of [[monitors]]"
        );
        assert_eq!(
            locked_setting_for(&parse("new-workspace music"), &locked(&["general.default_workspaces"])).as_deref(),
            Some("general.default_workspaces")
        );
        assert_eq!(
            locked_setting_for(&parse("resize-delta 10"), &locked(&["general.resize_delta_extra"])),
            None,
            "only whole path segments match"
        );
    }
}
