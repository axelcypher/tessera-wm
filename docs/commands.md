# Command reference

<!-- Generated from crates/core/src/command.rs (COMMANDS); run
     `TESSERA_BLESS=1 cargo test -p tessera-core commands_reference` after changing it. -->

Commands are typed after `tesserac` (`tesserac focus left`), bound to hotkeys
(`"alt+h" = "focus left"`), used as bar click actions and sent over the IPC pipe
(`{"type": "command", "command": "focus left"}`). The syntax is komorebic's: a
`komorebic` prefix, komorebic's names and British/American spellings are accepted, and
`tesserac commands` prints this list.

`<a|b>` is one of the given values, `[x]` is optional, monitors and workspaces are
counted from 0. Arguments with spaces are quoted (`exec "C:\Program Files\app.exe"`).

## Focus

| Command | Arguments | Description |
|---|---|---|
| `focus` | `<left\|right\|up\|down>` | Focus the container in a direction (crosses monitors at the edge). |
| `move` | `<left\|right\|up\|down>` | Swap the focused container with its neighbour (moves to the next monitor at the edge). |
| `cycle-focus` | `<next\|previous>` | Focus the next/previous container. |
| `cycle-move` | `<next\|previous>` | Swap the focused container with the next/previous one. |
| `promote` |  | Move the focused container to the main position. |
| `promote-focus` |  | Focus the container in the main position. |
| `promote-window` | `<left\|right\|up\|down>` | Move the container in a direction to the main position and focus it. |

## Stacks

| Command | Arguments | Description |
|---|---|---|
| `stack` | `<left\|right\|up\|down>` | Move the focused window into the stack of the neighbouring container. |
| `unstack` |  | Move the focused window out of its stack into a new container. |
| `stack-all` |  | Stack all windows of the workspace into one container. |
| `unstack-all` |  | Give every window of the focused stack its own container. |
| `cycle-stack` | `<next\|previous>` | Cycle through the windows of the focused stack. |
| `focus-stack-window` | `<index>` | Focus a window of the focused stack by index. |
| `cycle-stack-index` | `<next\|previous>` | Move the focused window forward/backward in its stack. |

## Sizing

| Command | Arguments | Description |
|---|---|---|
| `resize-edge` | `<left\|right\|up\|down> <increase\|decrease>` | Move an edge of the focused container. |
| `resize-axis` | `<horizontal\|vertical> <increase\|decrease>` | Resize the focused container along an axis. |
| `balance` |  | Reset all layout ratios of the workspace. |

## Window

| Command | Arguments | Description |
|---|---|---|
| `toggle-float` |  | Toggle between tiled and floating. |
| `toggle-monocle` |  | Show only the focused container, using the whole work area. |
| `toggle-maximize` |  | Toggle native maximisation of the focused window. |
| `toggle-sticky` |  | Make the focused window visible on all workspaces. |
| `manage` |  | Force the foreground window to be managed, except click-through windows, drag images and windows smaller than 8 px (see the rule actions in configuration.md). |
| `unmanage` |  | Stop managing the focused window. |
| `close` |  | Close the focused window. |
| `minimize` |  | Minimize the focused window. |
| `toggle-lock` |  | Keep the focused container at its position when others are added or removed. |
| `toggle-workspace-layer` |  | Move focus between the tiling and the floating layer. |
| `focus-app` | `<exe>` | Focus the first window of an application, switching workspace if needed. |
| `focus-window` | `<handle>` | Focus a managed window by its handle (0x1a2b or decimal), switching workspace if needed. |

## Workspace

| Command | Arguments | Description |
|---|---|---|
| `toggle-tiling` |  | Enable/disable tiling on the focused workspace. |
| `focus-workspace` | `<index>` | Focus a workspace on the focused monitor. |
| `focus-workspaces` | `<index>` | Focus the workspace with this index on every monitor. |
| `focus-named-workspace` | `<name>` | Focus a workspace by name (on any monitor). |
| `focus-last-workspace` |  | Focus the previously focused workspace of the focused monitor. |
| `cycle-workspace` | `<next\|previous>` | Focus the next/previous workspace. |
| `move-to-workspace` | `<index>` | Move the focused window to a workspace and follow it. |
| `send-to-workspace` | `<index>` | Send the focused window to a workspace. |
| `move-to-named-workspace` | `<name>` | Move the focused window to a named workspace and follow it. |
| `send-to-named-workspace` | `<name>` | Send the focused window to a named workspace. |
| `cycle-move-to-workspace` | `<next\|previous>` | Move the focused window to the next/previous workspace. |
| `cycle-send-to-workspace` | `<next\|previous>` | Send the focused window to the next/previous workspace. |
| `move-to-last-workspace` |  | Move the focused window to the previously focused workspace and follow it. |
| `send-to-last-workspace` |  | Send the focused window to the previously focused workspace. |
| `new-workspace` | `[name]` | Add a workspace to the focused monitor. |
| `close-workspace` |  | Remove the focused workspace (its windows move to the previous workspace). |
| `workspace-name` | `<monitor> <workspace> <name>` | Rename a workspace. |
| `named-workspace-tiling` | `<name> <enable\|disable>` | Enable/disable tiling on a named workspace. |

## Global

| Command | Arguments | Description |
|---|---|---|
| `toggle-pause` |  | Pause/resume all window management. |
| `toggle-focus-follows-mouse` |  | Toggle focus follows mouse. |
| `toggle-mouse-follows-focus` |  | Toggle mouse follows focus. |
| `toggle-cross-monitor-move-behaviour` |  | Toggle between insert and swap when moving across monitors. |
| `retile` |  | Re-apply all window positions. |
| `resize-delta` | `<px>` | Set the number of pixels a resize command moves an edge. |
| `focus-follows-mouse` | `<enable\|disable>` | Enable or disable focus follows mouse. |
| `mouse-follows-focus` | `<enable\|disable>` | Enable or disable mouse follows focus. |
| `cross-monitor-move-behaviour` | `<insert\|swap\|no-op>` | Set what moving past a monitor edge does. |
| `toggle-window-container-behaviour` |  | Toggle whether new windows get their own container or are stacked. |
| `toggle-float-override` |  | Toggle whether new windows float unless a rule says otherwise. |
| `toggle-title-bars` |  | Switch the removal of title bars (rules with titlebar = false) off and on. |
| `global-work-area-offset` | `<left> <top> <right> <bottom>` | Reserve space at the screen edges of every monitor (until the next reload). |
| `exec` | `<command line>` | Launch a program. |
| `reload-configuration` |  | Reload the configuration file. |
| `stop` |  | Stop Tessera and restore all windows. |
| `quick-save` |  | Save the layout state of all workspaces. |
| `quick-load` |  | Restore the layout state saved by quick-save. |
| `save` | `<path>` | Save the layout state to a file. |
| `load` | `<path>` | Load the layout state from a file. |

## Monitor

| Command | Arguments | Description |
|---|---|---|
| `focus-monitor` | `<index>` | Focus a monitor. |
| `cycle-monitor` | `<next\|previous>` | Focus the next/previous monitor. |
| `move-to-monitor` | `<index>` | Move the focused window to a monitor and follow it. |
| `send-to-monitor` | `<index>` | Send the focused window to a monitor. |
| `cycle-move-to-monitor` | `<next\|previous>` | Move the focused window to the next/previous monitor. |
| `cycle-send-to-monitor` | `<next\|previous>` | Send the focused window to the next/previous monitor. |
| `focus-monitor-workspace` | `<monitor> <workspace>` | Focus a workspace on a monitor. |
| `move-to-monitor-workspace` | `<monitor> <workspace>` | Move the focused window to a workspace on a monitor and follow it. |
| `send-to-monitor-workspace` | `<monitor> <workspace>` | Send the focused window to a workspace on a monitor. |
| `move-workspace-to-monitor` | `<index>` | Move the focused workspace to another monitor. |
| `cycle-move-workspace-to-monitor` | `<next\|previous>` | Move the focused workspace to the next/previous monitor. |
| `focus-monitor-at-cursor` |  | Focus the monitor under the mouse cursor. |
| `swap-workspaces-with-monitor` | `<index>` | Swap the focused workspaces of two monitors. |
| `monitor-work-area-offset` | `<monitor> <left> <top> <right> <bottom>` | Reserve space at the edges of one monitor (until the next reload). |

## Layout

| Command | Arguments | Description |
|---|---|---|
| `change-layout` | `<layout>` | Change the layout of the focused workspace. |
| `cycle-layout` | `<next\|previous>` | Cycle through the configured layouts. |
| `flip-layout` | `<horizontal\|vertical\|horizontal-and-vertical>` | Mirror the layout. |
| `workspace-layout` | `<monitor> <workspace> <layout>` | Set the layout of any workspace. |
| `adjust-container-padding` | `<increase\|decrease> <px>` | Change the container padding of the workspace. |
| `adjust-workspace-padding` | `<increase\|decrease> <px>` | Change the workspace padding of the workspace. |
| `container-padding` | `<monitor> <workspace> <px>` | Set the container padding of a workspace. |
| `workspace-padding` | `<monitor> <workspace> <px>` | Set the workspace padding of a workspace. |
| `named-workspace-layout` | `<name> <layout>` | Set the layout of a workspace by name. |
| `named-workspace-padding` | `<name> <pixels>` | Set the workspace padding of a workspace by name. |
| `named-workspace-container-padding` | `<name> <pixels>` | Set the container padding of a workspace by name. |

## Rules

| Command | Arguments | Description |
|---|---|---|
| `float-rule` | `<exe\|class\|title\|path> <id>` | Float matching windows (runtime rule). |
| `manage-rule` | `<exe\|class\|title\|path> <id>` | Always manage matching windows (runtime rule). |
| `ignore-rule` | `<exe\|class\|title\|path> <id>` | Never manage matching windows (runtime rule). |
| `identify-layered-application` | `<exe\|class\|title\|path> <id>` | Allow layered windows of an application to be managed (runtime rule). |
| `identify-tray-application` | `<exe\|class\|title\|path> <id>` | Accepted for komorebic compatibility (tray applications need no rule in Tessera). |
| `workspace-rule` | `<exe\|class\|title\|path> <id> <monitor> <workspace>` | Keep matching windows on a workspace (runtime rule). |
| `named-workspace-rule` | `<exe\|class\|title\|path> <id> <workspace name>` | Keep matching windows on a named workspace (runtime rule). |
| `initial-workspace-rule` | `<exe\|class\|title\|path> <id> <monitor> <workspace>` | Open matching windows on a workspace (runtime rule). |
| `initial-named-workspace-rule` | `<exe\|class\|title\|path> <id> <workspace name>` | Open matching windows on a named workspace (runtime rule). |
| `clear-workspace-rules` | `<monitor> <workspace>` | Remove the runtime rules targeting a workspace. |
| `clear-all-workspace-rules` |  | Remove all runtime workspace rules. |

## Scratchpad

| Command | Arguments | Description |
|---|---|---|
| `send-to-scratchpad` |  | Hide the focused window in the scratchpad. |
| `toggle-scratchpad` |  | Show/hide the scratchpad window (cycles through multiple). |

## Desktop

| Command | Arguments | Description |
|---|---|---|
| `toggle-desktop-icons` |  | Hide the desktop icons, or show them again (the shell's own setting stays as it is). |
| `show-desktop-icons` |  | Show the desktop icons hidden by Tessera. |
| `hide-desktop-icons` |  | Hide the desktop icons until they are shown again. |
