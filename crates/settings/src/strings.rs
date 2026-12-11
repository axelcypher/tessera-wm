//! User interface texts.
//!
//! All fixed texts of the interface are defined here so that a translation (e.g. German) can be
//! added by providing another set of constants. Labels of configuration keys are derived from
//! the key names ([`humanize`]) unless [`SETTINGS`] gives a label in everyday words and a short
//! help line; their descriptions come from the schema (the documentation comments of the
//! configuration types).

#![allow(missing_docs)]

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::keypath::{KeyPath, Seg};

pub const APP_TITLE: &str = "Tessera Settings";

// Pages.
pub const PAGE_GENERAL: &str = "General";
pub const PAGE_LAYOUT: &str = "Layout & gaps";
pub const PAGE_MONITORS: &str = "Monitors & workspaces";
pub const TAB_MONITORS: &str = "Monitors";
pub const PAGE_RULES: &str = "App rules";
pub const PAGE_HOTKEYS: &str = "Hotkeys";
pub const PAGE_APPEARANCE: &str = "Borders & effects";
pub const PAGE_BAR: &str = "Bar";
pub const PAGE_WALLPAPER: &str = "Wallpaper";
pub const PAGE_RGB: &str = "Lighting";
pub const PAGE_DEVICES: &str = "Devices";
pub const PAGE_DEVICE_LAYOUT: &str = "Device layout";
pub const PAGE_DAEMON: &str = "Tessera";
pub const PAGE_UPDATES: &str = "Updates";
pub const PAGE_CREDENTIALS: &str = "Credentials";
pub const PAGE_OTHER: &str = "Other settings";
pub const PAGE_ALL: &str = "All settings";
pub const PAGE_ADVANCED: &str = "Text editor";

// The areas: the tabs of the title bar.
pub const AREA_WINDOWS: &str = "Windows";
pub const AREA_LOOK: &str = "Look";
pub const AREA_RGB: &str = "RGB";
pub const AREA_SYSTEM: &str = "System";
pub const AREA_FILE: &str = "File";

// The window: title bar and page tabs.
pub const STATUS_RUNNING: &str = "Running";
pub const STATUS_STOPPED: &str = "Not running";
pub const STATUS_UNREACHABLE: &str = "Not responding";
pub const STATUS_CHECKING: &str = "Checking…";
pub const MORE_MENU: &str = "⋯";
pub const MORE_MENU_HINT: &str = "Folders, import, reload, quit";
pub const EDITED_FILE: &str = "The edited configuration file:";
pub const WINDOW_MINIMIZE: &str = "Minimize";
pub const WINDOW_MAXIMIZE: &str = "Maximize";
pub const WINDOW_RESTORE: &str = "Restore down";
pub const WINDOW_CLOSE: &str = "Close";

// The page layout.
pub const CRUMB_SEPARATOR: &str = "›";
pub const BACK_HINT: &str = "Back to the page (Alt+Left)";
pub const ONE_CHANGED: &str = "1 changed";
pub const CHANGED_HINT: &str = "Values that differ from the saved file:";
pub const SUMMARY_SEPARATOR: &str = " · ";
pub const LINK_ARROW: &str = "→";
pub const SETTINGS_SECTION: &str = "Settings";

// Start at sign-in: the scheduled task of "Running elevated" ({task}: its path, {tasks}: a list).
pub const AUTOSTART_TASK: &str =
    "The scheduled task {task} starts Tessera elevated when you sign in. Leave this switch off.";
pub const AUTOSTART_TASK_AND_SWITCH: &str = "The scheduled task {task} also starts Tessera, elevated, when you sign \
     in. With both, Tessera may start without administrator rights and then cannot manage elevated windows: turn \
     this switch off.";
pub const AUTOSTART_TASK_UNREADABLE: &str = "Scheduled tasks that cannot be read: {tasks}. If one of them starts \
     Tessera elevated when you sign in, leave this switch off.";

// Search.
pub const SEARCH_HINT: &str = "Search settings (Ctrl+F)";
pub const SEARCH_CLEAR: &str = "Clear the search (Esc)";
pub const SEARCH_NONE: &str = "No setting matches. Try another word, or a key name such as resize_delta.";
pub const SEARCH_MORE: &str = "More matches: type more of the name.";

// Toolbar.
pub const SAVE: &str = "Save";
pub const SAVE_HINT: &str = "Write tessera.toml (Ctrl+S). Comments and formatting are kept; a backup is written first.";
pub const SAVE_BLOCKED: &str = "Fix the errors listed below before saving.";
pub const DISCARD: &str = "Discard changes";
pub const DISCARD_HINT: &str =
    "Reload the file from disk and drop all unsaved changes (Undo brings them back; typed text is dropped).";
pub const UNDO: &str = "⟲";
pub const UNDO_HINT: &str = "Undo the last change (Ctrl+Z)";
pub const REDO: &str = "⟳";
pub const REDO_HINT: &str = "Redo (Ctrl+Y)";
pub const OPEN_CONFIG_FOLDER: &str = "Open config folder";
pub const OPEN_LOGS: &str = "Open logs";
pub const IMPORT_SETTINGS: &str = "Import settings…";
pub const IMPORT_SETTINGS_HINT: &str = "Load the settings of another window manager, hotkey program or bar into the editor (nothing is written until you save).";
pub const RELOAD_FROM_DISK: &str = "Reload from disk";
pub const RELOAD_FROM_DISK_HINT: &str = "Read tessera.toml and the machine configuration files again.";
pub const QUIT: &str = "Quit";
pub const UNSAVED: &str = "unsaved text";
pub const ONE_UNSAVED: &str = "1 unsaved";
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

// Start at sign-in (Daemon page).
pub const STARTUP: &str = "Startup";
pub const AUTOSTART: &str = "Start Tessera when I sign in";
pub const AUTOSTART_HELP: &str = "Only for your user account; no administrator rights needed. Takes effect right \
                                  away: it is a Windows setting, not part of tessera.toml. If Tessera starts \
                                  elevated through a scheduled task, leave this off.";
pub const AUTOSTART_FIX: &str = "Fix";
pub const AUTOSTART_FIX_HINT: &str =
    "Rewrite the entry so that it starts this installation with the configuration file these settings edit.";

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
pub const RESET: &str = "Reset";
pub const RESET_HINT: &str = "Remove from tessera.toml (use the default)";
pub const ROW_MENU: &str = "⋯";
pub const ROW_MENU_HINT: &str = "More actions";
pub const DEFAULT_SUFFIX: &str = "(default)";
pub const NOT_SET: &str = "not set";
/// The entry of a choice that lets another value be typed.
pub const OTHER_VALUE: &str = "Other value…";
pub const OTHER_VALUE_HINT: &str = "Type a value that is not in the list";
/// The units of a length (a bare number in the file is pixels, `"NN%"` percent).
pub const LENGTH_PX_HINT: &str = "Pixels (written as a bare number, e.g. 800)";
pub const LENGTH_PERCENT_HINT: &str = "Percent of the monitor's work area: of its width for x and width, of its height for y and height (written as \"50%\")";
/// Next to a length that a switch to pixels rounded: "rounded from 12.5".
pub const LENGTH_ROUNDED: &str = "rounded from";
pub const LENGTH_ROUNDED_HINT: &str =
    "Pixels are whole numbers. Switch back to % (or press Ctrl+Z) for the number before.";
/// Leaves the text field of "Other value…".
pub const BACK_TO_LIST: &str = "Back to list";
pub const BACK_TO_LIST_HINT: &str = "Choose from the list again";
/// The entry of a choice that is not set, followed by the value Tessera uses: "Default (bsp)".
pub const DEFAULT_LABEL: &str = "Default";
/// Added to a value of a choice that is not one of the listed ones.
pub const NOT_LISTED: &str = "not in the list";
/// The group of fields that are set but do not apply (e.g. keys of another RGB backend).
pub const NOT_USED: &str = "Set, but not used:";
pub const NOT_USED_REMOVE_HINT: &str = "Remove it from tessera.toml (it has no effect)";
pub const SUGGESTIONS_HINT: &str = "Pick a known value";
pub const ADD: &str = "➕ Add";
pub const REMOVE: &str = "Remove";
pub const MOVE_UP: &str = "Move up";
pub const MOVE_DOWN: &str = "Move down";
pub const DUPLICATE: &str = "Duplicate";
pub const MORE_OPTIONS: &str = "More options";
pub const MORE_OPTIONS_SHOW_HINT: &str = "Show more options";
pub const MORE_OPTIONS_HIDE_HINT: &str = "Hide these options";
/// The mark after the label of a field that must be set, and its tooltip.
pub const REQUIRED_MARK: &str = "*";
pub const REQUIRED_HINT: &str = "Required";
pub const REQUIRED_ONE_OF_HINT: &str = "Required: at least one of these conditions";
pub const EDIT_AS_TOML: &str = "Edit as TOML";

// App rules: stack groups.
pub const STACK_GROUP: &str = "Stack group";
pub const STACK_GROUP_HELP: &str = "Tiled windows of the same group share one stack on a workspace: a new window joins the \
                                    stack of the group instead of getting a tile of its own.";
// App rules: always on top.
pub const ALWAYS_ON_TOP: &str = "Always on top";
pub const ALWAYS_ON_TOP_HELP: &str = "On keeps the window above all others while Tessera manages it; off takes that away, also \
                                      when the app puts itself on top (dialogs follow their window). Not set: up to the app.";
// App rules: conditions.
pub const ADD_CONDITION_HINT: &str = "Another condition on the same property; all of them must match";
// App rules: app groups.
pub const GROUPS: &str = "Groups";
pub const ADD_APP: &str = "➕ Add app";
pub const NEW_GROUP: &str = "➕ New group";
pub const NEW_GROUP_NAME: &str = "New group";
pub const MAKE_GROUP: &str = "Make a group";
pub const ADD_TO_GROUP: &str = "Add to group…";
pub const SHOW_GROUP: &str = "Show group";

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
pub const INSTALLER_WAITS: &str = "An installer (e.g. a Tessera upgrade) asked to close the settings. They stay \
     open because you have unsaved changes: save them or close without saving, then retry in the installer.";
pub const SAVE_AND_CLOSE: &str = "Save and close";
pub const CLOSE_WITHOUT_SAVING: &str = "Close without saving";
pub const CANCEL: &str = "Cancel";
pub const RELOAD_TITLE: &str = "Reload from disk?";
pub const RELOAD_TEXT: &str = "Reloading drops your unsaved changes. Undo brings them back.";
pub const RELOAD_TEXT_RAW: &str =
    "Text typed into the TOML editor (Advanced) that was not applied is dropped; Undo does not bring it back.";
pub const RELOAD_CONFIRM: &str = "Reload (discard my changes)";
pub const CONFLICT_TITLE: &str = "The file was changed by another program";
pub const CONFLICT_TEXT: &str = "tessera.toml was modified on disk after it was loaded here. Choose how to continue:";
pub const CONFLICT_MERGE: &str = "Merge: apply my changes to the new file";
pub const CONFLICT_RELOAD: &str = "Reload: discard my changes";
pub const CONFLICT_OVERWRITE: &str = "Overwrite the other changes";
pub const EXTERNAL_CHANGE: &str = "tessera.toml was changed by another program.";
pub const EXTERNAL_RELOADED: &str =
    "tessera.toml was changed by another program and has been reloaded. Undo goes back to your version.";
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

// Import (the dialog of the ⋯ menu). No text names the programs the files come from.
pub const IMPORT_TITLE: &str = "Import settings";
pub const IMPORT_INTRO: &str = "Bring over the settings of the window manager, hotkey program or bar you used before. \
                                Tessera tells by their content what the files hold. Nothing is written until you save.";
pub const IMPORT_CHOOSE: &str = "Choose files…";
pub const IMPORT_CHOOSE_HINT: &str = "Choose one or more files; Tessera sorts them by what they hold";
pub const IMPORT_LOOK: &str = "Look in the usual places";
pub const IMPORT_LOOK_HINT: &str = "Look for settings files where those programs usually keep them";
pub const IMPORT_EMPTY: &str = "No files chosen yet.";
pub const IMPORT_NOTHING_FOUND: &str = "Nothing to import was found in the usual places. Choose the files instead.";
pub const IMPORT_FOUND: &str = "Found";
pub const IMPORT_CHANGE: &str = "Change…";
pub const IMPORT_CHANGE_HINT: &str = "Choose another file for this";
pub const IMPORT_USE_HINT: &str = "Import this (clear the tick to leave it out)";
pub const IMPORT_KIND_WINDOWS: &str = "Window settings";
pub const IMPORT_KIND_RULES: &str = "App rules";
pub const IMPORT_KIND_HOTKEYS: &str = "Hotkeys";
pub const IMPORT_KIND_BAR: &str = "Bar";
pub const IMPORT_KIND_STYLES: &str = "Bar styles";
pub const IMPORT_UNKNOWN_ONE: &str = "One file holds no settings Tessera can import; it was left out.";
pub const IMPORT_UNKNOWN_MANY: &str = "files hold no settings Tessera can import; they were left out.";
pub const IMPORT_PREVIEW: &str = "Preview";
pub const IMPORT_CONVERTING: &str = "Converting…";
pub const IMPORT_APPROXIMATED: &str = "Approximated";
pub const IMPORT_SKIPPED: &str = "Skipped";
pub const IMPORT_PROBLEMS: &str = "To check after loading";
pub const IMPORT_HOTKEYS_NOTE: &str =
    "Hotkeys were imported: stop the program that handled them so far, or turn off Tessera's hotkeys.";
pub const IMPORT_LOAD: &str = "Load into the editor";
pub const IMPORT_LOAD_HINT: &str = "Replaces the settings in the editor; nothing is written until you save (Undo brings \
                                    the previous settings back).";
pub const IMPORT_LOADED: &str = "The imported configuration was loaded into the editor (Undo brings back the previous \
                                 content). Review it and save to write tessera.toml; the previous file is kept as tessera.toml.bak (the four versions before \
                                 it as tessera.toml.bak.1 to .bak.4).";

// Hotkeys.
pub const RECORD_HINT: &str = "Record: press the key combination";
pub const CHOOSE_COMMAND: &str = "⏷";
pub const CHOOSE_COMMAND_HINT: &str = "Choose a command from the list";
pub const NEW_BINDING: &str = "New binding:";
pub const ADD_BINDING: &str = "Add binding";
pub const NEW_BINDING_KEYS: &str = "keys, e.g. alt+shift+h";
pub const NEW_BINDING_HINT: &str = "Type or record a key combination, type or choose a command, then Add binding.";
pub const NEW_BINDING_NEEDS_KEYS: &str = "Type or record a key combination.";
pub const NEW_BINDING_NEEDS_COMMAND: &str = "Type a command or choose one with ⏷.";

// Scene editor.
pub const NEW_LAYER: &str = "New layer:";
pub const ADD_LAYER: &str = "Add layer";
pub const NEW_LAYER_PLACEHOLDER: &str = "image file, e.g. C:\\Users\\me\\Pictures\\hills.png";
pub const NEW_LAYER_HINT: &str =
    "Type the path of a PNG or JPEG file, then Add layer, or drop image files onto this window.";
pub const NEW_LAYER_DROP: &str =
    "Adds a layer with this image (Enter). You can also drop image files onto this window.";
pub const ADD_COMMAND: &str = "Run another command after this one";
pub const PER_APP: &str = "Different commands per application";
pub const PER_APP_HINT: &str = "Run other commands in some applications, or let them receive the key";
pub const SAME_EVERYWHERE: &str = "Same command in all applications";
pub const SAME_EVERYWHERE_HINT: &str = "Drop the application specific entries";
pub const SAME_EVERYWHERE_DISABLED: &str = "Set a command for the other applications first";
pub const REMOVE_BINDING: &str = "Remove binding";
pub const RESTORE_BINDING: &str = "Restore the default binding";

// Pages without daemon.
pub const NEEDS_DAEMON: &str = "Start Tessera to list the monitors and open windows.";
pub const REFRESH: &str = "⟳ Refresh";

/// Labels in everyday words and short help lines for settings whose key name alone does not
/// explain them: (key, label, help). The key is shown on hover and in the search results.
pub const SETTINGS: &[(&str, &str, &str)] = &[
    // General: focus and mouse.
    ("general.focus_follows_mouse", "Focus follows the mouse", "The window under the mouse pointer gets the focus."),
    (
        "general.mouse_follows_focus",
        "Mouse follows the focus",
        "The mouse pointer moves to the window that gets the focus.",
    ),
    (
        "general.follow_activation",
        "Follow windows that activate themselves",
        "Switch to a window's workspace when it comes to the front by itself, e.g. after a click on a notification.",
    ),
    (
        "general.workspace_back_and_forth",
        "Switch back with the same workspace key",
        "Focusing the workspace that is already shown goes back to the previous one.",
    ),
    // General: new windows.
    (
        "general.new_window",
        "Add new windows as",
        "A tile of their own (create), or to the stack of the focused tile (append).",
    ),
    (
        "general.new_window_position",
        "Place new tiles",
        "At the end of the layout, after the focused tile or at the start.",
    ),
    (
        "general.new_window_monitor",
        "Monitor for new windows",
        "Without a placement rule: the focused monitor, or the monitor the window opened on.",
    ),
    // General: floating windows.
    (
        "general.float_override",
        "Float all windows",
        "Windows float unless a rule tiles or manages them; useful to tile only a few applications.",
    ),
    (
        "general.float_non_resizable",
        "Float windows of fixed size",
        "Windows that cannot be resized (mostly dialogs) float instead of being tiled.",
    ),
    // General: moving, resizing and hiding.
    (
        "general.cross_monitor_move",
        "Moving past the edge of a monitor",
        "Insert the window on the next monitor, swap it with a window there, or do nothing.",
    ),
    ("general.resize_delta", "Resize step (px)", "How far one resize command moves the edge of a window."),
    (
        "general.window_hiding",
        "Hide windows of other workspaces",
        "Hide removes them from the taskbar; minimize keeps them there.",
    ),
    // General: more options.
    (
        "general.global_work_area_offset",
        "Space kept free on every monitor",
        "Pixels at the edges of each monitor that tiled windows leave free, e.g. for another bar.",
    ),
    (
        "general.slow_start_delay_ms",
        "Delay for slow-starting applications (ms)",
        "How long Tessera waits before it checks the windows of applications with the slow-start rule option again.",
    ),
    (
        "general.unmanaged_window_operation",
        "Window commands while a dialog has the focus",
        "Do nothing (safe: close cannot hit the window behind the dialog), or act on the last tiled window.",
    ),
    ("general.default_workspaces", "Default workspaces", "Workspace names of monitors without an entry of their own."),
    // Layout.
    ("layout.default", "Default layout", "The layout of workspaces that do not choose one."),
    ("layout.container_padding", "Gap around each window (px)", "The space between two windows is twice this value."),
    (
        "layout.workspace_padding",
        "Gap at the monitor edges (px)",
        "The space between the windows and the edges of the monitor.",
    ),
    ("layout.smart_gaps", "No gaps around a single window", "A workspace with one window uses the whole monitor."),
    ("layout.scale_with_dpi", "Scale the gaps with the display scaling", "Gaps are then given in logical pixels."),
    (
        "layout.scrolling_columns",
        "Columns of the scrolling layout",
        "How many columns the scrolling layout shows at once.",
    ),
    (
        "layout.cycle",
        "Layouts to cycle through",
        "The layouts the cycle-layout command switches between, in this order.",
    ),
    // App rules.
    (
        "community_rules.enabled",
        "Use the community rules",
        "Download the community-maintained rules for applications with unusual windows regularly and apply them \
         below your own rules.",
    ),
    (
        "community_rules.interval_hours",
        "Check for a new version every (hours)",
        "Each check is one HTTPS request; an unchanged file is not downloaded again.",
    ),
    ("community_rules.url", "Download address", "The HTTPS address of the community list."),
    (
        "community_rules.exclude",
        "Excluded community entries",
        "Application names (as in the list below) or executables: no community rule applies to their windows, \
         also no class rule another entry shares with them.",
    ),
    // App rules: the editor of a rule (every rule of the list).
    ("rules[].action", "Action", "Float, tile, manage or ignore the window; not set: Tessera decides."),
    (
        "rules[].monitor",
        "Monitor",
        "The monitor the window is placed on: its index or the name of a [[monitors]] entry.",
    ),
    ("rules[].workspace", "Workspace", "The workspace the window is placed on: its name or index on that monitor."),
    (
        "rules[].enforce",
        "Apply the placement",
        "Only when the window opens (initial), or whenever it shows up elsewhere (always).",
    ),
    ("rules[].follow", "Switch to its workspace", "Show the workspace when the window opens there."),
    ("rules[].slot", "Position in the layout", "The tile the window gets: 0 is the main position."),
    ("rules[].stack", STACK_GROUP, STACK_GROUP_HELP),
    ("rules[].sticky", "On every workspace", "The window floats and stays visible on all workspaces of its monitor."),
    (
        "rules[].scratchpad",
        "Send to the scratchpad",
        "The window goes to the scratchpad when it opens; toggle-scratchpad shows it (with the geometry, if set).",
    ),
    ("rules[].titlebar", "Title bar", "Off removes the title bar while Tessera manages the window."),
    ("rules[].always_on_top", ALWAYS_ON_TOP, ALWAYS_ON_TOP_HELP),
    ("rules[].border", "Focus border", "Draw a focus border around this window."),
    ("rules[].transparency", "Transparent when unfocused", "Allow the transparency of unfocused windows for it."),
    ("rules[].options", "Compatibility options", "For applications with unusual windows, e.g. ones that start slowly."),
    (
        "rules[].geometry",
        "Fixed position and size",
        "For floating windows; sets action = \"float\" when no action is given.",
    ),
    ("scratchpad.width", "Width", "In pixels or percent of the work area's width (px / % next to it)."),
    ("scratchpad.height", "Height", "In pixels or percent of the work area's height (px / % next to it)."),
    ("scratchpad.monitor", "Monitor", "The monitor the scratchpad window is shown on. Not set: the focused monitor."),
    (
        "scratchpad.always_on_top",
        ALWAYS_ON_TOP,
        "Keeps the windows of the scratchpad above all others. An app rule's \"Always on top\" wins.",
    ),
    (
        "scratchpad.hide_on_focus_loss",
        "Hide when it loses the focus",
        "Hides the scratchpad window as soon as another window gets the focus (its own dialogs and popups do not count); toggle-scratchpad shows it again.",
    ),
    ("rules[].geometry.width", "Width", "In pixels or percent of the work area's width (px / % next to it)."),
    ("rules[].geometry.height", "Height", "In pixels or percent of the work area's height (px / % next to it)."),
    (
        "rules[].geometry.x",
        "Left",
        "From the left edge of the work area, in pixels or percent of its width; not set centres the window.",
    ),
    (
        "rules[].geometry.y",
        "Top",
        "From the top edge of the work area, in pixels or percent of its height; not set centres the window.",
    ),
    // App rules: window variants (not set: as the app).
    ("rules[].windows[].monitor", "Monitor", "Not set: the app's monitor."),
    ("rules[].windows[].workspace", "Workspace", "Not set: the app's workspace."),
    ("rules[].windows[].enforce", "Apply the placement", "Not set: as the app."),
    ("rules[].windows[].follow", "Switch to its workspace", "Show the workspace when the window opens there."),
    ("rules[].windows[].slot", "Position in the layout", "The tile the window gets: 0 is the main position."),
    ("rules[].windows[].stack", STACK_GROUP, STACK_GROUP_HELP),
    ("rules[].windows[].sticky", "On every workspace", "The window floats and stays visible on all workspaces."),
    ("rules[].windows[].scratchpad", "Send to the scratchpad", "The window goes to the scratchpad when it opens."),
    ("rules[].windows[].titlebar", "Title bar", "Off removes the title bar while Tessera manages the window."),
    ("rules[].windows[].always_on_top", ALWAYS_ON_TOP, ALWAYS_ON_TOP_HELP),
    ("rules[].windows[].border", "Focus border", "Draw a focus border around this window."),
    ("rules[].windows[].transparency", "Transparent when unfocused", "Allow the transparency of unfocused windows."),
    ("rules[].windows[].options", "Compatibility options", "In addition to the app's options."),
    ("rules[].windows[].geometry", "Fixed position and size", "For floating windows."),
    ("rules[].windows[].geometry.width", "Width", "In pixels or percent of the work area's width (px / % next to it)."),
    (
        "rules[].windows[].geometry.height",
        "Height",
        "In pixels or percent of the work area's height (px / % next to it).",
    ),
    ("rules[].windows[].geometry.x", "Left", "From the left edge of the work area; not set centres the window."),
    ("rules[].windows[].geometry.y", "Top", "From the top edge of the work area; not set centres the window."),
    (
        "rules[].windows_match",
        "Which variants apply",
        "Every matching variant in order (all), or only the first matching one (first).",
    ),
    // Monitors & workspaces.
    ("monitors[].name", "Name", "The name rules and the bar use for this monitor, e.g. monitor = \"left\"."),
    (
        "monitors[].work_area_offset",
        "Space kept free on this monitor",
        "Pixels at the edges of this monitor that tiled windows leave free.",
    ),
    ("monitors[].match.index", "Position", "The monitor's number from the left (0 is the leftmost)."),
    ("monitors[].match.id", "Device id contains", "A part of the device id; it stays the same across restarts."),
    ("monitors[].match.name", "Model name contains", "A part of the model name, e.g. DELL U2720Q."),
    ("monitors[].match.serial", "Serial number contains", "A part of the serial number (two monitors of one model)."),
    // Hotkeys.
    ("hotkeys.modes.<name>.oneshot", "Leave after one command", "The mode ends when one of its bindings ran."),
    // Borders & effects.
    (
        "border.implementation",
        "How borders are drawn",
        "System: the border colour of Windows 11 (no extra window). Overlay: drawn by Tessera, any width, also on \
         Windows 10.",
    ),
    ("border.width", "Border width (px)", "The width of overlay borders; the system border has a fixed width."),
    (
        "border.offset",
        "Distance from the window (px)",
        "The space between a window and its overlay border; negative values overlap the window.",
    ),
    ("border.style", "Corners of overlay borders", "Rounded, square, or as Windows draws them."),
    ("transparency.alpha", "Opacity of unfocused windows", "0 is invisible, 255 opaque."),
    (
        "transparency.mode",
        "Which windows become transparent",
        "All unfocused windows, all except those in front of another window, or floating windows with their own opacity.",
    ),
    (
        "transparency.floating_alpha",
        "Opacity of floating windows",
        "Used in the mode \"floating\"; 255 keeps unfocused floating windows opaque.",
    ),
    (
        "transparency.front_border",
        "Border for windows in front",
        "Colours the frame of unfocused windows that lie in front of another window (with transparency on; Windows 11 system border).",
    ),
    ("stackbar.mode", "Show the tabs", "When the tabs above stacked windows are shown."),
    ("stackbar.tab_width", "Tab width (px)", "The largest width of each tab above a stack; tabs get narrower to fit."),
    ("stackbar.gap", "Space between tabs (px)", "The gap between two tabs; clicks in it reach the window behind."),
    ("stackbar.corner_radius", "Corner radius (px)", "Rounds the upper corners of the tabs; 0 is square."),
    ("stackbar.show_icons", "Show program icons", "The icon of the program at the left of each tab."),
    // Bar: appearance.
    (
        "bar.reserve_space",
        "Keep windows clear of the bar",
        "Windows reserves the space of the bar, so tiled and maximized windows do not cover it.",
    ),
    (
        "bar.hide_on_fullscreen",
        "Hide during fullscreen applications",
        "The bar disappears while a game or a video runs in fullscreen on its monitor.",
    ),
    (
        "bar.backdrop",
        "Material behind the bar",
        "Blur, acrylic or mica behind a translucent background (a background colour with alpha).",
    ),
    ("bar.icon_font_family", "Icon font", "The font of the widget icons (Segoe Fluent Icons on Windows 11)."),
    ("bar.accent", "Accent colour", "The focused workspace and other active elements."),
    ("bar.muted", "Muted colour", "Empty workspaces, muted volume and separators."),
    ("bar.widget_background", "Widget background", "The background of each widget; not set: transparent."),
    ("bar.widget_hover_background", "Widget background under the mouse", "Not set: no hover effect."),
    // Daemon.
    (
        "daemon.log_level",
        "Log detail",
        "How much Tessera writes to its log; info is enough unless you report a problem.",
    ),
    ("daemon.log_retention_days", "Keep logs for (days)", "One log file per day; older ones are deleted."),
    (
        "daemon.restore_session",
        "Restore the windows after a restart",
        "Tessera puts the windows back on their workspaces when it starts again.",
    ),
    (
        "daemon.watch_config",
        "Apply changes of tessera.toml at once",
        "Tessera reloads the file when it changes, also after saving here.",
    ),
    ("daemon.tray_icon", "Tray icon", "An icon with a menu in the notification area."),
    (
        "daemon.notify_errors",
        "Notify about configuration errors",
        "A desktop notification when tessera.toml has errors.",
    ),
    ("daemon.start_bar", "Start the bar", "Tessera starts and watches tessera-bar; only with [bar] enabled = true."),
    (
        "daemon.start_fx",
        "Start the wallpaper and RGB service",
        "Tessera starts and watches tessera-fx; only while the wallpaper or the RGB lighting is on.",
    ),
    // RGB lighting.
    (
        "rgb.sample_monitor",
        "Sampled monitor",
        "The monitor whose wallpaper or picture the devices show; devices with canvas coordinates are placed on it.",
    ),
    (
        "rgb.off_when_idle",
        "Off while locked or asleep",
        "Turn the LEDs off while the session is locked or the displays sleep.",
    ),
    ("rgb.workspace_colors", "Workspace colours", "A colour flashes when you switch to the workspace of its position."),
    (
        "rgb.devices[].match",
        "Device to drive",
        "OpenRGB: a part of the controller name (not set: the name). USB devices: vid:pid or a part of the product \
         name (not set: the first suitable device).",
    ),
    (
        "rgb.devices[].zone",
        "Zone",
        "OpenRGB: one zone of the controller (not set: all of it). Gigabyte Fusion 2: an LED strip header or a fixed \
         zone of the board (not set: the fixed zones). WLED: a segment of the controller, by its name or number (not \
         set: the whole strip).",
    ),
    ("rgb.devices[].led_count", "LED count", "The number of LEDs (or, for Govee, the sampled points)."),
    (
        "rgb.devices[].layout_file",
        "QMK layout file",
        "The keyboard.json of the keyboard in the QMK sources: the key positions for SignalRGB's firmware module.",
    ),
    ("rgb.devices[].razer_device", "Razer device", "Which kind of Razer Chroma device this is."),
    ("rgb.devices[].layout", "LED shape", "How the LEDs are spread over the device's rectangle."),
    (
        "rgb.devices[].start_corner",
        "Start corner",
        "Ring shape: the corner of the first LED; the LEDs run clockwise from there (not set: top left).",
    ),
    ("rgb.devices[].reverse", "Reverse the LED order", "The last LED first (a strip that runs the other way)."),
    (
        "rgb.devices[].flip_x",
        "Mirror left ↔ right",
        "Mirror the LED positions inside the rectangle, e.g. for a device seen from behind.",
    ),
    ("rgb.devices[].flip_y", "Mirror top ↕ bottom", "Mirror the LED positions inside the rectangle."),
    ("rgb.devices[].brightness", "Brightness", "Multiplies the global brightness for this device."),
    ("rgb.devices[].gamma", "Gamma", "Gamma correction: higher values make dim colours darker."),
    (
        "rgb.devices[].white_point",
        "White balance",
        "The colour the device shows for pure white; use it to correct a bluish or reddish white.",
    ),
];

/// The label and the help line of a setting from [`SETTINGS`] (`key` as registered, e.g.
/// `general.resize_delta` or `rgb.devices[].led_count`).
#[must_use]
pub fn setting_text(key: &str) -> Option<(&'static str, &'static str)> {
    index().exact.get(key).copied()
}

/// One step of a key of [`SETTINGS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Key(&'static str),
    /// `<name>`: any entry of a map.
    AnyKey,
    /// `[]`: any element of a list.
    Index,
}

/// A key of [`SETTINGS`] as steps, with its label and help line.
type Entry = (Vec<Step>, &'static str, &'static str);

/// [`SETTINGS`] prepared for the lookups of every frame (P6v9-N6: a linear search per field,
/// twice per field and frame, cost more than anything else but drawing).
struct Index {
    exact: HashMap<&'static str, (&'static str, &'static str)>,
    /// The keys by their last step (`*` for keys that end with `<name>`).
    by_last: HashMap<&'static str, Vec<Entry>>,
}

fn steps(key: &'static str) -> Vec<Step> {
    let mut out = Vec::new();
    for part in key.split('.') {
        let mut name = part;
        let mut indices = 0;
        while let Some(rest) = name.strip_suffix("[]") {
            name = rest;
            indices += 1;
        }
        let name = name.trim_matches('"');
        out.push(if name == "<name>" { Step::AnyKey } else { Step::Key(name) });
        out.extend(std::iter::repeat_n(Step::Index, indices));
    }
    out
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut by_last: HashMap<&'static str, Vec<Entry>> = HashMap::new();
        for (key, label, help) in SETTINGS {
            exact.insert(*key, (*label, *help));
            let steps = steps(key);
            let last = match steps.iter().rev().find(|s| !matches!(s, Step::Index)) {
                Some(Step::Key(k)) => k,
                _ => "*",
            };
            by_last.entry(last).or_default().push((steps, *label, *help));
        }
        Index { exact, by_last }
    })
}

/// The label and the help line of [`SETTINGS`] for the value at `path`: registered for the path
/// itself, for every element of its list (`rgb.devices[].led_count`) or for every entry of its map
/// (`hotkeys.modes.<name>.oneshot`), the forms of the search index. A key written out wins over
/// `<name>`.
#[must_use]
pub fn setting_for(path: &KeyPath) -> Option<(&'static str, &'static str)> {
    let segs = path.segments();
    let last = segs.iter().rev().find_map(|s| match s {
        Seg::Key(k) => Some(k.as_str()),
        Seg::Index(_) => None,
    })?;
    let fits = |steps: &[Step]| {
        steps.len() == segs.len()
            && steps.iter().zip(segs).all(|(step, seg)| match (step, seg) {
                (Step::Key(k), Seg::Key(s)) => k == s,
                (Step::AnyKey, Seg::Key(_)) | (Step::Index, Seg::Index(_)) => true,
                _ => false,
            })
    };
    let index = index();
    [index.by_last.get(last), index.by_last.get("*")]
        .into_iter()
        .flatten()
        .flatten()
        .filter(|(steps, _, _)| fits(steps))
        .min_by_key(|(steps, _, _)| steps.iter().filter(|s| **s == Step::AnyKey).count())
        .map(|(_, label, help)| (*label, *help))
}

/// A label for a configuration key: `focus_follows_mouse` → `Focus follows mouse`.
#[must_use]
pub fn humanize(key: &str) -> String {
    let words: Vec<String> = key
        .split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "fps" | "rgb" | "dpi" | "id" | "ui" | "led" | "url" | "usb" => w.to_uppercase(),
            "leds" => "LEDs".to_owned(),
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

// Texts without the names of other programs.
// Not shown: the names the texts are checked for.
/// The programs whose names the settings never show (the client's decision of 14.11.2026): the
/// importer supports their files, but the interface names the settings by what they are.
const OTHER_PROGRAMS: [&str; 3] = ["komorebi", "yasb", "whkd"];

/// Whether `text` names one of the programs the import supports (case does not matter; also as
/// part of a word, e.g. `komorebic`). Every text the settings show must not.
pub(crate) fn names_other_programs(text: &str) -> bool {
    let lower = text.to_lowercase();
    OTHER_PROGRAMS.iter().any(|name| lower.contains(name))
}

/// The unset value of `community_rules.url`: its default address names a program.
pub const COMMUNITY_LIST: &str = "the community list";

// Not shown: the phrases that are replaced.
/// Phrases of the schema descriptions that name other programs, with the neutral wording the
/// settings show instead (the schema and the documentation keep the names). A space in a phrase
/// stands for any whitespace (the descriptions wrap their lines).
const NEUTRAL_HELP: &[(&str, &str)] = &[
    (
        "`[community_rules]`: komorebi's community application rules",
        "`[community_rules]`: community-maintained rules for applications with unusual windows",
    ),
    ("komorebi's community application rules", "the community-maintained rules for applications with unusual windows"),
    (" (or whkd's `\"ignore\"`)", " (or `\"ignore\"`)"),
    (" (like whkd's application specific bindings)", ""),
    (" as Task Manager shows it and whkd matches it", " as Task Manager shows it"),
    (" (komorebi `initial_workspace_rules`)", ""),
    (" (komorebi `workspace_rules`)", ""),
    ("komorebi's default, \"cloak\",", "Cloaking, which other window managers use by default,"),
    ("(disable when using whkd/AutoHotkey)", "(turn off when another program handles the hotkeys)"),
    (", like komorebi's `remove_titlebar_applications`", ""),
    ("Several komorebi options", "Several options of other window managers"),
    ("Accepted for komorebic compatibility", "Accepted so that imported settings stay valid"),
    ("Accepted for komorebi compatibility", "Accepted so that imported settings stay valid"),
    (" (komorebi's default)", ""),
];

/// Finds `phrase` in `text`, a space of the phrase matching any run of whitespace: the byte
/// range of the match.
fn find_phrase(text: &str, phrase: &str) -> Option<std::ops::Range<usize>> {
    let words: Vec<&str> = phrase.split(' ').collect();
    let lead = phrase.starts_with(' ');
    let first = words.iter().find(|w| !w.is_empty())?;
    let mut from = 0;
    while let Some(found) = text[from..].find(first) {
        let start = from + found;
        from = start + first.len();
        // The leading space of the phrase: whitespace before the first word.
        let begin = if lead {
            let before = text[..start].trim_end_matches(char::is_whitespace);
            if before.len() == start {
                continue;
            }
            before.len()
        } else {
            start
        };
        let mut at = start + first.len();
        let mut ok = true;
        for word in words.iter().skip_while(|w| w.is_empty()).skip(1) {
            let rest = &text[at..];
            let gap = rest.len() - rest.trim_start_matches(char::is_whitespace).len();
            if gap == 0 || !rest[gap..].starts_with(word) {
                ok = false;
                break;
            }
            at += gap + word.len();
        }
        if ok {
            return Some(begin..at);
        }
    }
    None
}

/// The phrases of [`NEUTRAL_HELP`] replaced in `text`.
fn neutral_phrases(text: &str) -> String {
    let mut out = text.to_owned();
    for (phrase, neutral) in NEUTRAL_HELP {
        while let Some(range) = find_phrase(&out, phrase) {
            out.replace_range(range, neutral);
        }
    }
    out
}

/// A help text of the schema (a description of a setting or of a choice) as the settings show
/// it: without the names of the programs the import supports. Used for every schema text the
/// settings show (see [`crate::backend::config::schema_json`]).
pub fn neutral_help(text: &str) -> std::borrow::Cow<'_, str> {
    if !names_other_programs(text) {
        return std::borrow::Cow::Borrowed(text);
    }
    let out = neutral_phrases(text);
    // A description written after this table: still no name (in plainer words).
    let out = if names_other_programs(&out) { crate::backend::config::neutral_text(&out) } else { out };
    std::borrow::Cow::Owned(out)
}

/// The string literals of the Rust `source` that name one of the programs the import supports
/// ([`names_other_programs`]), with their line numbers. Comments, identifiers, items marked
/// `#[cfg(test)]` (test code) and items after a comment `// Not shown: <why>` (the tables that
/// list the names to avoid them) are left out. Used by the tests that keep the names out of the
/// interface (this module's and the test over every page).
#[cfg(test)]
pub(crate) fn literals_naming_programs(source: &str) -> Vec<(usize, String)> {
    let bytes = source.as_bytes();
    let line_of = |at: usize| source[..at].matches('\n').count() + 1;
    let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    let (mut i, mut depth) = (0usize, 0usize);
    // The nesting depth at which an item marked `#[cfg(test)]` started (it is skipped).
    let mut skipping: Option<usize> = None;
    while i < bytes.len() {
        let rest = &source[i..];
        let after_ident = i > 0 && ident(bytes[i - 1]);
        if let Some(comment) = rest.strip_prefix("//") {
            if comment.trim_start().starts_with("Not shown:") {
                skipping = skipping.or(Some(depth));
            }
            i += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            i += rest.find("*/").map_or(rest.len(), |e| e + 2);
        } else if rest.starts_with("#[cfg(test)]") {
            skipping = skipping.or(Some(depth));
            i += "#[cfg(test)]".len();
        } else if !after_ident
            && let Some(raw) = rest.strip_prefix("br").or_else(|| rest.strip_prefix('r'))
            && let hashes = raw.len() - raw.trim_start_matches('#').len()
            && raw[hashes..].starts_with('"')
        {
            let open = rest.len() - raw.len() + hashes + 1;
            let close = format!("\"{}", "#".repeat(hashes));
            let end = rest[open..].find(&close).map_or(rest.len(), |e| open + e);
            if skipping.is_none() && names_other_programs(&rest[open..end]) {
                out.push((line_of(i), rest[open..end].to_owned()));
            }
            i += (end + close.len()).min(rest.len());
        } else if bytes[i] == b'"' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'"' {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            let text = &source[i + 1..j.min(bytes.len())];
            if skipping.is_none() && names_other_programs(text) {
                out.push((line_of(i), text.to_owned()));
            }
            i = j + 1;
        } else if bytes[i] == b'\'' {
            // A character literal ('"', '\'', '\u{..}') or a lifetime.
            if rest[1..].starts_with('\\') {
                i += rest[2..].find('\'').map_or(rest.len(), |e| e + 3);
            } else if let Some(c) = rest[1..].chars().next()
                && rest[1 + c.len_utf8()..].starts_with('\'')
            {
                i += 2 + c.len_utf8();
            } else {
                i += 1;
            }
        } else {
            match bytes[i] {
                b'{' | b'(' | b'[' => depth += 1,
                b'}' | b')' | b']' => {
                    depth = depth.saturating_sub(1);
                    if bytes[i] == b'}' && skipping == Some(depth) {
                        skipping = None;
                    }
                }
                b';' if skipping == Some(depth) => skipping = None,
                _ => {}
            }
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The interface code of the settings: the strings table and every module of the pages and
    /// dialogs, without the test-only files.
    fn ui_sources() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![dir.join("strings.rs")];
        let mut pages: Vec<_> = std::fs::read_dir(dir.join("ui"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                let name = p.file_name().unwrap().to_string_lossy();
                name.ends_with(".rs") && !name.starts_with("review_") && name != "test_support.rs"
            })
            .collect();
        pages.sort();
        files.extend(pages);
        files
            .into_iter()
            .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
            .collect()
    }

    /// Modules whose texts another change rewrites; remove an entry once that change is merged.
    const REWORDED_ELSEWHERE: &[&str] = &[];

    /// The descriptions of the commands (the command list of the hotkeys, the mouse actions of the
    /// bar) are shown through [`neutral_help`]: none names another program.
    #[test]
    fn command_descriptions_name_no_other_program() {
        for spec in tessera_core::command::COMMANDS {
            let shown = neutral_help(spec.description);
            assert!(!names_other_programs(&shown), "{}: {shown}", spec.name);
        }
    }

    /// No string literal of the interface names komorebi, yasb or whkd (case does not matter).
    #[test]
    fn no_literal_names_another_program() {
        let mut found = Vec::new();
        for (name, source) in ui_sources() {
            if REWORDED_ELSEWHERE.contains(&name.as_str()) {
                continue;
            }
            for (line, text) in literals_naming_programs(&source) {
                found.push(format!("{name}:{line}: {text:?}"));
            }
        }
        assert!(found.is_empty(), "texts that name other programs:\n{}", found.join("\n"));
    }

    #[test]
    fn the_scanner_skips_comments_identifiers_and_test_code() {
        let source = r##"
// komorebi in a comment
/* whkd in a block comment */
fn komorebi_files(yasb: u8) -> &'static str { let c = '"'; let q = '\''; "shown text" }
const A: &str = "Import from yasb";
const B: &str = r#"raw "whkd" text"#;
#[cfg(test)]
const ALL: [&str; 1] = ["komorebi in test code"];
const C: &str = "after the test item: KOMOREBI";
#[cfg(test)]
mod tests {
    fn f() { let s = "komorebi.json"; { "nested yasb" }; }
}
const D: &str = "a\"quoted\" yasb";
// Not shown: a table of the names.
const NAMES: [&str; 1] = ["whkd"];
"##;
        let found = literals_naming_programs(source);
        let texts: Vec<&str> = found.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(
            texts,
            ["Import from yasb", "raw \"whkd\" text", "after the test item: KOMOREBI", "a\\\"quoted\\\" yasb"]
        );
        assert_eq!(found[0].0, 5, "line numbers");
        assert!(names_other_programs("Komorebic") && !names_other_programs("the window manager"));
    }

    /// Every description of the schema as the settings show it (labels' tooltips, choices, help
    /// lines, search) and every help line of the strings table names none of the programs, and
    /// the neutral phrases cover all of the schema's descriptions (no fallback wording needed).
    #[test]
    fn schema_texts_are_neutral() {
        fn walk(v: &serde_json::Value, key: &str, out: &mut Vec<String>) {
            match v {
                serde_json::Value::Object(m) => m.iter().for_each(|(k, x)| walk(x, k, out)),
                serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, key, out)),
                serde_json::Value::String(t) if key == "description" || key == "title" => out.push(t.clone()),
                _ => {}
            }
        }
        let mut shown = Vec::new();
        walk(&crate::backend::config::schema_json(), "", &mut shown);
        assert!(shown.len() > 100, "the schema's descriptions were walked");
        for text in &shown {
            assert!(!names_other_programs(text), "{text}");
        }
        let mut raw = Vec::new();
        walk(&serde_json::from_str(&tessera_config::Config::json_schema()).unwrap(), "", &mut raw);
        let named: Vec<&String> = raw.iter().filter(|t| names_other_programs(t)).collect();
        assert!(named.len() >= 15, "the schema names the programs in {} descriptions", named.len());
        for text in named {
            let reworded = neutral_phrases(text);
            assert!(!names_other_programs(&reworded), "add a phrase to NEUTRAL_HELP for:\n{text}\n→ {reworded}");
            assert!(shown.contains(&reworded), "the settings show the reworded text");
        }
        for (key, label, help) in SETTINGS {
            assert!(!names_other_programs(label) && !names_other_programs(help), "{key}");
        }
    }

    #[test]
    fn neutral_help_rewords_wrapped_phrases() {
        assert_eq!(
            neutral_help("Keep it (`false` removes it, like komorebi's\n`remove_titlebar_applications`; more)."),
            "Keep it (`false` removes it; more)."
        );
        assert_eq!(neutral_help("Plain help."), "Plain help.");
        assert!(matches!(neutral_help("Plain help."), std::borrow::Cow::Borrowed(_)));
        // A text the table does not know yet still names no program.
        assert!(!names_other_programs(&neutral_help("Works like yasb's clock.")));
    }

    #[test]
    fn labels() {
        assert_eq!(humanize("focus_follows_mouse"), "Focus follows mouse");
        assert_eq!(humanize("duration_ms"), "Duration (ms)");
        assert_eq!(humanize("fps"), "FPS");
        assert_eq!(humanize("rgb_fps"), "RGB FPS");
        assert_eq!(humanize("openrgb"), "OpenRGB");
        assert_eq!(humanize("led_count"), "LED count");
        assert_eq!(humanize("leds"), "LEDs");
        assert_eq!(humanize("url"), "URL");
        assert_eq!(humanize("alt+h"), "Alt+h");
        assert_eq!(humanize(""), "");
    }

    #[test]
    fn labels_of_settings() {
        assert_eq!(setting_text("general.float_non_resizable").map(|t| t.0), Some("Float windows of fixed size"));
        assert_eq!(setting_text("general.nope"), None);
        for (key, label, help) in SETTINGS {
            assert!(!label.is_empty() && help.ends_with('.'), "{key}");
            assert_eq!(SETTINGS.iter().filter(|(k, _, _)| k == key).count(), 1, "{key} twice");
        }
    }
}
