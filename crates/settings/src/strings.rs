//! User interface texts.
//!
//! All fixed texts of the interface are defined here so that a translation (e.g. German) can be
//! added by providing another set of constants. Labels of configuration keys are derived from
//! the key names ([`humanize`]) and their descriptions come from the schema (the documentation
//! comments of the configuration types).

#![allow(missing_docs)]

pub const APP_TITLE: &str = "Tessera Settings";

// Pages.
pub const PAGE_GENERAL: &str = "General";
pub const PAGE_LAYOUT: &str = "Layout & gaps";
pub const PAGE_MONITORS: &str = "Monitors & workspaces";
pub const PAGE_RULES: &str = "Rules / app placement";
pub const PAGE_HOTKEYS: &str = "Hotkeys";
pub const PAGE_APPEARANCE: &str = "Borders & effects";
pub const PAGE_BAR: &str = "Bar";
pub const PAGE_WALLPAPER: &str = "Wallpaper";
pub const PAGE_RGB: &str = "RGB lighting";
pub const PAGE_DAEMON: &str = "Daemon";
pub const PAGE_OTHER: &str = "Other settings";
pub const PAGE_ALL: &str = "All settings";
pub const PAGE_ADVANCED: &str = "Advanced (TOML)";

// Toolbar.
pub const SAVE: &str = "💾 Save";
pub const SAVE_HINT: &str = "Write tessera.toml (Ctrl+S). Comments and formatting are kept; a backup is written first.";
pub const SAVE_BLOCKED: &str = "Fix the errors listed below before saving.";
pub const DISCARD: &str = "Discard changes";
pub const DISCARD_HINT: &str =
    "Reload the file from disk and drop all unsaved changes (Undo brings them back; typed text is dropped).";
pub const UNDO: &str = "⟲";
pub const UNDO_HINT: &str = "Undo (Ctrl+Z)";
pub const REDO: &str = "⟳";
pub const REDO_HINT: &str = "Redo (Ctrl+Y)";
pub const MENU_FILE: &str = "File";
pub const OPEN_CONFIG_FOLDER: &str = "Open config folder";
pub const OPEN_LOGS: &str = "Open logs";
pub const IMPORT_KOMOREBI: &str = "Import from komorebi / yasb…";
pub const RELOAD_FROM_DISK: &str = "Reload from disk";
pub const RELOAD_FROM_DISK_HINT: &str = "Read tessera.toml and the machine configuration files again.";
pub const QUIT: &str = "Quit";
pub const UNSAVED: &str = "⏺ unsaved changes";
pub const NEW_FILE: &str = "new file (created on save)";

// Daemon status.
pub const DAEMON_RUNNING: &str = "Tessera is running";
pub const DAEMON_NOT_RUNNING: &str = "Tessera is not running";
pub const DAEMON_UNKNOWN: &str = "Checking Tessera…";
pub const DAEMON_UNREACHABLE: &str = "Tessera does not respond";
pub const START: &str = "▶ Start";
pub const STOP: &str = "■ Stop";
pub const START_HINT: &str = "Start tessera.exe (next to this program) in the background.";
pub const STOP_HINT: &str = "Stop Tessera; all windows are restored.";

// Field status.
pub const LOCKED: &str = "🔒";
pub const LOCKED_HINT: &str = "Locked by your administrator";
pub const LOCKED_LABEL: &str = "locked";
pub const PARTLY_LOCKED_LABEL: &str = "partly locked";
pub const PARTLY_LOCKED_HINT: &str = "Some values inside are set by your administrator's policy. The others can be \
                                      changed, but this cannot be replaced or removed as a whole.";
pub const MACHINE_LABEL: &str = "admin default";
pub const MACHINE: &str = "🏢";
pub const MACHINE_HINT: &str = "Default set by your administrator";
pub const RESET: &str = "↺";
pub const RESET_HINT: &str = "Remove from tessera.toml (use the default)";
pub const DEFAULT_SUFFIX: &str = "(default)";
pub const NOT_SET: &str = "not set";
pub const ADD: &str = "➕ Add";
pub const REMOVE_HINT: &str = "Remove";
pub const MOVE_UP_HINT: &str = "Move up";
pub const MOVE_DOWN_HINT: &str = "Move down";
pub const EDIT_AS_TOML: &str = "Edit as TOML";

// Problems.
pub const PROBLEMS: &str = "Problems";
pub const NO_PROBLEMS: &str = "✔ No problems";
pub const ERRORS: &str = "error(s)";
pub const WARNINGS: &str = "warning(s)";

// Dialogs.
pub const CLOSE_TITLE: &str = "Unsaved changes";
pub const CLOSE_TEXT: &str = "Save your changes to tessera.toml before closing?";
pub const CLOSE_TEXT_RAW: &str =
    "This includes the text typed into the TOML editor (Advanced), which was not applied yet.";
pub const SAVE_AND_CLOSE: &str = "Save and close";
pub const CLOSE_WITHOUT_SAVING: &str = "Close without saving";
pub const CANCEL: &str = "Cancel";
pub const RELOAD_TITLE: &str = "Reload from disk?";
pub const RELOAD_TEXT: &str = "Reloading drops your unsaved changes. Undo brings them back.";
pub const RELOAD_TEXT_RAW: &str = "Text typed into the TOML editor (Advanced) that was not applied is dropped.";
pub const RELOAD_CONFIRM: &str = "Reload (discard my changes)";
pub const CONFLICT_TITLE: &str = "The file was changed by another program";
pub const CONFLICT_TEXT: &str = "tessera.toml was modified on disk after it was loaded here. Choose how to continue:";
pub const CONFLICT_MERGE: &str = "Merge: apply my changes to the new file";
pub const CONFLICT_RELOAD: &str = "Reload: discard my changes";
pub const CONFLICT_OVERWRITE: &str = "Overwrite the other changes";
pub const EXTERNAL_CHANGE: &str = "tessera.toml was changed by another program.";
pub const EXTERNAL_RELOAD: &str = "Reload (discard my changes)";
pub const EXTERNAL_MERGE: &str = "Merge my changes into it";
pub const EXTERNAL_IGNORE: &str = "Keep editing (decide when saving)";
pub const PATCH_FAILED_TITLE: &str = "The file could not be updated in place";
pub const PATCH_FAILED_TEXT: &str = "Your changes could not be merged into the existing formatting of tessera.toml (this is a bug, please report it). \
     You can save a freshly formatted file instead; its comments are lost, the previous file is kept as tessera.toml.bak.";
pub const SAVE_REFORMATTED: &str = "Save reformatted file";

// Advanced page.
pub const RAW_INTRO: &str = "The complete tessera.toml. Changes made here replace the values of all other pages when you \
                             apply them; saving applies typed text first and keeps exactly this text.";
pub const RAW_APPLY: &str = "Apply text";
pub const RAW_REVERT: &str = "Revert text";
pub const RAW_SYNTAX_OK: &str = "✔ Valid TOML";
pub const RAW_IN_SYNC: &str = "The text shows the current values.";
pub const RAW_UNAPPLIED: &str = "Not applied yet: Apply text, or save (saving applies it first).";
pub const RAW_STALE: &str = "⚠ Values were changed on other pages after you started typing here. Applying this text \
                             replaces those changes; Revert text shows the current values.";

// Saving with text in the TOML editor.
pub const STALE_TITLE: &str = "Text in the TOML editor is out of date";
pub const STALE_TEXT: &str = "You typed into the TOML editor (Advanced) and changed values on other pages afterwards. \
                              Applying the text replaces those later changes.";
pub const STALE_APPLY: &str = "Apply the text and save";
pub const STALE_LEAVE: &str = "Save without the text (it stays in the editor)";
pub const NOTHING_TO_SAVE: &str = "Nothing to save: tessera.toml already has this content.";
pub const TEXT_INVALID: &str = "Not saved: the text in the TOML editor (Advanced) is not valid";
pub const WAIT_FOR_SAVE: &str = "Wait until saving has finished.";

// komorebi / yasb import.
pub const IMPORT_TITLE: &str = "Import from komorebi / yasb";
pub const IMPORT_INTRO: &str = "Converts komorebi.json, applications.json, whkdrc or komorebi.ahk and komorebi.bar.json, \
                                and a yasb bar (config.yaml with its styles.css). Nothing is written until you save.";
pub const IMPORT_YASB_HINT: &str = "The yasb bar is used instead of komorebi.bar.json. Without a styles.css, the one next to \
                                    config.yaml is used (yasb usually keeps both in %USERPROFILE%\\.config\\yasb).";
pub const IMPORT_PREVIEW: &str = "Preview";
pub const IMPORT_LOAD: &str = "Load into editor (replaces the current content)";
pub const IMPORT_LOADED: &str = "The imported configuration was loaded into the editor (Undo brings back the previous \
                                 content). Review it and save to write tessera.toml; the previous file is kept as tessera.toml.bak (the four versions before \
                                 it as tessera.toml.bak.1 to .bak.4).";

// Pages without daemon.
pub const NEEDS_DAEMON: &str = "Start Tessera to list the monitors and open windows.";
pub const REFRESH: &str = "⟳ Refresh";

/// A label for a configuration key: `focus_follows_mouse` → `Focus follows mouse`.
#[must_use]
pub fn humanize(key: &str) -> String {
    let words: Vec<String> = key
        .split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "fps" | "rgb" | "dpi" | "id" | "ui" => w.to_uppercase(),
            "ms" => "(ms)".to_owned(),
            "openrgb" => "OpenRGB".to_owned(),
            "exe" => "executable".to_owned(),
            other => other.to_owned(),
        })
        .collect();
    let mut text = words.join(" ");
    if let Some(first) = text.get(0..1) {
        let upper = first.to_uppercase();
        text.replace_range(0..1, &upper);
    }
    if text.is_empty() { key.to_owned() } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(humanize("focus_follows_mouse"), "Focus follows mouse");
        assert_eq!(humanize("duration_ms"), "Duration (ms)");
        assert_eq!(humanize("fps"), "FPS");
        assert_eq!(humanize("openrgb"), "OpenRGB");
        assert_eq!(humanize("alt+h"), "Alt+h");
        assert_eq!(humanize(""), "");
    }
}
