//! Runtime enforcement of settings locked by the machine policy.
//!
//! Keys set in `policy.toml` cannot be changed in the user file (the policy is merged last). Many
//! settings can also be changed at runtime with commands, e.g. `focus-follows-mouse enable`,
//! `container-padding 0 0 20` or `float-rule exe app.exe`. [`settings_changed_by`] maps **every**
//! command to the configuration keys it changes, so that the daemon can refuse it while one of
//! them is locked ([`locked_setting_for`]).
//!
//! The rule: a command changes a setting when it changes a value the configuration file defines.
//!
//! * Global values (`general.*`) map to their key; so do the desktop icon commands
//!   (`hide-desktop-icons`, ... change what `desktop_icons.hidden` sets).
//! * Values of a workspace (`layout`, `flip`, `tiling`, paddings, its name, which monitor it is
//!   on, whether it exists) are part of `[[monitors]]`; where a global key provides the default
//!   for every workspace (`layout.default`, `layout.container_padding`,
//!   `layout.workspace_padding`, `general.default_workspaces`), that key counts too. `load` and
//!   `quick-load` restore workspace layouts and count as layout changes.
//! * Rules added at runtime (`float-rule`, `workspace-rule`, ...) are evaluated after the
//!   configured rules and would override them; `toggle-title-bars` switches off the rules'
//!   `titlebar = false`. Both change `rules`.
//! * Commands that arrange windows or act on a single window — focus, move, stack, resize,
//!   `toggle-float`, `toggle-monocle`, `manage`, `close`, switching workspaces, the scratchpad,
//!   `toggle-pause`, ... — do not change a setting and are never refused. Neither are commands
//!   that only remove what was added at runtime (`clear-workspace-rules`).
//!
//! The mapping is an exhaustive `match`: a new command does not compile until it is classified.

use tessera_core::Command;

/// The locked key that stands for "every setting": used when the policy exists but cannot be
/// read at all (see [`crate::load_from_with_fallback`]).
pub const ALL_SETTINGS: &str = "*";

const NONE: &[&str] = &[];
const RULES: &[&str] = &["rules"];
const MONITORS: &[&str] = &["monitors"];
const WORKSPACES: &[&str] = &["general.default_workspaces", "monitors"];
const LAYOUT: &[&str] = &["layout.default", "monitors"];
const CONTAINER_PADDING: &[&str] = &["layout.container_padding", "monitors"];
const WORKSPACE_PADDING: &[&str] = &["layout.workspace_padding", "monitors"];

/// The configuration keys (dotted paths) a command changes at runtime. Empty for commands that do
/// not change a setting (see the module documentation for the rule).
#[must_use]
pub const fn settings_changed_by(command: &Command) -> &'static [&'static str] {
    match command {
        // Global settings.
        Command::FocusFollowsMouse(_) | Command::ToggleFocusFollowsMouse => &["general.focus_follows_mouse"],
        Command::MouseFollowsFocus(_) | Command::ToggleMouseFollowsFocus => &["general.mouse_follows_focus"],
        Command::CrossMonitorMoveBehaviour(_) | Command::ToggleCrossMonitorMoveBehaviour => {
            &["general.cross_monitor_move"]
        }
        Command::ToggleWindowContainerBehaviour => &["general.new_window"],
        Command::ResizeDelta(_) => &["general.resize_delta"],
        Command::ToggleFloatOverride => &["general.float_override"],
        Command::GlobalWorkAreaOffset(_) => &["general.global_work_area_offset"],
        Command::MonitorWorkAreaOffset(..) => MONITORS,
        // The desktop icons: hiding them changes what `desktop_icons.hidden` sets.
        Command::ShowDesktopIcons | Command::HideDesktopIcons | Command::ToggleDesktopIcons => {
            &["desktop_icons.hidden"]
        }
        // Rules.
        Command::AddRule { .. } | Command::ToggleTitleBars => RULES,
        // Workspace values: the [[monitors]] entry and the global default they override.
        Command::ContainerPadding(..)
        | Command::AdjustContainerPadding(..)
        | Command::NamedWorkspaceContainerPadding(..) => CONTAINER_PADDING,
        Command::WorkspacePadding(..) | Command::AdjustWorkspacePadding(..) | Command::NamedWorkspacePadding(..) => {
            WORKSPACE_PADDING
        }
        Command::ChangeLayout(_)
        | Command::CycleLayout(_)
        | Command::WorkspaceLayout(..)
        | Command::NamedWorkspaceLayout(..)
        | Command::QuickLoad
        | Command::Load(_) => LAYOUT,
        Command::FlipLayout(_) | Command::ToggleTiling | Command::NamedWorkspaceTiling(..) => MONITORS,
        // The set of workspaces, their names and the monitor they are on.
        Command::NewWorkspace(_)
        | Command::CloseWorkspace
        | Command::WorkspaceName(..)
        | Command::MoveWorkspaceToMonitor(_)
        | Command::CycleMoveWorkspaceToMonitor(_)
        | Command::SwapWorkspacesWithMonitor(_) => WORKSPACES,
        // Arranging windows, acting on single windows, navigation and daemon commands.
        Command::Focus(_)
        | Command::Move(_)
        | Command::Stack(_)
        | Command::Unstack
        | Command::StackAll
        | Command::UnstackAll
        | Command::CycleStack(_)
        | Command::FocusStackWindow(_)
        | Command::CycleFocus(_)
        | Command::CycleMove(_)
        | Command::Promote
        | Command::PromoteFocus
        | Command::ResizeEdge(..)
        | Command::ResizeAxis(..)
        | Command::Balance
        | Command::ToggleFloat
        | Command::ToggleMonocle
        | Command::ToggleMaximize
        | Command::TogglePause
        | Command::ToggleSticky
        | Command::Retile
        | Command::Manage
        | Command::Unmanage
        | Command::Close
        | Command::Minimize
        | Command::FocusWorkspace(_)
        | Command::FocusWorkspaces(_)
        | Command::FocusNamedWorkspace(_)
        | Command::FocusLastWorkspace
        | Command::CycleWorkspace(_)
        | Command::MoveToWorkspace(_)
        | Command::SendToWorkspace(_)
        | Command::MoveToNamedWorkspace(_)
        | Command::SendToNamedWorkspace(_)
        | Command::CycleMoveToWorkspace(_)
        | Command::CycleSendToWorkspace(_)
        | Command::FocusMonitor(_)
        | Command::CycleMonitor(_)
        | Command::MoveToMonitor(_)
        | Command::SendToMonitor(_)
        | Command::CycleMoveToMonitor(_)
        | Command::CycleSendToMonitor(_)
        | Command::FocusMonitorWorkspace(..)
        | Command::MoveToMonitorWorkspace(..)
        | Command::SendToMonitorWorkspace(..)
        | Command::FocusMonitorAtCursor
        | Command::MoveToLastWorkspace
        | Command::SendToLastWorkspace
        | Command::ToggleLock
        | Command::ToggleWorkspaceLayer
        | Command::PromoteWindow(_)
        | Command::CycleStackIndex(_)
        | Command::ClearWorkspaceRules(..)
        | Command::ClearAllWorkspaceRules
        | Command::SendToScratchpad
        | Command::ToggleScratchpad
        | Command::FocusApp(_)
        | Command::FocusWindow(_)
        | Command::Exec(_)
        | Command::ReloadConfiguration
        | Command::Stop
        | Command::QuickSave
        | Command::Save(_) => NONE,
    }
}

/// Whether the locked key `locked` covers the setting `setting` (every setting, the same key, a
/// parent table or a key inside it).
fn covers(locked: &str, setting: &str) -> bool {
    locked == ALL_SETTINGS
        || locked == setting
        || setting.strip_prefix(locked).is_some_and(|rest| rest.starts_with('.'))
        || locked.strip_prefix(setting).is_some_and(|rest| rest.starts_with('.'))
}

/// Returns the policy-locked key that `command` would change, if any.
///
/// `locked_keys` is [`crate::LoadedConfig::runtime_locked_keys`] (the locked keys and the arrays
/// the policy appends to).
#[must_use]
pub fn locked_setting_for(command: &Command, locked_keys: &[String]) -> Option<String> {
    locked_setting_among(settings_changed_by(command), locked_keys)
}

/// Returns the policy-locked key that covers one of `settings` (dotted configuration keys), if
/// any. Used for requests of other services that change settings at runtime (the FX service).
#[must_use]
pub fn locked_setting_among(settings: &[&str], locked_keys: &[String]) -> Option<String> {
    settings.iter().find_map(|setting| locked_keys.iter().find(|locked| covers(locked, setting))).cloned()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tessera_core::Direction;
    use tessera_core::command::COMMANDS;

    use super::*;

    fn locked(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| (*k).to_owned()).collect()
    }

    fn parse(text: &str) -> Command {
        Command::parse(text).unwrap()
    }

    /// Every command of the command table, with an example and the settings it changes. A new
    /// command makes `every_command_is_classified` fail until it is added here (and to
    /// [`settings_changed_by`], whose `match` does not compile without it).
    const CLASSIFIED: &[(&str, &[&str])] = &[
        ("focus left", NONE),
        ("move left", NONE),
        ("stack left", NONE),
        ("unstack", NONE),
        ("stack-all", NONE),
        ("unstack-all", NONE),
        ("cycle-stack next", NONE),
        ("focus-stack-window 0", NONE),
        ("cycle-focus next", NONE),
        ("cycle-move next", NONE),
        ("promote", NONE),
        ("promote-focus", NONE),
        ("resize-edge left increase", NONE),
        ("resize-axis horizontal increase", NONE),
        ("balance", NONE),
        ("toggle-float", NONE),
        ("toggle-monocle", NONE),
        ("toggle-maximize", NONE),
        ("toggle-tiling", MONITORS),
        ("toggle-pause", NONE),
        ("toggle-sticky", NONE),
        ("toggle-focus-follows-mouse", &["general.focus_follows_mouse"]),
        ("toggle-mouse-follows-focus", &["general.mouse_follows_focus"]),
        ("toggle-cross-monitor-move-behaviour", &["general.cross_monitor_move"]),
        ("retile", NONE),
        ("manage", NONE),
        ("unmanage", NONE),
        ("close", NONE),
        ("minimize", NONE),
        ("focus-workspace 0", NONE),
        ("focus-workspaces 0", NONE),
        ("focus-named-workspace dev", NONE),
        ("focus-last-workspace", NONE),
        ("cycle-workspace next", NONE),
        ("move-to-workspace 0", NONE),
        ("send-to-workspace 0", NONE),
        ("move-to-named-workspace dev", NONE),
        ("send-to-named-workspace dev", NONE),
        ("cycle-move-to-workspace next", NONE),
        ("cycle-send-to-workspace next", NONE),
        ("focus-monitor 0", NONE),
        ("cycle-monitor next", NONE),
        ("move-to-monitor 0", NONE),
        ("send-to-monitor 0", NONE),
        ("cycle-move-to-monitor next", NONE),
        ("cycle-send-to-monitor next", NONE),
        ("focus-monitor-workspace 0 0", NONE),
        ("move-to-monitor-workspace 0 0", NONE),
        ("send-to-monitor-workspace 0 0", NONE),
        ("move-workspace-to-monitor 1", WORKSPACES),
        ("cycle-move-workspace-to-monitor next", WORKSPACES),
        ("focus-monitor-at-cursor", NONE),
        ("move-to-last-workspace", NONE),
        ("send-to-last-workspace", NONE),
        ("new-workspace music", WORKSPACES),
        ("close-workspace", WORKSPACES),
        ("workspace-name 0 0 web", WORKSPACES),
        ("swap-workspaces-with-monitor 1", WORKSPACES),
        ("change-layout bsp", LAYOUT),
        ("cycle-layout next", LAYOUT),
        ("flip-layout horizontal", MONITORS),
        ("workspace-layout 0 0 bsp", LAYOUT),
        ("adjust-container-padding increase 5", CONTAINER_PADDING),
        ("adjust-workspace-padding decrease 5", WORKSPACE_PADDING),
        ("container-padding 0 0 20", CONTAINER_PADDING),
        ("workspace-padding 0 0 20", WORKSPACE_PADDING),
        ("resize-delta 10", &["general.resize_delta"]),
        ("focus-follows-mouse enable", &["general.focus_follows_mouse"]),
        ("mouse-follows-focus disable", &["general.mouse_follows_focus"]),
        ("cross-monitor-move-behaviour swap", &["general.cross_monitor_move"]),
        ("toggle-window-container-behaviour", &["general.new_window"]),
        ("toggle-lock", NONE),
        ("toggle-workspace-layer", NONE),
        ("toggle-float-override", &["general.float_override"]),
        ("toggle-title-bars", RULES),
        ("promote-window left", NONE),
        ("cycle-stack-index next", NONE),
        ("named-workspace-layout dev bsp", LAYOUT),
        ("named-workspace-padding dev 0", WORKSPACE_PADDING),
        ("named-workspace-container-padding dev 0", CONTAINER_PADDING),
        ("named-workspace-tiling dev disable", MONITORS),
        ("global-work-area-offset 0 0 0 0", &["general.global_work_area_offset"]),
        ("monitor-work-area-offset 0 0 0 0 0", MONITORS),
        ("float-rule exe kiosk.exe", RULES),
        ("manage-rule exe kiosk.exe", RULES),
        ("ignore-rule exe kiosk.exe", RULES),
        ("identify-layered-application exe kiosk.exe", RULES),
        ("identify-tray-application exe kiosk.exe", RULES),
        ("workspace-rule exe kiosk.exe 0 1", RULES),
        ("named-workspace-rule exe kiosk.exe dev", RULES),
        ("initial-workspace-rule exe kiosk.exe 0 1", RULES),
        ("initial-named-workspace-rule exe kiosk.exe dev", RULES),
        ("clear-workspace-rules 0 0", NONE),
        ("clear-all-workspace-rules", NONE),
        ("send-to-scratchpad", NONE),
        ("toggle-scratchpad", NONE),
        ("focus-app firefox.exe", NONE),
        ("focus-window 0x1a2b", NONE),
        ("exec notepad.exe", NONE),
        ("reload-configuration", NONE),
        ("stop", NONE),
        ("quick-save", NONE),
        ("quick-load", LAYOUT),
        ("save layout.json", NONE),
        ("load layout.json", LAYOUT),
        ("show-desktop-icons", &["desktop_icons.hidden"]),
        ("hide-desktop-icons", &["desktop_icons.hidden"]),
        ("toggle-desktop-icons", &["desktop_icons.hidden"]),
    ];

    #[test]
    fn every_command_is_classified() {
        let classified: BTreeMap<&str, &[&str]> =
            CLASSIFIED.iter().map(|(text, keys)| (text.split_whitespace().next().unwrap_or_default(), *keys)).collect();
        let missing: Vec<&str> = COMMANDS.iter().map(|c| c.name).filter(|n| !classified.contains_key(n)).collect();
        assert!(missing.is_empty(), "commands without a decision in CLASSIFIED: {missing:?}");
        assert_eq!(classified.len(), COMMANDS.len(), "CLASSIFIED lists a command that does not exist");
        for (text, keys) in CLASSIFIED {
            assert_eq!(settings_changed_by(&parse(text)), *keys, "{text}");
            // Each setting the command changes refuses it when locked, and so does a lock of
            // every setting.
            for key in *keys {
                assert_eq!(locked_setting_for(&parse(text), &locked(&[key])).as_deref(), Some(*key), "{text}");
            }
            assert_eq!(
                locked_setting_for(&parse(text), &locked(&[ALL_SETTINGS])).is_some(),
                !keys.is_empty(),
                "{text}"
            );
        }
    }

    /// The table "Locked key → refused commands" in `docs/configuration.md` is generated from
    /// [`CLASSIFIED`]; regenerate it with `TESSERA_BLESS=1 cargo test -p tessera-config
    /// locked_keys_table`.
    #[test]
    fn locked_keys_table_in_the_docs_is_current() {
        const BEGIN: &str = "<!-- locked-commands:begin (generated by crates/config/src/policy.rs) -->\n";
        const END: &str = "<!-- locked-commands:end -->";
        let mut by_key: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (text, keys) in CLASSIFIED {
            let name = text.split_whitespace().next().unwrap_or_default();
            for key in *keys {
                by_key.entry(key).or_default().push(name);
            }
        }
        let mut table = String::from("| Locked key | Refused commands |\n|---|---|\n");
        for (key, mut names) in by_key {
            names.sort_unstable();
            names.dedup();
            let names: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
            table.push_str(&format!("| `{key}` | {} |\n", names.join(", ")));
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/configuration.md");
        let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let (before, rest) = text.split_once(BEGIN).expect("docs/configuration.md has the begin marker");
        let (_, after) = rest.split_once(END).expect("docs/configuration.md has the end marker");
        let expected = format!("{before}{BEGIN}{table}{END}{after}");
        if std::env::var_os("TESSERA_BLESS").is_some() {
            std::fs::write(&path, &expected).unwrap();
            return;
        }
        assert!(
            text == expected,
            "the locked key table in docs/configuration.md is outdated: run `TESSERA_BLESS=1 cargo test -p \
             tessera-config locked_keys_table`"
        );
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
            ("named-workspace-container-padding dev 0", "layout.container_padding"),
            ("workspace-padding 0 0 20", "layout.workspace_padding"),
            ("adjust-workspace-padding decrease 5", "layout.workspace_padding"),
            ("named-workspace-padding dev 0", "layout.workspace_padding"),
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
        assert_eq!(locked_setting_for(&parse("manage"), &keys), None, "acting on one window is not a setting");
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
        assert_eq!(
            locked_setting_for(&parse("change-layout rows"), &locked(&["layout"])).as_deref(),
            Some("layout"),
            "the whole [layout] table"
        );
    }
}
