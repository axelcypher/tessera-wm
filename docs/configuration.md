# Configuration reference

Tessera is configured with one [TOML](https://toml.io) file. This page describes where the file
lives, how machine wide defaults and policies are layered on top of it, and every section and key.

* **Location:** `%USERPROFILE%\.config\tessera\tessera.toml`. Set `TESSERA_CONFIG_HOME` to use
  another directory; `tesserac paths` prints all locations.
* **Start from the template:** `tesserac init` writes a fully commented configuration with every
  default. `tesserac migrate` converts a komorebi configuration (see [migration.md](migration.md)).
* **Validate:** `tesserac check` parses all layers, validates them and prints warnings, the files
  that were loaded and the keys locked by the machine policy. Errors name the file, line and
  column, e.g. `unknown command 'focuss' (did you mean 'focus'?)`.
* **Hot reload:** with `[daemon] watch_config = true` (the default) the configuration is reloaded
  when any of its files is saved: the user file and both machine files, also when they did not
  exist when Tessera started (a policy deployed later applies without a restart), and also when
  `tessera.toml` is a symbolic link (dotfile managers) — then the file it points to is watched.
  A directory that cannot be watched (e.g. one users may not list) is skipped with a warning;
  the other files are still watched. An invalid configuration is never applied: the running
  configuration stays active and the error is shown as a notification and logged — unless the
  machine policy now locks settings the running configuration does not lock (a policy with a
  mistake was deployed): then Tessera applies what it can with the policy's locks right away,
  as at startup (fail closed).
* **At startup** Tessera never refuses to run because of the configuration, but it applies only
  what it can, and never more than the machine policy allows: see
  [When a file cannot be applied](#when-a-file-cannot-be-applied).
* **Graphical editor:** `tessera-settings.exe` (tray icon → Settings) edits every key, shows
  locked and machine default values and validation problems, and keeps your comments and
  formatting when it saves (see [settings.md](settings.md)).
* **Editor support:** the first line `#:schema https://raw.githubusercontent.com/axelcypher/windowmanager/HEAD/schema/tessera.schema.json`
  enables completion and validation in editors with a TOML language server (Even Better TOML,
  taplo). `tesserac schema` prints the same JSON schema. That URL follows the repository's
  default branch (the release channel), which may already know keys your version rejects. For
  the schema of exactly your version, replace `HEAD` with your release tag (e.g. `v0.1.0`), or
  point the line at the copy
  that comes with every release (`tessera.schema.json` in the zip and in
  `C:\Program Files\Tessera`), e.g. `#:schema file:///C:/Program%20Files/Tessera/tessera.schema.json`.
* **Encoding:** UTF-8 (with or without byte order mark). Files saved as UTF-16 — the default of
  Windows PowerShell 5 `Out-File` and Notepad's "Unicode" — are decoded as well; other encodings
  are rejected with a message that says how to fix them.
* Every key is optional. Unknown keys in your file are errors (typos never pass silently); in the
  machine files they are warnings, see [Machine defaults and policy](#machine-defaults-and-policy).

## Contents

- [Layers: defaults, user file and policy](#layers-defaults-user-file-and-policy)
- [Machine defaults and policy (administrators)](#machine-defaults-and-policy)
- [`[daemon]`](#daemon) · [`[general]`](#general) · [`[layout]`](#layout) · [`[layouts.<name>]`](#layouts) ·
  [`[border]`](#border) · [`[transparency]`](#transparency) · [`[animation]`](#animation) ·
  [`[stackbar]`](#stackbar) · [`[scratchpad]`](#scratchpad) · [`[[monitors]]`](#monitors) ·
  [`[[rules]]`](#rules) · [`[community_rules]`](#community_rules) · [`[hotkeys]`](#hotkeys) · [`[bar]`](#bar) · [`[wallpaper]`](#wallpaper) ·
  [`[desktop_icons]`](#desktop_icons) · [`[rgb]`](#rgb) · [`[update]`](#update)
- [Value types](#value-types)
- [Examples](#examples)

## Layers: defaults, user file and policy

The configuration is assembled from up to four layers, lowest precedence first:

| Layer | File | Purpose |
|---|---|---|
| Built-in defaults | — | The values listed on this page. |
| Machine defaults | `C:\ProgramData\Tessera\defaults.toml` | Company or machine wide defaults; users can override them. |
| User file | `%USERPROFILE%\.config\tessera\tessera.toml` | The user's settings. |
| Machine policy | `C:\ProgramData\Tessera\policy.toml` | Settings users cannot change. |

Every file is first checked on its own, so errors point to the right file and line. The layers are
then merged:

* **Tables are merged key by key.** A layer only replaces the keys it sets: a policy with
  `[general] focus_follows_mouse = false` leaves all other `[general]` keys to the user.
* **Every other value — including arrays — is replaced as a whole** by the higher layer
  (`default_workspaces`, `[[monitors]]`, `[[rules]]`, `bar.left`, ...). The policy can switch
  individual arrays to additive merging, see [`[policy] append`](#additive-arrays-policy-append).
* **A hotkey binding is one value**, also when it is a table with per-application entries:
  `[hotkeys.bindings."alt+q"]` of a higher layer replaces the binding of a lower layer as a
  whole, including its `default` and `apps` (a user cannot add application entries to a
  policy's binding). The same holds for the bindings of a mode.
* **Hotkeys are compared by key combination, not by spelling.** `"Alt + H"` in the user file and
  `"alt+h"` in the policy are the same binding; the policy's binding wins and `tesserac check`
  reports the override.
* **A locked global value applies to every workspace.** While the policy locks
  `layout.default`, `layout.container_padding` or `layout.workspace_padding`, the values of the
  workspaces in `[[monitors]]` of the lower layers that would override it (`layout` and
  `layout_rules`, `container_padding`, `workspace_padding`) are not used; while it locks
  `general.default_workspaces`, their workspace lists are not used. `tesserac check` reports each
  of them. A policy that sets `[[monitors]]` itself (without `append`) decides the workspaces'
  values; with `append = ["monitors"]` the monitors of the lower layers stay, and their values
  under a locked key are left out as described.
* The merged result is validated once more. Any error makes the whole configuration invalid (the
  previous configuration stays active).

### When a file cannot be applied

`tesserac check` reports every problem as an error. The daemon and the bar start anyway, with
what can be applied, and show the error as a notification:

| Problem | What Tessera runs with |
|---|---|
| The user file cannot be read, parsed or validated on its own | The built-in and machine defaults and the policy; the user file is left out until it is fixed. |
| The user file is valid on its own but conflicts with the machine files (e.g. its mode is entered with a key combination the policy binds) | The user file without the conflicting entries: what the errors point at (a mode as a whole), or else the section of the user file (e.g. `[hotkeys]`). Each is reported. |
| `defaults.toml` cannot be read or parsed | Everything else; the machine defaults are left out. |
| `policy.toml` is protected but cannot be applied: larger than 4 MiB, not UTF-8 or UTF-16, invalid values, or a configuration that is invalid with it even without the user file | **Fail closed:** every key the policy sets is locked and keeps the value below the user file (machine defaults or built-in default); the user file applies to everything else. |
| `policy.toml` is protected but cannot be read: not even its TOML syntax is valid, or users may not read it (its permissions, or a directory they may not look into) | **Fail closed:** *all* settings are locked (no runtime command changes a setting) and the user file is left out; the machine and built-in defaults apply. |
| A machine file is not protected | It is ignored with a warning, whatever it contains (see [below](#the-files-must-be-protected)). |

A policy is never "half applied": either it is valid and applied, or its keys are locked to
their defaults. The same holds while Tessera runs: a policy deployed or changed later that
cannot be applied is enforced at the next reload with its locks. A broken user file alone keeps
the running configuration (and its locks) active until it is fixed. The status bar
(`tessera-bar`) and the wallpaper/RGB service (`tessera-fx`) follow the same rules.

## Machine defaults and policy

Administrators can provide machine wide files in `C:\ProgramData\Tessera`:

* `defaults.toml` — defaults below the user file (same format as `tessera.toml`).
* `policy.toml` — settings above the user file. Every key set in the policy is **locked**.

Keys that this version of Tessera does not know are **warnings** in the machine files (shown by
`tesserac check` and the settings application, and logged), not errors: a policy written for a
newer version still applies to machines with an older one. Check new policies with
`tesserac check`, which lists such keys, so that a typo does not go unnoticed.

Leaving out an unknown key is only harmless for a setting. Inside an entry it could change what
the entry means, so the entry is left out instead:

* an unknown key in a rule (`[[rules]]`) leaves out **that rule** — without an unknown condition
  it would match more windows;
* an unknown key in a hotkey binding or in an element of another list (`[[monitors]]`,
  `[[bar.overrides]]`, `[[wallpaper.schedule]]`, ...) leaves out **the whole value**; in the
  policy it stays locked to the value below the user file, like a value that cannot be applied.

Ship hotkeys in `defaults.toml` rather than relying on the built-in defaults (which have none):
when a policy cannot be read at all, the user file is left out and only the machine and built-in
defaults apply.

### Where the files are read from

The directory is resolved with the Windows shell (`SHGetKnownFolderPath(FOLDERID_ProgramData)`),
**not** from the `%ProgramData%` environment variable, so users cannot point Tessera at another
directory. (Debug builds honour `TESSERA_MACHINE_HOME` for development and tests; release builds
ignore it.)

### The files must be protected

`defaults.toml` and `policy.toml` apply to every user of the machine and can contain commands
(`exec` hotkeys, custom bar widgets). Tessera therefore only applies them when nobody but
administrators can have written them:

* the file **and** the directory `C:\ProgramData\Tessera` must be owned by `Administrators`,
  `SYSTEM` or `TrustedInstaller`, and
* no other user or group may hold a right that changes them: write/append data, delete, change
  permissions or owner — and for the directory also creating or deleting entries.

The permissions are checked **before** anything is read from a machine file. A file that fails
the check is **ignored** and reported as a warning (log, `tesserac check`), whatever it is — a
directory, a huge or a binary file —, so an ordinary user cannot break the configuration of
other users by placing something there. The file is checked through the handle it is then read
from, and the directory it really is in is checked as well, so a link or junction switched
between the check and the read cannot slip in another file.

**Users must be able to read the machine files** (the installer's permissions allow it). A file
in the protected directory that users cannot open or whose permissions they cannot read — e.g. a
policy restricted to administrators — is **not** ignored: only an administrator can have put it
there, so Tessera fails closed and locks all settings (see
[When a file cannot be applied](#when-a-file-cannot-be-applied)). The same holds when users may
not even look into the protected directory. A directory whose own permissions users cannot read
cannot be verified and is ignored like an unprotected one (any user could have created it). So
to keep the policy from users, restrict **the file**, not the folder: removing `Users` from the
folder (for example with `icacls` and grants for `Administrators` and `SYSTEM` only) also takes
away their right to read its permissions, and the policy is then ignored for every standard
user.

The MSI installer creates `C:\ProgramData\Tessera` with these permissions (owner
`Administrators`; full control for `Administrators` and `SYSTEM`, read for `Users`; no
inherited entries). A folder created below `C:\ProgramData` by other means inherits
"Users: create files / folders", so create it with explicit permissions. With PowerShell
(elevated):

```powershell
$dir = "$env:ProgramData\Tessera"
New-Item -ItemType Directory -Force $dir | Out-Null
# Owner Administrators; full control for Administrators and SYSTEM; read for Users; no inheritance.
icacls $dir /setowner "*S-1-5-32-544" /T /C
icacls $dir /inheritance:r /grant:r "*S-1-5-32-544:(OI)(CI)F" "*S-1-5-18:(OI)(CI)F" "*S-1-5-32-545:(OI)(CI)RX" /T /C
Copy-Item .\policy.toml $dir
icacls "$dir\policy.toml" /setowner "*S-1-5-32-544" /C
tesserac check     # shows "locked by policy: ..." when the policy is applied
```

Deploy the same with Group Policy Preferences, Intune or your software distribution; the check
only looks at the owner and the access control list.

### Locked keys

Every key the policy sets is locked:

* the policy's value wins over the user file (`tesserac check` warns about user values that are
  overridden), and
* **commands that would change a locked setting at runtime are refused** — from `tesserac`, the
  bar and hotkeys alike — with an error such as
  `'focus-follows-mouse enable' was refused: the setting general.focus_follows_mouse is locked by the machine policy`.

A command changes a setting when it changes a value that the configuration file defines:

* global values (`general.*`) count for their key;
* values of a workspace — its layout, `flip`, `tiling`, paddings, name, the monitor it is on,
  whether it exists — count for `[[monitors]]` and for the global key that provides their
  default (`layout.default`, `layout.container_padding`, `layout.workspace_padding`,
  `general.default_workspaces`); `load` and `quick-load` restore workspace layouts. The
  session restored after a restart keeps where the windows are, but while these values are
  locked the workspaces take them from the configuration;
* rules added at runtime (`float-rule`, `workspace-rule`, ...) are evaluated after the configured
  rules and would override them, and `toggle-title-bars` switches off their `titlebar = false`:
  both count for `rules`.

The complete list (generated from the code, which classifies every command):

<!-- locked-commands:begin (generated by crates/config/src/policy.rs) -->
| Locked key | Refused commands |
|---|---|
| `desktop_icons.hidden` | `hide-desktop-icons`, `show-desktop-icons`, `toggle-desktop-icons` |
| `general.cross_monitor_move` | `cross-monitor-move-behaviour`, `toggle-cross-monitor-move-behaviour` |
| `general.default_workspaces` | `close-workspace`, `cycle-move-workspace-to-monitor`, `move-workspace-to-monitor`, `new-workspace`, `swap-workspaces-with-monitor`, `workspace-name` |
| `general.float_override` | `toggle-float-override` |
| `general.focus_follows_mouse` | `focus-follows-mouse`, `toggle-focus-follows-mouse` |
| `general.global_work_area_offset` | `global-work-area-offset` |
| `general.mouse_follows_focus` | `mouse-follows-focus`, `toggle-mouse-follows-focus` |
| `general.new_window` | `toggle-window-container-behaviour` |
| `general.resize_delta` | `resize-delta` |
| `layout.container_padding` | `adjust-container-padding`, `container-padding`, `named-workspace-container-padding` |
| `layout.default` | `change-layout`, `cycle-layout`, `load`, `named-workspace-layout`, `quick-load`, `workspace-layout` |
| `layout.workspace_padding` | `adjust-workspace-padding`, `named-workspace-padding`, `workspace-padding` |
| `monitors` | `adjust-container-padding`, `adjust-workspace-padding`, `change-layout`, `close-workspace`, `container-padding`, `cycle-layout`, `cycle-move-workspace-to-monitor`, `flip-layout`, `load`, `monitor-work-area-offset`, `move-workspace-to-monitor`, `named-workspace-container-padding`, `named-workspace-layout`, `named-workspace-padding`, `named-workspace-tiling`, `new-workspace`, `quick-load`, `swap-workspaces-with-monitor`, `toggle-tiling`, `workspace-layout`, `workspace-name`, `workspace-padding` |
| `rules` | `float-rule`, `identify-layered-application`, `identify-tray-application`, `ignore-rule`, `initial-named-workspace-rule`, `initial-workspace-rule`, `manage-rule`, `named-workspace-rule`, `toggle-title-bars`, `workspace-rule` |
<!-- locked-commands:end -->

A locked parent table (e.g. a policy that sets the whole `[general]` or `[layout]` table) locks
all its keys. Commands that arrange windows or act on a single window — focus, move, stack,
resize, `toggle-float`, `toggle-monocle`, `manage`, `unmanage`, switching workspaces, the
scratchpad, `toggle-pause` — and commands that only remove what was added at runtime
(`clear-workspace-rules`) are never refused. Rules decide how windows are handled when they
appear; a command for one window still changes how that window is handled.

Arrays the policy appends to (see below) are not locked in the file, but runtime commands that
change them are refused: a rule added at runtime would override the policy's mandatory rules.

The wallpaper/RGB service refuses requests that change a locked setting in the same way:
`tesserac fx wallpaper` (and every other client of its pipe) while `wallpaper.default`,
`wallpaper.monitors` or `wallpaper.schedule` is locked, `tesserac fx effect` while `rgb.effect`
is locked, and `tesserac fx pause` while `wallpaper.enabled` is locked.

### Additive arrays: `[policy] append`

By default an array in the policy replaces the user's array. List arrays in `[policy] append` to
add the policy's entries **after** the user's entries instead. This section is only allowed in
`policy.toml`:

```toml
# C:\ProgramData\Tessera\policy.toml
[policy]
append = ["rules"]          # dotted paths of arrays, e.g. "rules", "general.default_workspaces"

# Mandatory rules, in addition to the user's own rules.
[[rules]]
name = "Kiosk application stays unmanaged"
exe = "KioskClient.exe"
action = "ignore"

[general]
focus_follows_mouse = false # locked

[hotkeys.bindings]
"ctrl+alt+p" = "toggle-pause" # this binding is locked; other bindings stay the user's
```

Policy rules come last, so they take precedence over the user's rules for every attribute they
set, and an `ignore` action always wins. Appended arrays are not locked (users keep editing their
own entries in the file), but runtime rule commands (`float-rule`, ...) are refused while the
policy appends to `rules`. An entry in `append` that the policy does not set, or that is not an
array, is reported as a warning.

### Community rules: outbound HTTPS

With the default `[community_rules] enabled = true`, Tessera makes one outbound HTTPS request
(GET) to `raw.githubusercontent.com` every `interval_hours` (default once a day) to download
komorebi's community application rules, using the system's proxy settings (WinHTTP: the
configured proxy, WPAD and PAC scripts) and the Windows certificate store. No data about the
machine or the user is sent apart from what every HTTPS request carries (the address, a
`tessera/<version>` user agent and the conditional request header). To switch it off for all
users, set it in the policy:

```toml
# C:\ProgramData\Tessera\policy.toml
[community_rules]
enabled = false
```

As a machine default (`defaults.toml`) the same setting is a default users can change. A policy
can also lock `url` to an internal copy of the file (`url = "https://intranet.example/tessera/applications.json"`)
or `interval_hours`. While `enabled` is locked to `false`, `tesserac rules update` is refused
and the settings application shows the switch as locked.

### Updates: outbound HTTPS

With the default `[update] enabled = true`, the window manager asks GitHub's API
(`api.github.com`) for the list of Tessera's releases about a minute after it started and then
every `interval_hours` (default six hours), through the same WinHTTP client as the community
rules (system proxy, Windows certificate store, `tessera/<version>` user agent, an ETag so that
an unchanged list is a "304 Not Modified"). The repository is private: the requests to
`api.github.com` carry the token with read access from the user's credential manager
(`latinum/github/releases`, created by Castellan from Vault, `apps/extern/github/latinum-releases-read#TOKEN`,
or stored by hand, see [installation.md](installation.md#automatic-updates)), and they
never follow a redirect; the download of an installer is sent on to GitHub's storage
(`objects.githubusercontent.com`, `release-assets.githubusercontent.com` or
`github-releases.githubusercontent.com`), which Tessera follows itself, without the token. Nothing is downloaded or installed without a
confirmation: when a newer release is found, the tray announces it once. To switch the checks
off for all users:

```toml
# C:\ProgramData\Tessera\policy.toml
[update]
enabled = false
```

While `enabled` is locked to `false`, `tesserac update check` and `tesserac update install` are
refused, the tray offers no update and the settings application shows the switch as locked.
Installing an update needs administrator rights anyway (Windows asks; the installer is
per-machine), so users without them cannot install one even when the checks are on. Without a
token in the user's credential manager GitHub answers with 404 (the repository is private), and
Tessera reports that as the reason.

### Running elevated

When Tessera runs elevated (to manage elevated windows, see [installation.md](installation.md)),
its configuration file stays writable for every unelevated process of the user. Tessera therefore
never runs what the file asks for with its own rights:

* **Programs are started with the user's normal rights:** `exec` (hotkeys, IPC requests), the
  bar (including its `command` widgets and the `exec` of its click actions, which it runs
  itself), the wallpaper/RGB service and the settings application are started as children of
  the user's shell (`explorer.exe`), whose unelevated token they get. If the shell is not
  running, runs as another user than Tessera (Tessera was started with another user's
  credentials) or was itself started elevated, nothing is started (an error is shown) rather
  than starting it with the wrong rights. To start a program elevated on purpose, use a launcher
  such as `gsudo` in the command.
* **The installer of an update** is started with the user's normal rights too, so Windows asks
  for administrator rights as it does for an unelevated Tessera.
* Unelevated processes of the same user can still talk to Tessera. Requests from unelevated
  clients for `exec`, `reload-configuration`, `load`, `save` and `install-update` are refused
  (`load`/`save` read and write files with Tessera's rights); run `tesserac` from an elevated
  terminal for these, or install an update from the tray menu. The file watcher still applies
  a changed configuration.
* What the updater keeps in `update.json` (the data directory is writable for the user's
  processes) is used only if the release names exactly the files of its tag on GitHub. An
  elevated Tessera downloads the installer to `C:\ProgramData\Tessera\updates`, which only
  administrators can change (not to the data directory, where a junction could redirect its
  writes), and the installer stays locked against changes until the installation ended.

What remains is window management itself: an unelevated process that changes the file can change
how Tessera arranges windows, including elevated ones. Put settings that must not change into
the policy.

## [daemon]

Process level behaviour.

| Key | Type | Default | Description |
|---|---|---|---|
| `log_level` | `"error"` \| `"warn"` \| `"info"` \| `"debug"` \| `"trace"` | `"info"` | Log verbosity (the `TESSERA_LOG` environment variable overrides it). |
| `log_retention_days` | integer | `7` | Number of daily log files to keep. |
| `notify_errors` | bool | `true` | Show desktop notifications for configuration errors. |
| `restore_session` | bool | `true` | Restore the window arrangement after a restart. |
| `start_bar` | bool | `true` | Start and supervise `tessera-bar` (only if `[bar] enabled = true`). |
| `start_fx` | bool | `true` | Start and supervise `tessera-fx` (only if wallpaper or RGB is enabled). |
| `tray_icon` | bool | `true` | Show an icon in the notification area. |
| `watch_config` | bool | `true` | Reload the configuration automatically when the file changes. |

## [general]

Focus, hiding and placement behaviour.

| Key | Type | Default | Description |
|---|---|---|---|
| `cross_monitor_move` | `"insert"` \| `"swap"` \| `"no-op"` | `"insert"` | What moving a container past the edge of a monitor does (default `insert`). |
| `default_workspaces` | list of string | `["1", "2", "3", "4", "5"]` | Workspace names for monitors that have no `[[monitors]]` entry. |
| `float_non_resizable` | bool | `true` | Float windows that cannot be resized (dialog-like windows). |
| `float_override` | bool | `false` | Float all windows that are not matched by a tile/manage rule. |
| `focus_follows_mouse` | bool | `false` | Focus the window under the mouse cursor (default `false`). |
| `follow_activation` | bool | `true` | Switch to a window's workspace when it activates itself (e.g. a notification click). |
| `global_work_area_offset` | `{ left, top, right, bottom }` | `{"bottom": 0, "left": 0, "right": 0, "top": 0}` | Offset applied to the work area of every monitor. |
| `mouse_follows_focus` | bool | `true` | Move the mouse cursor to the focused window (default `true`). |
| `new_window` | `"create"` \| `"append"` | `"create"` | Whether new windows get their own container or join the focused stack (default `create`; on a workspace without tiling they always get their own). |
| `new_window_monitor` | `"focused"` \| `"window"` | `"focused"` | Which monitor a new window without a placement rule is assigned to (default `focused`). |
| `new_window_position` | `"end"` \| `"after-focused"` \| `"start"` | `"end"` | Position of a newly created container in the layout (default `end`). |
| `resize_delta` | integer | `50` | Pixels a `resize-edge` command moves an edge. |
| `slow_start_delay_ms` | integer | `400` | Delay before re-checking windows of applications with the `slow-start` option. |
| `unmanaged_window_operation` | `"no-op"` \| `"op"` | `"no-op"` | Behaviour of window commands while an unmanaged window (dialog, popup) has the focus. |
| `window_hiding` | `"hide"` \| `"minimize"` | `"hide"` | How windows on inactive workspaces are hidden (default `hide`). |
| `workspace_back_and_forth` | bool | `false` | Focusing the already focused workspace switches to the previous one. |

`global_work_area_offset` (and the per-monitor `work_area_offset`) are plain insets: `{ top = 40 }`
keeps 40 pixels free at the top of every monitor (e.g. for another bar). They are logical pixels
with `layout.scale_with_dpi = true` (the default) and physical pixels with `false` (as written by
the komorebi migration): then a monitor scaled to 150 % needs 1.5 times the offset to keep a
40 px bar free.

## [layout]

Default layout, gaps and layout cycling.

| Key | Type | Default | Description |
|---|---|---|---|
| `container_padding` | integer | `8` | Inset applied to every container (the gap between two windows is twice this value). |
| `cycle` | list of layouts | (see template) | Layouts used by `cycle-layout`. |
| `default` | layout | `"bsp"` | Layout of workspaces that do not set one. |
| `scale_with_dpi` | bool | `true` | Scale paddings with the monitor's DPI (values are then logical pixels). |
| `scrolling_columns` | integer | `2` | Visible columns of the scrolling layout. |
| `smart_gaps` | bool | `false` | No padding when a workspace shows a single container. |
| `workspace_padding` | integer | `8` | Inset applied to the work area. |

Layouts: `bsp` (binary space partitioning, alternating splits), `columns`, `rows`,
`vertical-stack` (main container left, stack right), `right-main-vertical-stack`,
`horizontal-stack` (main container on top), `ultrawide-vertical-stack` (main container centred),
`grid`, `scrolling` (a scrolling strip of columns, `scrolling_columns` wide) and
`custom:<name>` for a [custom layout](#layouts). komorebi's names (`BSP`, `VerticalStack`, ...) are
accepted too.

## [layouts]

Custom layouts, referenced as `custom:<name>`. A layout is a list of columns from left to right
(komorebi's custom layout model) or a list of rows from top to bottom, for example for a monitor
in portrait orientation:

```toml
[layouts.wide]
columns = [
  { kind = "secondary", width = 25, capacity = 2 },
  { kind = "primary", width = 50 },
  { kind = "tertiary", split = "horizontal" },
]

# A monitor in portrait orientation: the main window on top, two windows side by side below it,
# all others in the bottom row.
[layouts.tall]
rows = [
  { kind = "primary", height = 50 },
  { kind = "secondary", height = 25, capacity = 2, split = "vertical" },
  { kind = "tertiary" },
]

[layout]
default = "custom:wide"

[[monitors]]
match = { name = "DELL U2720Q" }
workspaces = [{ name = "1", layout = "custom:tall" }]
```

Each `[layouts.<name>]` has one key, either `columns` (left to right) or `rows` (top to bottom).
A column:

| Key | Type | Default | Description |
|---|---|---|---|
| `capacity` | integer |  | Number of containers a secondary column holds (default 1). Ignored for other kinds. |
| `kind` | `"primary"` \| `"secondary"` \| `"tertiary"` |  | Role of the column. |
| `split` | `"horizontal"` \| `"vertical"` | `"horizontal"` | How the containers inside the column are arranged: `"horizontal"` on top of each other, `"vertical"` side by side. |
| `width` | number |  | Width in percent of the work area. Columns without a width share the remaining space. |

A row has the same keys with the axes swapped:

| Key | Type | Default | Description |
|---|---|---|---|
| `capacity` | integer |  | Number of containers a secondary row holds (default 1). Ignored for other kinds. |
| `height` | number |  | Height in percent of the work area. Rows without a height share the remaining space. |
| `kind` | `"primary"` \| `"secondary"` \| `"tertiary"` |  | Role of the row. |
| `split` | `"horizontal"` \| `"vertical"` | `"vertical"` | How the containers inside the row are arranged: `"vertical"` side by side, `"horizontal"` on top of each other. |

A layout needs exactly one `primary` column or row and at most one `tertiary` one, which takes all
remaining containers. Widths and heights are between 1 and 100 percent and add up to at most 100.
The primary column or row receives the first container, the secondary ones the next containers
in their order (as many as their `capacity`), the tertiary one all others; columns and rows
without a container give their space to the others.

The resize commands (and dragging an edge with the mouse) change the width of a column or the
height of a row, and inside a column or row the border between two of its containers. `balance`
restores the sizes of the definition. A column or row never shrinks below 1 percent. Every
custom layout of a workspace keeps its own sizes, also when the workspace switches to another
layout and back.

## [border]

Focus borders. `implementation = "system"` colours the native Windows 11 window border (no extra
windows, no overhead); `"overlay"` draws an own border window of any width.

| Key | Type | Default | Description |
|---|---|---|---|
| `colors` | BorderColors | (see template) | Border colours per window state. |
| `enabled` | bool | `true` | Draw focus borders (default `true`). |
| `implementation` | `"system"` \| `"overlay"` | `"system"` | How borders are drawn (default `system`). |
| `offset` | integer | `0` | Distance between the window and the overlay border (negative values overlap the window). |
| `style` | `"system"` \| `"rounded"` \| `"square"` | `"system"` | Corner style of overlay borders. |
| `width` | integer | `3` | Width of overlay borders in logical pixels. |

### [border.colors]

| Key | Type | Default | Description |
|---|---|---|---|
| `floating` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#f9e2af"` | Focused floating window. |
| `front` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#cba6f7"` | Unfocused windows that lie in front of another window, with `transparency.front_border` (system implementation only). |
| `monocle` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#f38ba8"` | Focused window on a workspace in monocle mode. |
| `single` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#89b4fa"` | Focused window that is alone in its container. |
| `stack` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#a6e3a1"` | Focused window in a stack. |
| `unfocused` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#45475a"` | Unfocused windows (system implementation only). |

## [transparency]

| Key | Type | Default | Description |
|---|---|---|---|
| `alpha` | integer | `230` | Opacity of unfocused windows (0-255). |
| `enabled` | bool | `false` | Make unfocused windows transparent (default `false`). |
| `floating_alpha` | integer | `255` | Opacity of unfocused untiled windows in the mode `floating` (0-255, `255` = opaque). |
| `front_border` | bool | `false` | Give unfocused windows that lie in front of another window the border colour `border.colors.front`, in every mode (needs `enabled = true`; system border implementation only, Windows 11). |
| `mode` | `"uniform"` \| `"overlap"` \| `"floating"` | `"uniform"` | Which unfocused windows become transparent (see below). |

Rules can exclude windows with `transparency = false`.

Overlapping transparent windows shine through each other. The modes keep them apart without
extra windows, timers or blur:

- `uniform`: every unfocused window gets `alpha` (the behaviour before the modes existed).
- `overlap`: an unfocused window that lies in front of another visible window stays opaque, the
  windows behind it get `alpha`. Tessera does not read the z-order but estimates it the way
  Windows stacks windows: always-on-top windows lie above all others, and among the rest the
  window that had the focus more recently lies above (Windows brings a window to the front when
  it gets the focus). Windows that never had the focus count as below, untiled ones above tiled
  ones, and among those the window Tessera began to manage later above (Windows shows a new
  window on top). A natively maximized or fullscreen window counts with the whole monitor it covers. The
  estimate can be wrong for windows an application raises without activating them, for windows
  shown again without activation (`window_hiding = "minimize"` restores windows that way), and
  for windows an application moves or makes always-on-top on its own until Tessera hears about
  the window again (a drag by the user, a focus change or a state change).
- `floating`: unfocused untiled windows (floating, sticky, the scratchpad, windows of workspaces
  with `tiling = false`) get `floating_alpha`, tiled ones `alpha`. With the default `255` floating
  windows stay opaque.

`front_border = true` adds a border in `border.colors.front` around the unfocused windows that
lie in front of another one (estimated as in `overlap`), in every mode. It needs
`transparency.enabled = true`, `border.enabled` and `border.implementation = "system"` (Windows 11 colours the window's own
frame, at no cost); the overlay border only frames the focused window.

## [animation]

| Key | Type | Default | Description |
|---|---|---|---|
| `duration_ms` | integer | `160` | Duration of one animation in milliseconds (default 160). |
| `easing` | `"linear"` \| `"ease-out-cubic"` \| `"ease-in-out-cubic"` \| `"ease-out-quint"` \| `"ease-out-back"` | `"ease-out-cubic"` | Easing curve (default `ease-out-cubic`). |
| `enabled` | bool | `false` | Animate window movements (default `false`). |
| `fps` | integer | `60` | Frames per second of animations (default 60). |

## [stackbar]

Tab bars above stacked containers (click a tab to focus the window).

The tabs sit in the band the layout reserves at the top of the container: the first tab starts
at the container's left edge, and when the tabs do not fit at `tab_width` they share the width
so that the last one ends at its right edge. Their upper corners are rounded (`corner_radius`),
the lower edge is flush with the window below. With `border.implementation = "overlay"` the
focus border of a stack encloses the stackbar and the window together, so it neither covers the
tabs nor leaves a gap (while a window is dragged or animated away from its bar, the border
follows the window alone). Lengths are logical pixels, scaled with the DPI of the bar's monitor.

The tabs are drawn with per-pixel transparency, like the [bar](#bar) (Direct2D and DirectWrite,
grayscale text smoothing): every colour may have an alpha channel. `"#1c1c20cc"` is a
translucent tab with opaque text; an alpha of `00` makes a surface invisible, and clicks on
invisible parts (the gaps between the tabs, the space beside them, a transparent tab) reach the
window behind the stackbar. The default colours are those of the settings app's dark palette.
A bar is redrawn only when its titles, focus, size, DPI or settings change.

Only the stack with the focus shows its visible tab in `focused_background` and
`focused_text`. The visible tab of every other stack has the colours of the other tabs and a
line in `focused_background` along its lower edge, so the focused stack stands out. While a
floating window has the focus, every stack looks like that.

Program icons come from the window class or the executable (Tessera never asks the application,
so a hung program cannot block it); windows of packaged (Store) apps show no icon. Icons of
executables are read in the background: a new tab may show its icon a moment later. Icons are
kept by program, window class and size, also across workspace switches.

Compared with earlier versions, the band beside the tabs and the gaps between them are
transparent (the whole bar used to be filled with `unfocused_background`), and titles are left
aligned instead of centred. `gap = 0`, `corner_radius = 0` and `show_icons = false` come close
to the former look.

| Key | Type | Default | Description |
|---|---|---|---|
| `corner_radius` | number | `6.0` | Radius of the upper corners of the tabs in logical pixels (0–100; 0 = square). |
| `focused_background` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#6a4bf0"` | Background colour of the focused window's tab (in other stacks: the line below their visible tab). |
| `focused_text` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#ffffff"` | Text colour of the focused window's tab. |
| `font_family` | string | `"Segoe UI Variable Text"` | Font family of the tab titles (falls back to Segoe UI when it is not installed). |
| `font_size` | number | `10.0` | Font size of the tab titles in points (10 pt is about the 13 px of the bar's text). |
| `gap` | integer | `4` | Space between two tabs in logical pixels (0–100). |
| `height` | integer | `28` | Height in logical pixels. |
| `mode` | `"never"` \| `"on-stack"` \| `"always"` | `"on-stack"` | When the stackbar is shown (default `on-stack`). |
| `show_icons` | bool | `true` | Show the program icon at the left of each tab. |
| `tab_width` | integer | `180` | Maximum width of each tab in logical pixels (tabs get narrower when they do not fit). |
| `unfocused_background` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#1c1c20cc"` | Background colour of the other tabs. |
| `unfocused_text` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#f2f2f5"` | Text colour of the other tabs. |

## [scratchpad]

The scratchpad is a hidden floating window that `toggle-scratchpad` shows centred on the focused
monitor (`send-to-scratchpad` puts the focused window there).

```toml
[scratchpad]
width = "60%"
height = "60%"
monitor = "left"           # always on this monitor (index or [[monitors]] name)
always_on_top = true       # stays above the other windows while it is shown
hide_on_focus_loss = true  # hides as soon as another application gets the focus
```

* `monitor` pins the scratchpad window to a monitor: `toggle-scratchpad` shows it there whichever
  monitor has the focus (by index, `0` is the first, or by the `name` of a `[[monitors]]` entry,
  like a rule's `monitor`). Without it, or while that monitor is not connected, it is shown on the
  focused monitor (the log says so once). Focusing the scratchpad window does not make its monitor
  the focused one.
* `always_on_top = true` keeps the windows of the scratchpad above all other windows while they
  are in it, as an [`always_on_top`](#always-on-top) rule would; an `always_on_top` rule of the
  window wins. A window that leaves the scratchpad, or all of them when you turn the setting off,
  gets its own state back.
* `hide_on_focus_loss = true` hides the shown scratchpad window as soon as another window gets
  the focus (a click on another window, the desktop or the taskbar), instead of leaving it behind
  that window. Its own dialogs and popups keep it shown: windows of the same process that have an
  owner (dialogs) or that Tessera does not manage (flyouts, tool windows). Another window of the
  same program that Tessera manages hides it like any other window: Windows Terminal, Explorer,
  browsers and Electron applications keep all their windows in one process (a dialog of such
  another window still counts as one of its own and keeps it shown). It only hides once it
  has had the focus since it was shown, so focus changes Windows reports late (after a quick
  double `toggle-scratchpad`, for one) do not hide it. It keeps its place in the scratchpad, so
  the next `toggle-scratchpad` shows the same window again (hiding it with `toggle-scratchpad`
  moves it behind the other scratchpad windows, as before).

A rule with `scratchpad = true` sends a window there as soon as Tessera manages it, without
showing it on a workspace (the focus stays where it was). With a `geometry` in the rule,
`toggle-scratchpad` (and `focus-app`, or a click on its taskbar button) shows the window at that
size and position on the focused monitor instead of the size below:

```toml
[[rules]]
exe = "KeePassXC.exe"
scratchpad = true
geometry = { width = "80%", height = "45%", x = "10%", y = 0 }
```

The rule decides when the window is first managed: a window whose title matches only later
(a `title` condition on a title the application sets after opening the window) stays where it
is, also with `enforce = "always"`. A window that `send-to-scratchpad` puts there is shown at the
size below, also if a rule without `scratchpad = true` gives it a `geometry`.

`workspace`, `monitor`, `slot`, `follow`, `sticky`, `stack` and `enforce` have no effect on such
a window (`tesserac check` warns about them), and it floats also with `action = "tile"`. With
`action = "manage"` the scratchpad also takes a window the heuristics would ignore.

| Key | Type | Default | Description |
|---|---|---|---|
| `always_on_top` | bool | `false` | Keep the windows of the scratchpad above all other windows (default `false`). An `always_on_top` rule of the window wins. |
| `height` | pixels or `"NN%"` | `"60%"` | Height of the scratchpad window (pixels or percent of the work area, default 60%). |
| `hide_on_focus_loss` | bool | `false` | Hide the scratchpad window as soon as another window gets the focus; its own dialogs and popups keep it shown (default `false`: it stays where it is, behind the focused window). |
| `monitor` | name or index |  | The monitor the scratchpad window is shown on (index or configured monitor name). Not set: the focused monitor. |
| `width` | pixels or `"NN%"` | `"60%"` | Width of the scratchpad window (pixels or percent of the work area, default 60%). |

## [[monitors]]

One entry per physical monitor. Entries with a `match` claim the first monitor that matches all
given criteria; entries without `match` take the remaining monitors **from left to right** (then
top to bottom). Monitors without an entry get `general.default_workspaces`. `tesserac
monitor-information` prints the id, serial number and name of every connected monitor.

| Key | Type | Default | Description |
|---|---|---|---|
| `match` | MonitorMatch |  | Which physical monitor this entry applies to. Empty = the next unassigned monitor. |
| `name` | string |  | Alias used to reference this monitor in rules (`monitor = "left"`). |
| `work_area_offset` | `{ left, top, right, bottom }` | `{"bottom": 0, "left": 0, "right": 0, "top": 0}` | Additional insets of this monitor's work area in logical pixels. |
| `workspaces` | list of WorkspaceSettings | `[]` | The workspaces of this monitor. |

### match

| Key | Type | Default | Description |
|---|---|---|---|
| `id` | string |  | Substring of the device id / instance path (stable across reboots). |
| `index` | integer |  | Position index (monitors sorted left to right, then top to bottom). |
| `name` | string |  | Substring of the monitor's friendly name (e.g. "DELL U2720Q"). |
| `serial` | string |  | Substring of the monitor serial number. |

Prefer `serial` (or `id`) over `index`: they identify the same monitor regardless of where it is
placed or in which order Windows enumerates it.

### workspaces

| Key | Type | Default | Description |
|---|---|---|---|
| `container_padding` | integer |  | Container padding in logical pixels (`None` uses `layout.container_padding`). |
| `flip` | Flip | `{"horizontal": false, "vertical": false}` | Mirroring applied to the layout. |
| `layout` | layout |  | Layout of the workspace (`None` uses `layout.default`). |
| `layout_rules` | list of LayoutRule |  | Layouts that apply from a minimum number of containers. |
| `name` | string | `""` | Workspace name (unique per monitor). |
| `tiling` | bool | `true` | Whether windows on this workspace are tiled (default true). |
| `workspace_padding` | integer |  | Workspace padding in logical pixels (`None` uses `layout.workspace_padding`). |

`flip = { horizontal = true }` mirrors the layout. `layout_rules` switch the layout by the number
of containers:

| Key | Type | Default | Description |
|---|---|---|---|
| `layout` | layout |  | Layout used from that number of containers on. |
| `min_windows` | integer |  | Minimum number of containers for the rule to apply. |

```toml
[[monitors]]
name = "main"
match = { serial = "8ZXMH03" }
work_area_offset = { top = 0 }
workspaces = [
  { name = "code", layout = "ultrawide-vertical-stack" },
  { name = "web" },
  { name = "chat", layout = "rows", layout_rules = [{ min_windows = 4, layout = "grid" }] },
]
```

## [[rules]]

Rules decide whether and how windows are managed and where they are placed. All conditions of a
rule must match. Rules are evaluated in order; for every attribute the **last** matching rule that
sets it wins, except that `action = "ignore"` always wins. Options of all matching rules are
combined.

A rule usually stands for one application (`exe = "Discord.exe"`): its keys are what the
application's windows do. Windows of the application that should behave differently — a
settings window that should float, video sites without transparency — are its
[window variants](#window-variants) (`[[rules.windows]]`), so that everything about an
application is in one place.

Below these rules Tessera applies komorebi's community application rules (see
[`[community_rules]`](#community_rules)); your rules — including those of the machine defaults
and the policy — always win over them. Below both are the built-in heuristics (dialogs float,
tool windows and popups are ignored, see [Actions](#actions)).

When the configuration is reloaded with changed rules, the open windows follow them as after a
new community version: a visible window the rules or the heuristics left alone so far (e.g. a
layered window that now gets `options = ["layered"]`) is managed at once. Windows you unmanaged
with `unmanage` stay unmanaged. Rules added at runtime (`manage-rule`,
`identify-layered-application` and the like) apply to an open window when it is activated or
shown next.

| Key | Type | Default | Description |
|---|---|---|---|
| `action` | `"ignore"` \| `"manage"` \| `"tile"` \| `"float"` |  | How a matching window is managed. |
| `always_on_top` | bool |  | Keep the window above all other windows (`true`), or take that away from it (`false`, also when its application makes it always on top itself), while Tessera manages it. Not set: left to the application. See [Always on top](#always-on-top). |
| `apps` | list of executables or condition tables |  | An app group: the applications the rule is for, instead of its own conditions; an application's own rule wins over its group. See [App groups](#app-groups). |
| `border` | bool |  | Draw focus borders for this window. |
| `class` | matcher |  | Condition on the window class name. |
| `enforce` | `"initial"` \| `"always"` |  | When the placement (`workspace`/`monitor`) is applied. |
| `exe` | matcher |  | Condition on the executable file name, e.g. `firefox.exe`. |
| `follow` | bool |  | Switch to the target workspace when the window opens there. |
| `geometry` | Geometry |  | Fixed geometry for floating windows (implies `action = "float"` if no action is set; with `action = "manage"` the window floats even where the heuristics would ignore it). |
| `match` | `"all"` \| `"any"` | `"all"` | How the rule's `class`, `title` and `path` conditions combine: all must match, or one is enough. The `exe` must match in any case. See [Alternatives](#alternatives-any). |
| `monitor` | name or index |  | Monitor the window is placed on (index or configured monitor name). |
| `name` | string |  | Optional human readable name, used in logs and the settings UI. |
| `options` | list of `"tray-and-multi-window"` \| `"object-name-change"` \| `"layered"` \| `"slow-start"` \| `"border-overflow"` |  | Compatibility options for applications with unusual window behaviour. |
| `path` | matcher |  | Condition on the full executable path. |
| `scratchpad` | bool |  | Send the window to the scratchpad when Tessera manages it (floating, hidden until `toggle-scratchpad` shows it; a `geometry` sets its size and position when shown). See [scratchpad](#scratchpad). |
| `slot` | integer |  | Preferred container index within the layout (0 = main position). |
| `stack` | string |  | Stack group: a tiled window joins the stack of another window of the same group on its workspace when Tessera places it (instead of getting a tile of its own). See [Stack groups](#stack-groups). |
| `sticky` | bool |  | Keep the window visible on every workspace of its monitor (floating). |
| `title` | matcher |  | Condition on the window title. |
| `titlebar` | bool |  | Keep the title bar (`false` removes it while the window is managed, like komorebi's `remove_titlebar_applications`; `toggle-title-bars` switches the removal on and off). |
| `transparency` | bool |  | Allow unfocused-window transparency for this window. |
| `windows` | list of window variants |  | Windows of the application that behave differently, narrowed down by their `title`, `class` or `path`. See [Window variants](#window-variants). |
| `windows_match` | `"all"` \| `"first"` | `"all"` | Which window variants apply to a window that several of them match: all of them, in order, or only the first. |
| `workspace` | name or index |  | Workspace the window is placed on (name or index on the target monitor). |

### Window variants

`[[rules.windows]]` entries narrow the rule down to some of its windows and change what they do.
A variant has a `title`, `class` and/or `path` condition of its own (at least one), which is
added to the rule's conditions (`match = "any"`: one of the variant's conditions is enough), and
any of the keys `action`, `workspace`, `monitor`, `enforce`, `slot`,
`stack`, `geometry`, `sticky`, `scratchpad`, `follow`, `transparency`, `border`, `titlebar`,
`always_on_top`, `options` and `name`. Every key the variant does not set comes from the rule.

```toml
[[rules]]
name = "Obsidian"
exe = "Obsidian.exe"
action = "tile"
workspace = "Notes"

  [[rules.windows]]
  name = "Settings"
  title = { starts_with = "Einstellungen - " }
  action = "float"

[[rules]]
name = "Chrome"
exe = "chrome.exe"
monitor = "Media"
workspace = "Chrome"

  [[rules.windows]]
  name = "Video sites"
  title = { regex = "YouTube|Twitch|Netflix|Crunchyroll" }
  transparency = false
```

* For a window of the application, the rule applies first, then every variant that matches the
  window, in order: a later variant overrides an earlier one, key by key, and `options` are
  combined. This is the same as separate rules for the application in that order, with one
  difference: **within one rule, a variant's action replaces the rule's action, also
  `ignore`** (`exe = "Foo.exe"`, `action = "ignore"` with a variant that tiles the main window by
  its class ignores every other window of Foo). An `ignore` of *another* rule still wins.
  Likewise `action = "manage"` of the rule no longer takes skipped windows (popups, tool
  windows) for a variant that sets another action; a variant without an action keeps it.
* `windows_match = "first"` applies only the first variant that matches the window (the rule
  itself still applies); later variants are skipped for it, like the "stop" of a mail filter.
* A variant that sets `workspace`, `monitor` or `enforce` takes the rule's other placement keys:
  `enforce = "always"` alone moves the variant's windows back to the rule's workspace whenever
  they show up elsewhere, `monitor = 1` alone puts them on the rule's workspace on monitor 1.
* A variant cannot name another application (`exe`, `path`) and has no variants of its own.
  `tesserac check` reports a variant without a condition and checks a variant's keys like a
  rule's; problems are named by their path, e.g. `rules[3].windows[1]`.
* Logs and `tesserac rules community` name a variant `Rule / Variant` (`Rule / windows[1]` if it
  has no name).

Several separate rules for one application keep working. The *App rules* page of the settings
shows them as one application and offers to combine them into one rule with variants where the
result behaves the same.

### App groups

Several applications that should behave the same share one rule: `apps` lists them instead of
the rule's own `exe`, `class`, `title` and `path`. Each element is one application — a plain
string is its executable (equal, case-insensitive), a table has the conditions of a rule (`exe`,
`class`, `title`, `path`, `match`, `{ any = [...] }`). Every other key of the rule, its window
variants included, applies to all of them.

```toml
[[rules]]
name = "Chat"
apps = ["Discord.exe", "Telegram.exe", { exe = "slack.exe", class = "Chrome_WidgetWin_1" }]
action = "tile"
workspace = "Comms"
stack = "chat"

  [[rules.windows]]           # the call windows of every chat application
  title = { contains = "Call" }
  action = "float"

[[rules]]
exe = "Telegram.exe"          # Telegram's own rule wins over the group
workspace = "Main"
```

* **An application's own rule wins over its group**, wherever the two stand in the file: the
  rules of app groups apply before all other rules, so every key the own rule sets replaces the
  group's. That includes the action: the group's `ignore` gives way to the application's own
  `tile`, and its own `ignore` wins over the group's action (also over `manage`).
* An application in several groups: the groups apply in their order (a later group wins key by
  key), and an `ignore` of one group wins over the others, as between rules.
* A rule has either `apps` or conditions of its own; `tesserac check` reports a rule with both,
  an application without a condition and `match` on the group itself (it has no effect there).
  Every application counts towards the limit of 64 alternatives per rule.
* The *App rules* page lists the groups above the applications. It creates groups, adds and
  removes applications, and offers to turn the rules of applications with the same settings into
  one group where the result behaves the same.

### Conditions (matchers)

`exe`, `class`, `title` and `path` take a matcher:

* a string: the value equals the string (case-insensitive), e.g. `exe = "firefox.exe"`;
* a pattern table with exactly one operator:

| Key | Type | Default | Description |
|---|---|---|---|
| `case_sensitive` | bool |  | Compare case-sensitively (default: case-insensitive). |
| `contains` | string |  | The value contains this string. |
| `ends_with` | string |  | The value ends with this string. |
| `equals` | string |  | The value equals this string. |
| `negate` | bool |  | Inverts the condition. |
| `regex` | string |  | The value matches this regular expression. |
| `starts_with` | string |  | The value starts with this string. |

* a list of matchers that must all match, e.g.
  `title = [{ contains = "Meeting" }, { starts_with = "Zoom", negate = true }]`;
* `{ any = [...] }`: at least one of the matchers must match, e.g.
  `title = { any = [{ contains = "YouTube" }, { contains = "Twitch" }, "Netflix"] }`.

### Alternatives (`any`)

Conditions on *one* property offer alternatives with `{ any = [...] }` (see above; lists and
`any` can be nested). Conditions on *different* properties all have to match by default;
`match = "any"` makes one of them enough:

```toml
[[rules]]
exe = "app.exe"
action = "tile"

  [[rules.windows]]
  # Its dialogs by their class, or its settings window by its title.
  match = "any"
  class = "#32770"
  title = { starts_with = "Preferences" }
  action = "float"
```

In a rule, `match = "any"` concerns its `class`, `title` and `path`: the `exe` must match in any
case (`exe = "app.exe"`, `match = "any"`, `class = "Popup"`, `title = "Palette"` are the popups
and the palette of that application). In a window variant it concerns the variant's own
conditions; the rule's conditions must match in any case.

Tessera turns alternatives into rules of their own (one per alternative, in the place of the rule
or variant), so a window that two alternatives match gets the same settings twice. A rule with
its variants may make at most 64 such rules; `tesserac check` reports a rule with more (split it).

Regular expressions use the [regex](https://docs.rs/regex) syntax and are case-insensitive unless
`case_sensitive = true`.

### Actions

| `action` | Meaning |
|---|---|
| `"ignore"` | Never manage the window. Wins over every other rule. |
| `"manage"` | Manage the window even if the heuristics would not (empty title, tool window, popup, ...) and tile it; with a `geometry` (or `sticky = true`, `scratchpad = true`) it floats. |
| `"tile"` | Tile the window if the heuristics manage it, also where they would let it float (a dialog). Like `float`, it does not take windows the heuristics ignore: an application's popups, menus and drag images stay unmanaged. |
| `"float"` | Float the window if the heuristics manage it. Popups, menus, notifications, tool windows and other windows the heuristics ignore stay unmanaged and untouched, also with a `geometry`, `workspace` or `monitor` in the rule. |
| (none) | Use the heuristics (dialogs float, tool windows and popups are ignored). |

`float` and `tile` decide *how* a window is managed, not *whether* (like komorebi's
`floating_applications`); only `manage` (and the `manage` command) takes a window the heuristics
ignore. A rule such as `exe = "Code.exe"`, `action = "tile"`, `stack = "Code"` tiles VS Code's
windows into their stack, but not the window that shows a tab while you drag it. Likewise a rule
such as `exe = "chrome.exe"`, `action = "float"` with a `geometry` floats Chrome's windows, but
leaves its download bubble, menus and other popups where Chrome puts them. To take a window the heuristics ignore and let it float, use
`action = "manage"` with a `geometry` (or `sticky = true`), narrowed down to that window, for
example by its `class` or `title`.

Some windows are never managed, also not by `manage` or the `manage` command: windows that let
clicks through (`WS_EX_TRANSPARENT`, such as overlays), drag images (class `SysDragImage`, the
window in which Windows shows what is dragged, also for Chromium and Electron applications), and
windows narrower or lower than 8 pixels. Tessera does not move them or put them into a stack.

Whether a window is managed in any case follows from *all* matching rules: one with
`action = "manage"` is enough, in whatever order, also one of the community rules
(they manage some windows the heuristics would ignore, such as Everything or console windows).
How it is managed follows the action that applies: a later `float`, `geometry` or
`sticky = true` lets it float, as komorebi does for a window in both `manage_rules` and
`floating_applications`. An `ignore` of yours still wins.

Your actions also win over the community rules, with one exception: a community `ignore` that
concerns only some windows of an application (for instance its dialogs, by their class) gives
way only to a rule of yours that looks at the class too. `exe = "idea64.exe"` with
`action = "tile"` tiles the IDE but leaves its dialogs ignored. `tesserac rules community`, the
*App rules* page and the log name the community rules that keep windows of your rules ignored;
see [`[community_rules]`](#community_rules).

### Placement

`workspace` (name or 0-based index) and `monitor` (configured `name` or 0-based index) place a
window. `enforce = "initial"` (default) applies the placement once, when the window first
appears; `enforce = "always"` also whenever the window is shown again or changes its title.
`slot = 0` puts the window into the main position of the layout, `follow = true` switches to the
target workspace when the window opens there.

### Always on top

`always_on_top = true` keeps a window above all other windows, like the "always on top" option
some applications have; `always_on_top = false` takes it away from a window whose application
puts itself on top. Without the key the application decides, as before.

```toml
# A small floating notepad stays above the other windows.
[[rules]]
name = "Notes"
exe = "notepad.exe"
action = "float"
geometry = { x = "70%", y = "5%", width = "28%", height = "40%" }
always_on_top = true

# This application puts itself on top; it should not.
[[rules]]
exe = "Overlay.exe"
always_on_top = false
```

* The key works in a rule, in a window variant (`[[rules.windows]]`) and in an app group (`apps`);
  an app's own rule wins over its group. For the windows of the scratchpad there is also
  [`scratchpad.always_on_top`](#scratchpad).
* The state applies while Tessera manages the window, tiled or floating, also while it is hidden
  on another workspace. Its dialogs follow it. Like the title bar, it is only set on windows
  Tessera manages: for a popup or tool window add `action = "manage"`.
* `always_on_top = false` does not apply to dialogs (owned windows), also not through a window
  variant: Windows keeps a dialog above the window it belongs to, and taking the state from a
  dialog takes it from that window too. Dialogs follow their window.
* Tessera reads the window's state whenever the window reports something (it gets the focus,
  changes its title, is shown, maximized or restored). Windows carries Tessera's request out a
  moment later, so reports within the first 0.4 seconds that still show the old state are not
  taken as a change. An application that changes it back is corrected then, at most four times
  within ten seconds (Tessera's first request does not count); after that Tessera tries again once
  the ten seconds are over, so that it does not fight an application that keeps changing it.
* When Tessera releases the window (`unmanage`, community rules that ignore it now), when no rule
  sets the key any more (also when a rule of yours ignores the window now) and when Tessera stops,
  the window gets back the state it had before Tessera first changed it. A change you make in the
  application while the window already has the state the rule asks for goes unnoticed: the
  earlier state comes back all the same. After a crash the next start gives it back (the recovery
  list records it).
* Taking the state away places the window above the other windows that are not always on top.
* A window of an elevated program keeps its state while Tessera does not run elevated (Windows
  does not let it change the window).

### Stack groups

`stack` names a group of windows that share one stack (one tile, with the stackbar to switch
between them):

```toml
[[rules]]
exe = "Discord.exe"
stack = "chat"

[[rules]]
exe = "Telegram.exe"
stack = "chat"

[[rules]]
exe = "Spotify.exe"
stack = "media"
workspace = "music"
# Discord and Telegram share a stack; Spotify gets a stack of its own on "music".
```

* When Tessera places a tiled window of a group on a workspace and a tiled window of the same
  group is already there, the window joins that window's stack. With several stacks of the group
  on the workspace, it joins the one that had the focus last.
* Otherwise the window gets a tile of its own as usual (by `slot` and
  `general.new_window_position`; also with `new_window = "append"`, so that it does not end up in
  the stack of an unrelated window).
* The group goes before `general.new_window`, and `slot` is ignored while the group's stack
  exists. Windows without a group behave as before.
* Groups apply per workspace: a window of the group on another workspace does not count.
* On a workspace without tiling (`tiling = false`, `toggle-tiling`) Tessera stacks nothing:
  such a workspace draws no stackbars, so the windows behind the front window of a stack would be
  out of reach. Every new window gets a tile of its own there, also with
  `new_window = "append"`. Stacks that existed before tiling was switched off (a group's or your
  own) stay as they are, without stackbars: switch tiling on again to reach their other
  windows, or `unstack` them first.
* Floating (`action = "float"`, `geometry`), sticky and ignored windows are not stacked;
  `tesserac check` warns about a rule that combines `stack` with one of them, and about an empty
  group name (which Tessera ignores).
* Group names ignore surrounding spaces and the case of ASCII letters, like workspace names
  (`"Chat"` and `"CHAT"` are one group, `"ärzte"` and `"ÄRZTE"` two). Like every attribute, the
  last matching rule that sets `stack` wins (rules that the policy appends come last), and a rule
  with `stack` counts as placement: it lifts a community `ignore` it covers, like `workspace`.
* You can move a window out of its stack at any time; Tessera does not put it back on its own,
  only the next time it places the window. Restoring a session after a restart and reconnecting a
  monitor keep the stacks as they were.

Tessera places a window, and stacks it, in these cases:

* **It starts managing the window**: the window opens, or it is shown again after Tessera had let
  it go. With `window_hiding = "hide"` (the default) Tessera lets a window go that its
  application hides, for example when Discord closes to the tray; when it comes back it is
  managed anew and joins the group's stack again, also if you had taken it out. The window comes
  to the front of the stack and takes the focus of the workspace, as with
  `general.new_window = "append"`.
* **A rule with `enforce = "always"` brings it to another workspace** (when it is shown again or
  changes its title, or right away for a rule added with a command such as `workspace-rule`).
  The window joins the stack behind the window in front: what you see and
  the focus do not change. If you are working in the window itself and the stack is on screen,
  it comes to the front of the stack and keeps the focus; if the workspace is not on screen, the
  focus goes to the next window of the workspace you are on, as with `send-to-workspace` (also
  for a window without a group).

These do not place the window, so it keeps its tile: restoring it from the minimized state,
its return from another virtual desktop, `toggle-float` back to tiling, a reload of the
configuration, and your own commands (`move-to-workspace`, `unstack`, ...).

**Minimizing keeps stacks**, with or without a group. A window you minimize out of a stack
returns into that stack when you restore it: at its former place, in front and focused. If you
moved the stack meanwhile (`move`, `move-to-workspace`, dragging it to another monitor), the
window follows it. It joins the first former stack mate that is still tiled, also one you have
given a tile of its own meanwhile. It gets a tile of its own, at its former position, only if
none of them is tiled any more (closed, minimized or floating), or if they are on a workspace
without tiling (it draws no stackbars). Tessera remembers the stack across a restart. A window
that had a tile of its own returns to a tile of its own.

### Geometry and sticky windows

`geometry` gives floating windows a fixed size and position relative to the work area:

| Key | Type | Default | Description |
|---|---|---|---|
| `height` | pixels or `"NN%"` |  | Window height. |
| `width` | pixels or `"NN%"` |  | Window width. |
| `x` | pixels or `"NN%"` |  | Horizontal offset from the left edge of the work area (`None` centres the window). |
| `y` | pixels or `"NN%"` |  | Vertical offset from the top edge of the work area (`None` centres the window). |

A bare number is pixels, a percentage is written as a string: `width = 99` is a window 99 pixels
wide, `width = "99%"` almost as wide as the work area. Pixels can also be written with their
unit, `width = "99px"`. `tesserac check` warns about a geometry that is so small that percent was
probably meant (every value a bare number of at most 100 and the window smaller than 150 × 150
pixels); a small window that is meant so is written with `px` (`width = "100px", height =
"56px"`) and does not warn. The settings show the unit (px or %) next to each number.

`sticky = true` keeps a floating window visible on every workspace of its monitor.

### Options

| Option | Meaning |
|---|---|
| `"layered"` | Manage the window although it has the `WS_EX_LAYERED` style (e.g. Steam). The other heuristics stay active. |
| `"slow-start"` | Wait `general.slow_start_delay_ms` before managing the application's windows. |
| `"tray-and-multi-window"`, `"object-name-change"`, `"border-overflow"` | Accepted for komorebi compatibility; Tessera handles these cases for every application. |

## [community_rules]

komorebi's users maintain rules for applications with unusual windows (ghost windows, splash
screens, applications that must float) in a shared file: `applications.json` in the repository
[LGUG2Z/komorebi-application-specific-configuration](https://github.com/LGUG2Z/komorebi-application-specific-configuration)
(branch `master`, MIT licence). Tessera downloads this file regularly and applies its rules
automatically, so applications work well without rules of your own.

| Key | Type | Default | Description |
|---|---|---|---|
| `enabled` | bool | `true` | Download the community rules regularly and apply them. `false`: no download and no community rules. |
| `exclude` | list of strings | `[]` | Entries that are not applied: application names as listed in the file (`"Steam"`) or executables (`"steam.exe"`). No community rule applies to the windows of an excluded executable, or of the executables an excluded entry names, also no rule of another entry that only looks at the class or title. A shared host process (named by several entries, or such as `ApplicationFrameHost.exe`) loses only the excluded entry's rules unless it is named itself. Case-insensitive. |
| `interval_hours` | integer | `24` | Hours between checks for a new version (1 to 720). |
| `url` | string | the community file | HTTPS address of the file (`https://raw.githubusercontent.com/LGUG2Z/komorebi-application-specific-configuration/master/applications.json`); point it at a copy on an internal server if you like. Only `https://` addresses are accepted. |

```toml
[community_rules]
enabled = true
interval_hours = 24
exclude = ["Steam", "firefox.exe"]
```

**Precedence.** The community rules form their own layer: **below** the rules of your file, the
machine defaults and the policy, and **above** the built-in heuristics. Within the community
layer komorebi's semantics apply (`ignore` wins). Your rules win over it:

* An action of yours replaces the community's action: `action = "ignore"` ignores a window it
  manages or floats, `action = "tile"` tiles a window it floats. For a community `ignore` see
  below.
* A rule of yours that only makes sense for a managed window lifts a community `ignore`: one
  that places the window (`workspace`, `monitor`, `slot`, `follow`), gives it a `geometry`,
  makes it `sticky`, or sets its `border`, `transparency`, `titlebar` or `always_on_top`, or the
  option `layered` or `slow-start`. The window is managed (by the usual heuristics) and placed. A rule with
  `exe = "Zoom.exe"` and `workspace = "chat"` keeps working although the community file ignores
  `Zoom.exe`. A rule of yours with `action = "manage"`, `"float"` or `"tile"` lifts it too.
* A community `ignore` gives way only to a rule of yours that **looks at every property it
  looks at**: for each of `exe`, `class`, `title` and `path` that the community rule has a
  condition on, your rule has one too that narrows the property down:
  * For `exe` and `path`, your condition has to **name the application**. A negated condition
    (`exe = { equals = "x.exe", negate = true }`) or one that every program satisfies
    (`regex = ".*"`, `ends_with = ".exe"`, `path = { contains = "\\" }`,
    `path = { starts_with = "C:\\Program Files" }`) does not. Tessera tries the condition with
    two made-up programs, each installed in the usual places: `C:\Program Files`,
    `C:\Program Files (x86)`, `WindowsApps`, `AppData\Local`, `AppData\Local\Programs`,
    `AppData\Roaming`, `C:\Windows` and `System32`, the root of every drive (`C:\` to `Z:\`) and
    a network share (`\\server\share`); the per-user places (`AppData\Local`,
    `AppData\Local\Programs`, `AppData\Roaming`) in your own profile and in every profile a
    `path` condition names (`C:\Users\<name>\…`, whatever the user name). A condition that both
    programs satisfy in one of these places only names a place, not an application, and does
    not count (`path = { starts_with = "D:\\" }`,
    `path = { contains = "\\AppData\\Roaming\\" }`,
    `path = { starts_with = "C:\\Users\\me\\AppData\\Roaming\\" }`). A folder
    of your own that holds several programs (`D:\Apps\`) cannot be told from the folder of one
    application and counts. A `path` condition that names the application also counts for `exe`
    (`path = { ends_with = "\\zoom.exe" }`).
  * For `class` and `title`, a condition counts if it narrows them down
    (`class = "SunAwtDialog"`, `class = { starts_with = "Sun" }`), but not one that every window
    satisfies (`regex = ".*"`). A negated condition (`class = { equals = "SunAwtFrame",
    negate = true }`) is satisfied by almost every window; it counts only in a rule that also
    names the application (`exe = "idea64.exe"` with it: every window of the IDE except its
    main window). A negated title also counts next to a condition that narrows the class down
    (`class = "Ableton Live Window Class"` with `title = { contains = "Ableton",
    negate = true }`: the dialogs of an application, an exact copy of a community `ignore`).
    A narrowed title does not make a negated class count: `title = { contains = " - " }` with
    `class = { equals = "Chrome_WidgetWin_1", negate = true }` lifts only the `ignore`s the
    title condition alone lifts. On its own or next to other negated or catch-all conditions
    (`class = { equals = "Shell_TrayWnd", negate = true }`,
    `title = { equals = "", negate = true }`: a style rule for all windows) it does not count.

  An `ignore` of a whole application (only `exe`) gives way to every rule of yours that names
  the application. Many community `ignore`s concern only some windows of an application: the
  dialogs of the JetBrains IDEs (`class = "SunAwtDialog"`), Photoshop's dialog boxes, plug-in
  or picture-in-picture windows. They stay in force when you place the application with
  `exe = "idea64.exe"` and `workspace = "code"`, or tile it with `action = "tile"`, so these
  windows are not managed. A rule of yours that does not name the application (only a `class`
  or `title`, such as a rule that floats all dialogs, or a style rule for every program such as
  `exe = { equals = "x.exe", negate = true }`, `titlebar = false`) does not lift a community
  `ignore` of an application. An `ignore` of yours always wins.
* Whether a community `ignore` is lifted does not depend on the order of your rules: if one of
  your matching rules covers it (and wants the window managed: an action other than `ignore`,
  or one of the attributes above), the actions of **all** your matching rules apply as usual,
  also those of rules before it. Without community rules the result is the same.
* Every other attribute you set overrides the community's. Options (`layered`, `slow-start`,
  ...) and `transparency = false` of matching community rules still apply unless your rule sets
  them otherwise.

**To manage windows that a community `ignore` keeps ignored**, either write a rule for them
that looks at what the community rule looks at, e.g. `exe = "idea64.exe"`,
`class = "SunAwtDialog"`, `action = "float"`, or take the application out of the community
rules with `exclude`: `exclude = ["IntelliJ IDEA"]` or `exclude = ["idea64.exe"]`. An excluded
executable, and every executable an excluded entry names, is left alone by **all** community
rules, also by rules of other entries that only look at the class or title. That matters because
entries share such rules: nine JetBrains entries ignore `class = "SunAwtDialog"`, four Office
entries `_WwB`, Firefox and Zen Browser `MozillaDialogClass`. An entry that names no executable
(Unity's `UnityWndClass`) can only be excluded as a whole.

A **shared host process** is the exception: an executable that more than one entry names, or a
process that hosts the windows of many applications (`ApplicationFrameHost.exe` for Store apps,
`javaw.exe`, `msedgewebview2.exe`, `dllhost.exe`, `rundll32.exe`, `mmc.exe`, …). Excluding an
entry that names one leaves out only that entry's rules; the host stays under the other
entries' rules. `exclude = ["MaxxAudioPro"]` (its entry ignores `ApplicationFrameHost.exe` with
the title `MaxxAudioPro`) manages MaxxAudioPro, and the calculator, another Store app, stays
ignored. To take every window of a host out of the community rules, name its executable:
`exclude = ["ApplicationFrameHost.exe"]`.

`tesserac rules community` and the settings application list:

* **overridden:** the community rules that your rules override: another action of yours, or a
  lifted `ignore`. A community `manage` with a `tile` or `float` of yours is not listed: the
  `manage` still takes the windows, your action says how they are managed;
* **still ignored:** the community `ignore`s that keep some windows of a rule of yours ignored,
  because your rule does not cover them (e.g. IntelliJ IDEA's `class = "SunAwtDialog"` for a rule
  with `exe = "idea64.exe"`), with the property your rule would have to look at as well. Listed
  where the community rule or its entry names the executable your rule names. A class rule of an
  entry without an executable (`UnityWndClass` for a Unity-based program you tile by its
  executable) cannot be foreseen: when such a window appears, the log says which community rule
  keeps it ignored and what your rule does not look at (once per program and window class).

Both are found the way windows are matched: for each community rule and each rule of yours that
can change what it does, a window that both describe is built from their conditions (e.g. the
executable of the community rule and the title your rule looks for; a regular expression gets
an example string from its syntax), and all community rules and all your rules are evaluated for
it. A community rule and a rule of yours are compared where they are about the same windows: for
an `ignore`, a rule of yours that covers it, or a rule for the same application; for another
action, a rule of yours that narrows down a property the community rule looks at. Limits:

* The built window has only the properties the two rules look at. A narrow community `ignore`
  (one that looks at the class or title) counts as overridden only if your rules also win for
  windows that the entry's other `ignore`s describe as well: Firefox's picture-in-picture
  window also has the class of its dialogs, which the community ignores too, so a rule of yours
  with `exe = "firefox.exe"` and `title = "Picture-in-Picture"` does not override it (the class
  `ignore` is listed as still in force instead).
* Community rules with regular expressions that no example string can be built for are not
  checked.
* Runtime rules (`manage-rule`, `workspace-rule`, ...) are not included: they are evaluated the
  same way, but the status only describes the rules of the configuration.

Each entry becomes one rule per identifier, converted like
`tesserac migrate` converts `applications.json` (see
[migration.md](migration.md#applicationsjson)); identifiers that cannot be converted are skipped
and listed by `tesserac rules community`. The entries are read in alphabetical order (the
community file is sorted that way).

**Updates.** Tessera checks for a new version shortly after it starts when the cached version is
older than `interval_hours`, and then every `interval_hours`. It sends a conditional request
(`If-None-Match`), so an unchanged file costs a short "not modified" answer. A new version
replaces the rules at once, and so does a change of `[community_rules]`. The windows that are
already managed follow them: a window the new rules ignore is released (it stays where it is,
visible), a tiled window they float floats, and a visible window they no longer ignore (e.g.
after adding its entry to `exclude`, or after `enabled = false`) is managed. The log notes how many rules were added and
removed. A download that fails, is larger than 4 MiB, exceeds the limits below or is not a valid
rule file is discarded: the last good version stays in use and the check is retried after
2 minutes, then after twice as long each time (at most 6 hours; a failed `tesserac rules update`
does not lengthen this). Without network access the cached version is used; on the very first
start Tessera runs without community rules until the first download, 3 seconds after the start,
succeeds (with a cache that is due, the check waits 15 seconds, so that the network is up).

**What the file can do.** The community file is trusted the way komorebi trusts it, but it can
only contain window rules: they decide whether and how windows are managed and never start
programs or change other settings. `exclude`, your own rules or `enabled = false` override it.
What its rules may cost is limited, so that a broken or hostile file (from the repository, a
mirror or a proxy) cannot slow down window management or fill the memory:

| Limit | Value | When exceeded |
|---|---|---|
| Size of the download | 4 MiB | the file is rejected |
| Rules | 10 000 | the file is rejected |
| Conditions | 20 000 in all, 32 per rule | the file is rejected / the rule is skipped |
| Length of a condition (string or regular expression) | 1 KiB | the rule is skipped |
| Regular expressions | 256 in all | the file is rejected |
| Compiled size of one regular expression | 64 KiB (its matching cache: 256 KiB) | the rule is skipped |
| Compiled size of all regular expressions | 4 MiB | the file is rejected |

Rules with invalid patterns are skipped too; skipped rules are listed by
`tesserac rules community`. A rejected download keeps the last good version, and a cache that
exceeds the limits (edited, or written by an older version) is not used and is downloaded again.
The community file of October 2026 uses a fraction of every limit (368 rules, 424 conditions,
37 regular expressions in 0.4 MiB). With the limits, converting and compiling the largest
possible file takes well under a second on the background thread, and evaluating all community
rules for a window a few milliseconds the first time and microseconds afterwards (the real file:
about 5 µs).

**Status and manual update.** `tesserac rules community` shows whether the rules are enabled,
when they were downloaded and checked, when the next check is due, how many applications and
rules are in use, excluded or skipped, and the last error. `tesserac rules update` checks now.
The settings application shows the same on its *App rules* page, with a searchable list of the
community rules where entries can be excluded.

The cache is `%LOCALAPPDATA%\Tessera\community-rules.json` (see [daemon.md](daemon.md#files)).
The download, the conversion and the compilation of the rules happen on a background thread;
window management only swaps the compiled rules in, and reloads of the configuration reuse them.
At start Tessera waits at most half a second for the cached rules to be compiled (the file of
2026 takes about 15 ms) before it manages the open windows; rules that take longer apply to the
windows when they are ready.

## [hotkeys]

Built-in global hotkeys (no whkd or AutoHotkey needed).

| Key | Type | Default | Description |
|---|---|---|---|
| `bindings` | table of command, list of commands or per-application table | `{}` | Key combination → command(s), e.g. `"alt+h" = "focus left"`, or a table with per-application entries (see below). |
| `enabled` | bool | `true` | Register the built-in hotkeys (disable when using whkd/AutoHotkey). |
| `modes` | table of HotkeyMode | `{}` | Binding modes by name (`[hotkeys.modes.<name>]`). |

### Key combinations

A combination is written as modifiers and one key joined with `+`, case-insensitive, spaces
allowed: `"alt+h"`, `"Ctrl + Shift + Enter"`, `"win+oem_4"`.

* Modifiers: `alt`, `ctrl` (`control`), `shift`, `win` (`super`, `meta`); left/right variants
  (`lalt`, `rctrl`, ...) are accepted and mean the same modifier.
* Keys: `a`–`z`, `0`–`9`, `f1`–`f24`, `numpad0`–`numpad9`, `enter` (`return`), `space`, `tab`,
  `escape` (`esc`), `backspace`, `delete`, `insert`, `home`, `end`, `pageup`, `pagedown`, `left`,
  `up`, `right`, `down`, `printscreen`, `pause`, `numlock`, `scrolllock`, `semicolon` (`oem_1`),
  `equal` (`oem_plus`), `comma`, `minus`, `period`, `slash` (`oem_2`), `grave` (`oem_3`),
  `bracketleft` (`oem_4`), `backslash` (`oem_5`), `bracketright` (`oem_6`), `quote` (`oem_7`),
  `oem_102`, `multiply`, `add`, `subtract`, `decimal`, `divide`, `volume_mute`, `volume_down`,
  `volume_up`, `media_next`, `media_prev`, `media_stop`, `media_play_pause`.
* The value is one command or a list of commands executed in order. The
  [command reference](commands.md) (or `tesserac commands`) lists all commands; they use
  komorebic's syntax (a `komorebic` prefix is accepted).

Two bindings with the same combination (in any spelling) are an error, and a binding without
modifiers is a warning (it blocks typing that key).

Bindings of incremental commands (`focus`, `move`, `resize-*`, `cycle-*`, padding adjustments)
repeat while the keys are held; all other bindings fire once per press.

### Application specific bindings

Like whkd's `keys [ App : command ]` blocks, a binding can depend on the application that has the
focus. `apps` maps applications to commands, to `"pass"` (whkd's `"ignore"` is accepted too),
which lets the application receive the key combination itself, or to `[]`, which swallows it
(nothing runs, the application does not receive it). `default` applies to all other
applications; without it they receive the keys.

An application is named by

* the **executable** of the focused window: `"code.exe"` or `"code"` (`.exe` may be omitted), or
* the **file description** of that executable, as Task Manager shows it in the *Processes* tab
  and whkd matches it: `"Google Chrome"` (`chrome.exe`), `"Visual Studio Code"`, `"Firefox"`.
  It is read from the version resource of the executable (`FileDescription` of its first
  language) when a key with application entries is pressed, and cached per executable.

Case does not matter. If one entry names the executable and another matches the description,
the executable wins. Two entries that name the same application (`"Code"` and `"code.exe"`)
are an error. Windows of Store (UWP) applications count as the application they show, not as
`ApplicationFrameHost.exe`.

```toml
[hotkeys.bindings."alt+h"]
default = "focus left"
apps = { "WindowsTerminal.exe" = "pass", "nvim-qt.exe" = "pass" }

[hotkeys.bindings."alt+q"]
default = "close"
apps = { "code.exe" = ["focus left", "close"], "Google Chrome" = [] }
```

A binding is one value when the layers are merged: a binding in the policy replaces the user's
binding of the same keys completely, with all its application entries.

Passing a combination on unregisters the hotkey for a moment and sends the key to the focused
window while you still hold the modifiers, so the application sees the original combination.

### Modes

Binding modes (like i3/sway) activate a set of bindings until an exit key is pressed:

| Key | Type | Default | Description |
|---|---|---|---|
| `bindings` | table of command, list of commands or per-application table | `{}` | Key combination → command(s) while the mode is active. |
| `enter` | string |  | Hotkey that enters the mode. |
| `exit` | list of string | `["escape", "enter"]` | Hotkeys that leave the mode (default: escape and enter). |
| `oneshot` | bool | `false` | Leave the mode after the first command. |

```toml
[hotkeys.modes.resize]
enter = "alt+r"
exit = ["escape", "enter"]

[hotkeys.modes.resize.bindings]
"h" = "resize-edge left increase"
"l" = "resize-edge right increase"
```

A mode's `enter` key must differ from every global binding and from the `enter` key of every
other mode.

## [bar]

The built-in status bar (`tessera-bar`), started by the daemon when `enabled = true` and
`daemon.start_bar = true`. Widgets, their format placeholders, mouse actions and styling are
described in [bar.md](bar.md); this section lists every key.

Lengths (`height`, `margin`, paddings, radii, widths, spacing) and font sizes are logical pixels
(device independent pixels, 1/96 inch): they are scaled with the monitor's DPI setting, so
`height = 32` is 48 physical pixels at 150 %, and `font_size = 13` is about 10 pt.

| Key | Type | Default | Description |
|---|---|---|---|
| `accent` | colour | `"#89b4fa"` | Highlight colour: the focused workspace (text and a translucent highlight behind it). |
| `backdrop` | `"none"` \| `"blur"` \| `"acrylic"` \| `"mica"` | `"none"` | Material behind a translucent `background`: `"blur"` (Windows 10 and 11), `"acrylic"` (blur with noise, Windows 10 1803 or newer) or `"mica"` (Windows 11 22H2 or newer; shown in its inactive look, see [bar.md](bar.md#backdrops)). |
| `background` | colour | `"#1e1e2eee"` | Background colour; the alpha channel controls transparency (`"#00000000"`: only the widgets are visible). |
| `border_color` | colour | `"#45475a"` | Colour of the bar's border (and the default of the widgets' `border_color`). |
| `border_width` | number | `0.0` | Width of the bar's border (0–20; 0 = no border). |
| `center` | list of widget names | `["clock"]` | Widgets in the centre. |
| `corner_radius` | number | `0.0` | Corner radius of the bar's background (0–100). |
| `critical_color` | colour | `"#f38ba8"` | Text of widgets at or above their `critical` threshold. |
| `enabled` | bool | `true` | Run the bar. Set to `false` while it runs, the bar exits. |
| `font_family` | string | `"Segoe UI Variable Text"` | Text font (falls back to Segoe UI when it is not installed). |
| `font_size` | number | `13.0` | Text size in logical pixels (4–72). |
| `foreground` | colour | `"#cdd6f4"` | Default text colour. |
| `height` | integer | `32` | Height of the bar (16–200). |
| `hide_on_fullscreen` | bool | `true` | Hide the bar while a fullscreen application covers its monitor. |
| `icon_font_family` | string | `"Segoe Fluent Icons"` | Font of the widget icons (falls back to Segoe MDL2 Assets, then to the text font). |
| `left` | list of widget names | `["workspaces", "layout", "title"]` | Widgets on the left side. |
| `margin` | `{ left, top, right, bottom }` | all `0` | Space around the bar (a margin gives a floating look). The space a bar reserves includes its top and bottom margin. |
| `monitors` | `"all"`, `"primary"` or a list of monitors | `"all"` | Monitors that show a bar. A list holds monitor indices (as in `tesserac state`), `"primary"` and names; a name matches the `name` of a `[[monitors]]` entry, a part of the model name (`tesserac monitor-information`) or the device id, ignoring case: `[0, "primary", "DELL U2720Q"]`. |
| `muted` | colour | `"#6c7086"` | De-emphasised content: empty workspaces, a muted volume, paused media, separators. |
| `overrides` | list of tables | `[]` | Settings for some monitors, see [`[[bar.overrides]]`](#baroverrides). |
| `padding` | number | `8.0` | Space between the bar's edges and the first and last widget (0–200). |
| `position` | `"top"` \| `"bottom"` | `"top"` | Monitor edge the bar is attached to. |
| `reserve_space` | bool | `true` | Reserve the bar's band at the monitor edge (as a shell AppBar): Windows shrinks the work area, so maximised and tiled windows never overlap the bar, and work area offsets come on top of it. With `false` the bar floats above the windows and the work area stays as it is: give the edge a work area offset (`general.global_work_area_offset` or `[[monitors]] work_area_offset`) of at least `margin.top + height + margin.bottom` (times the monitor's scaling with `layout.scale_with_dpi = false`; also for `[[bar.overrides]]` that move or enlarge the bar), or the bar covers the edge of tiled windows (`tesserac check` warns, for the monitor of each `[[monitors]]` entry by itself). |
| `right` | list of widget names | `["media", "cpu", "memory", "network", "volume", "battery", "power"]` | Widgets on the right side. |
| `warning_color` | colour | `"#f9e2af"` | Text of widgets at or above their `warning` threshold. |
| `widget_background` | colour |  | Background "pill" behind every widget (none = transparent). |
| `widget_corner_radius` | number | `6.0` | Corner radius of the pills and of the focused workspace highlight. |
| `widget_hover_background` | colour |  | Background of a widget while the mouse is over it (none = no hover effect). |
| `widget_padding` | number | `8.0` | Horizontal space inside each widget cell (0–100). |
| `widget_spacing` | number | `6.0` | Space between widgets and between the cells of a widget (0–100). |
| `widgets` | table of widget tables | `{}` | Widget instances, see [`[bar.widgets.<name>]`](#barwidgetsname). |

### [[bar.overrides]]

Settings of the bars on some monitors. Every key an entry gives replaces the `[bar]` key on the
monitors its `monitors` selects; when several entries select a monitor, later entries win. All
other keys (colours, fonts, the widget tables) are shared. See
[bar.md](bar.md#different-bars-per-monitor).

| Key | Type | Default | Description |
|---|---|---|---|
| `center` | list of widget names |  | Widgets in the centre on these monitors. |
| `height` | integer |  | Height of the bar (16–200). |
| `left` | list of widget names |  | Widgets on the left side on these monitors. |
| `margin` | `{ left, top, right, bottom }` |  | Space around the bar. |
| `monitors` | `"all"`, `"primary"` or a list of monitors | `"all"` | The monitors the entry applies to (same syntax as `bar.monitors`). |
| `padding` | number |  | Space between the bar's edges and the first and last widget. |
| `position` | `"top"` \| `"bottom"` |  | Monitor edge. |
| `right` | list of widget names |  | Widgets on the right side on these monitors. |

### [bar.widgets.<name>]

A widget is referenced by name in `left`, `center` or `right` (of `[bar]` or of an override).
The name of a built-in type can be used without a table (`"clock"`, `"cpu"`, ...); a table
configures it, and further instances of a type need a table with `type`. `weather` needs a table
with a place and `custom` one with a `command` (`tesserac check` reports them otherwise). Keys
that do not apply to a widget's type are ignored.

| Key | Type | Default | Description |
|---|---|---|---|
| `active_format` | string |  | `workspaces`: format of the focused workspace (default: `format`). |
| `alt_format` | string |  | Shown instead of `format` after a left click (or the `toggle-alt` action). |
| `background` | colour |  | Pill colour of this widget (default: `bar.widget_background`). |
| `border_color` | colour |  | Colour of the widget's border (default: `bar.border_color`). |
| `border_width` | number |  | Width of a border around the widget's background (0–20; default: none). |
| `command` | string |  | `custom`: the command line; its first output line is shown. |
| `corner_radius` | number |  | Corner radius of the widget's background, border and highlight (0–100; default: `bar.widget_corner_radius`). |
| `critical` | number |  | Critical threshold in percent for `cpu`, `memory`, `disk`, `gpu` (at or above) and `battery` (at or below). |
| `empty_format` | string |  | `workspaces`: format of empty workspaces (default: `format`). |
| `fallback` | `"title"` \| `"hide"` |  | `lyrics`: what it shows while a track has no synchronized lyrics, while they are looked up and when they cannot be fetched: artist and title, muted (the default), or nothing. |
| `font_family` | string |  | Text font of this widget (default: `bar.font_family`; icons keep `icon_font_family`). |
| `font_size` | number |  | Text and icon size of this widget in logical pixels (4–72; default: `bar.font_size`). |
| `font_weight` | 1–1000 or a name |  | `400` normal, `700` bold, or `"thin"`, `"extra-light"`, `"light"`, `"normal"`, `"medium"`, `"semi-bold"`, `"bold"`, `"extra-bold"`, `"black"` (default: normal). |
| `foreground` | colour |  | Text colour (default: `bar.foreground`; warning, critical and muted states keep the bar's colours). |
| `format` | string |  | What the widget shows: placeholders in braces (see [bar.md](bar.md#format-strings)); a [chrono strftime](https://docs.rs/chrono/latest/chrono/format/strftime/) format for `clock` (`%-d` for a day without leading zero; `tesserac check` warns about an invalid one, the bar then shows `%H:%M`). |
| `hide_empty` | bool |  | `workspaces`: hide empty workspaces (the focused one stays visible). |
| `hover_background` | colour |  | Background while the mouse is over the widget (default: `bar.widget_hover_background`). |
| `icon` | string |  | Icon glyph for `{icon}`, drawn with `icon_font_family` (`""` removes the default icon). |
| `icon_size` | integer |  | `taskbar`: size of the program icons in logical pixels (8–64; default 16). |
| `icons` | table of strings |  | Icons for `{icon}` by state: by layout name for `layout`, by workspace name for `workspaces`, e.g. `{ bsp = "\uE80A" }`. |
| `interface` | string |  | `network`: the interface alias or description (default: every connected physical interface). |
| `interval_ms` | integer |  | Refresh interval of polled widgets (default depends on the type; at least 100, 1000 for `custom`, `wifi`, `bluetooth` and `brightness`, 600000 for `weather`). |
| `label` | string |  | Text of `text` and `separator` widgets. |
| `latitude` | number |  | `weather`: latitude of the place in degrees (with `longitude`, instead of `location`). |
| `location` | string |  | `weather`: a place name, looked up once with Open-Meteo's geocoding (e.g. `"Berlin"`). |
| `longitude` | number |  | `weather`: longitude of the place in degrees. |
| `lyrics_dir` | string |  | `lyrics`: a folder with `.lrc` files named `Artist - Title.lrc` or `Title.lrc`; they win over the cache and LRCLIB. |
| `margin` | number |  | Extra space on both sides of the widget, outside its background (0–100). |
| `max_length` | integer |  | Truncate the text to this many characters (an ellipsis is added). `lyrics` keeps the end of a long line instead (default 60). |
| `menu` | list of entries |  | `power`: the entries of the menu (default: lock, sleep, sign out, restart, shut down). An entry is a built-in action — `"lock"`, `"sleep"`, `"hibernate"`, `"sign-out"`, `"restart"`, `"shut-down"`, `"display-off"` or `"separator"` — or a table `{ label, action, command, confirm }` with a `label` and either an `action` or a `command` (any `tesserac` command), and `confirm = true/false` to ask first (or not). |
| `offline_label` | string |  | `workspaces`, `layout`, `title`: text shown while the window manager is not running (`""` hides the widget). |
| `offset_ms` | integer |  | `lyrics`: shifts the lyrics in time in milliseconds (-10000 to 10000; default 0); positive values show the words later. |
| `on_click` | action or list of actions |  | Action(s) on a left click, replacing the built-in behaviour (see below). |
| `on_middle_click` | action or list of actions |  | Action(s) on a middle click. |
| `on_right_click` | action or list of actions |  | Action(s) on a right click. |
| `on_scroll_down` | action or list of actions |  | Action(s) when scrolling down over the widget. |
| `on_scroll_up` | action or list of actions |  | Action(s) when scrolling up over the widget. |
| `online` | bool |  | `lyrics`: look lyrics up on LRCLIB, sending title, artist, album and length of the track to lrclib.net (default `true`; see [bar.md](bar.md#lyrics-05-s)). |
| `padding` | number |  | Horizontal space inside the widget's cells (0–100; default: `bar.widget_padding`). |
| `path` | string |  | `disk`: the drive or folder to report (default `C:\`). |
| `populated_format` | string |  | `workspaces`: format of workspaces with windows (default: `format`). |
| `reveal` | `"word"` \| `"line"` |  | `lyrics`: build the line up word by word as it is sung (the default) or show each line whole. |
| `scope` | `"all"` \| `"monitor"` \| `"workspace"` |  | `taskbar`: every window (the default), the windows on the bar's monitor, or those of its focused workspace (see [bar.md](bar.md#taskbar)). |
| `step` | integer |  | `volume`, `microphone`, `brightness`: percentage points per scroll step, over the widget and over its slider (1–100; default 2, brightness 5). |
| `tooltip` | string |  | Tooltip format (same placeholders as `format`; a strftime format for `clock`). |
| `type` | `"workspaces"` \| `"layout"` \| `"title"` \| `"clock"` \| `"cpu"` \| `"memory"` \| `"disk"` \| `"network"` \| `"battery"` \| `"volume"` \| `"media"` \| `"lyrics"` \| `"keyboard-layout"` \| `"uptime"` \| `"custom"` \| `"text"` \| `"separator"` \| `"power"` \| `"microphone"` \| `"wifi"` \| `"bluetooth"` \| `"brightness"` \| `"gpu"` \| `"weather"` \| `"tray"` \| `"taskbar"` |  | Widget type; may be omitted when the widget name is a type. |
| `units` | `"metric"` \| `"imperial"` |  | `weather`: °C and km/h (the default) or °F and mph. |
| `warning` | number |  | Warning threshold in percent (as `critical`). |
| `week_numbers` | bool |  | `clock`: show ISO week numbers in the calendar popup (default `false`). |
| `week_start` | `"monday"` \| `"sunday"` \| `"saturday"` |  | `clock`: first day of the week in the calendar popup (default `"monday"`). |

An action of the `on_*` keys is a built-in action of the bar or any `tesserac` command (a typo
is reported with the line); a list runs in order and may mix both, and `[]` disables the button.
The built-in actions are `"toggle-alt"`, `"popup"` (the calendar of a clock, the slider of
`volume`, `microphone` and `brightness`, the menu of `power`), `"toggle-mute"`, `"increase"`,
`"decrease"` (by `step`), `"play-pause"`, `"next-track"`, `"previous-track"` and `"refresh"`
(see [bar.md](bar.md#bar-actions)):

```toml
[bar.widgets.clock]
on_click = "popup"
on_right_click = ["toggle-alt", "exec cmd /c start ms-settings:dateandtime"]
```

## [wallpaper]

Animated shader wallpapers rendered by `tessera-fx`; see [wallpapers.md](wallpapers.md) for the
packages and their parameters.

| Key | Type | Default | Description |
|---|---|---|---|
| `audio` | bool | `true` | Capture system audio for audio reactive wallpapers (and audio widgets). |
| `audio_device` | string | `""` | The output device whose sound is captured: a part of its name (case does not matter) or its endpoint id; empty = the default device. `tesserac fx status` lists the active output devices (`audio.capture.devices`). Global for every audio reactive wallpaper and widget; without a match the default device is captured (see [wallpapers.md](wallpapers.md)). |
| `default` | string | `"aurora"` | Wallpaper used for monitors without an explicit assignment. |
| `directories` | list of string | `[]` | Additional directories searched for wallpaper packages. |
| `enabled` | bool | `false` | Show animated wallpapers. |
| `fps` | integer | `30` | Frames per second (1–240; lower = less GPU usage). A package's own `fps` can only lower it. |
| `max_render_height` | integer | `1080` | Upper limit of the internal render height in pixels (240–4320, 0 = no limit); larger monitors render lower and are scaled up. |
| `monitors` | list of WallpaperMonitor | `[]` | Explicit wallpaper assignments per monitor. |
| `params` | table of table of ParamValue | `{}` | Parameter overrides per wallpaper name. |
| `pause_on_battery` | bool | `true` | Pause while running on battery power. |
| `pause_on_fullscreen` | bool | `true` | Pause while a fullscreen application is in the foreground. |
| `pause_on_lock` | bool | `true` | Pause while the session is locked. |
| `pause_when_covered` | bool | `true` | Pause monitors whose wallpaper is completely covered by windows. |
| `render_scale` | number | `1.0` | Internal render resolution relative to the monitor (0.1–1.0). |
| `scenes` | table of WallpaperScene | `{}` | Composed wallpapers: a background with image layers that follow the mouse (see below). |
| `schedule` | list of WallpaperSchedule | `[]` | Time-of-day schedules and rotating playlists (the first matching entry wins). |
| `span` | bool or string | `false` | How wallpapers are laid out over several monitors: `false` (or `"monitor"`) a complete wallpaper per monitor; `"desktop"` one seamless canvas over all monitors, every monitor rendering its own part; `true` one window over the bounding box of all monitors (the original span mode). See [wallpapers.md](wallpapers.md#multiple-monitors-and-span-mode). |
| `widgets` | list of WallpaperWidget | `[]` | Widgets drawn over the wallpaper on chosen monitors, e.g. an audio trace like a heart monitor (see below). |

### [[wallpaper.monitors]]

| Key | Type | Default | Description |
|---|---|---|---|
| `monitor` | integer |  | Monitor index (same order as the window manager). |
| `params` | table of ParamValue |  | Parameter overrides (of the wallpaper of this entry). |
| `span` | string |  | `"desktop"`: this monitor is part of the desktop canvas; `"monitor"`: it keeps a picture of its own. Overrides `[wallpaper] span` for this monitor (not with `span = true`). |
| `wallpaper` | string | `""` | Name of the wallpaper package or scene; empty or omitted: `default` and the schedule decide (an entry may set `span` alone). |

### [wallpaper.scenes.\<name>]

A scene's name is used like a wallpaper name (`default`, `[[wallpaper.monitors]]`, schedules,
`tesserac fx wallpaper`). Scene names follow the package name rules (1–64 characters from `a-z`,
`0-9`, `_`, `-`). See [wallpapers.md](wallpapers.md#scenes-image-layers-with-parallax).

| Key | Type | Default | Description |
|---|---|---|---|
| `background` | string or table |  | The wallpaper package drawn behind the layers (not another scene), or an image or a video: `{ image = "…" }` or `{ video = "…" }` with the keys below. See [wallpapers.md](wallpapers.md#image-and-video-backgrounds). |
| `background.image` | path |  | An image (PNG, JPEG, BMP, GIF, TIFF, ICO; WebP, HEIF, AVIF, JPEG XL with their codecs), absolute or relative to the folder of `tessera.toml`. |
| `background.video` | path |  | A video Windows can play (MP4 with H.264; HEVC, VP9, AV1 with their codec extensions), looped without sound. |
| `background.fit` | string | `"cover"` | `"cover"` (alias `"fill"`), `"contain"` (alias `"fit"`), `"stretch"`, `"center"` or `"tile"`. |
| `background.color` | colour | `"#000000"` | Around the picture, behind transparent images, and while it cannot be shown without `fallback`. |
| `background.fallback` | string |  | A wallpaper package shown while the image or video cannot be shown. |
| `params` | table of ParamValue | `{}` | Parameter overrides of the background package (with an image or video: of its `fallback`), applied over `[wallpaper.params.<package>]`. |
| `parallax.strength` | number | `0.03` | Largest shift of a layer at depth 1, as a fraction of the screen size per axis (0–0.25). |
| `parallax.smoothing` | number | `0.3` | Time constant in seconds with which the layers follow the mouse (0 = immediately; 0–5). |
| `parallax.invert` | bool | `false` | Move the layers towards the cursor instead of away from it. |
| `parallax.x`, `parallax.y` | bool | `true` | Follow horizontal / vertical mouse movement. |
| `layers` | list of WallpaperLayer | `[]` | Image layers over the background, back to front (at most 4). |

Each `[[wallpaper.scenes.<name>.layers]]` entry:

| Key | Type | Default | Description |
|---|---|---|---|
| `image` | path |  | PNG (transparency is kept) or JPEG, absolute or relative to the folder of `tessera.toml`; at most 8192 pixels per side. A missing file is a warning and the layer is left out. |
| `depth` | number | `1.0` | How strongly the layer follows the mouse: 1 = `parallax.strength`, 0 = fixed, negative = the other way round (−2–2). |
| `opacity` | number | `1.0` | Opacity (0–1). |
| `scale` | number | `1.0` | Size relative to covering the screen (0.1–10); 1 covers it, keeping the aspect ratio. |
| `offset` | `[x, y]` | `[0, 0]` | Position of the image centre relative to the screen centre, as a fraction of the screen size (each −1–1). |

### [[wallpaper.widgets]]

Widgets drawn over the wallpaper (at most 32). `kind` says what a widget shows; the keys marked
*audio-trace*, *lyrics* or *tile* belong to that kind (the configuration check warns about keys of
another kind). See [wallpapers.md](wallpapers.md#widgets-an-audio-trace-like-a-heart-monitor) for
how the trace behaves, [wallpapers.md](wallpapers.md#widgets-lyrics) for the lyrics and
[wallpapers.md](wallpapers.md#widgets-homelab-status-tiles) for the status tiles (`kubernetes`,
`glances`, `crontab-ui`, `backup-ui`, `gatus`, `argocd`, `komodo`; each one a widget of its own).

```toml
[[wallpaper.widgets]]
kind = "audio-trace"
monitors = ["primary"]
position = [0.75, 0.5]
direction = "left"
silence_timeout = 4.0

[[wallpaper.widgets]]
kind = "lyrics"
position = [0.5, 0.82]
font_size = 32
```

| Key | Type | Default | Description |
|---|---|---|---|
| `kind` | `"audio-trace"`, `"lyrics"` or a tile kind | `"audio-trace"` | What the widget shows: `audio-trace`, a dot that draws a line jumping with the music; `lyrics`, the current line of the playing song, word by word as it is sung; `kubernetes`, `glances`, `crontab-ui`, `backup-ui`, `gatus`, `argocd` or `komodo`, a status tile of that system. |
| `name` | string | `""` | A name for the status and the settings app; *tile*: the title of the tile (empty: Crontab, Backups, Gatus, Argo CD or Komodo, for `kubernetes` and `glances` the first part of the host of `url`). |
| `enabled` | bool | `true` | Show the widget. |
| `monitors` | list of index, `"primary"` or name | `[]` | The monitors that show it, matched like `bar.monitors`; empty = every monitor. |
| `position` | `[x, y]` | per kind | Where the widget sits, as fractions of the monitor (each −0.5–1.5). *audio-trace*: the dot (default `[0.75, 0.5]`); *lyrics*: the anchor of the text (default `[0.5, 0.82]`, see `align`); *tile*: the point named by `anchor` (default `[0.02, 0.05]`). |
| `direction` | `"left"`, `"right"`, `"up"`, `"down"` or number | `"left"` | *audio-trace*: where the line travels; a number is an angle in degrees, counterclockwise from right. |
| `speed` | number | `0.2` | *audio-trace*: monitor widths per second (0.01–2). |
| `amplitude` | number | `0.12` | *audio-trace*: the largest displacement of the dot, as a fraction of the monitor height (0–0.5). |
| `mode` | `"beat"` or `"level"` | `"beat"` | *audio-trace*: a heart beat pulse per beat, or the dot follows the loudness. |
| `sensitivity` | number | `0.5` | *audio-trace*: 0–1; higher reacts to weaker beats and draws taller pulses. |
| `band` | `"all"`, `"bass"`, `"mid"` or `"treble"` | `"all"` | *audio-trace*: the part of the sound that drives the line; with a band, every clear rise in that band is a beat (`"bass"`: kick drums, `"treble"`: hi-hats, best with `sensitivity` 0.7-0.8). |
| `smoothing` | number | `0.0` | *audio-trace*: 0–1; extra smoothing of the loudness that `mode = "level"` and the jitter follow (time constant up to 0.5 s). |
| `jitter` | number | `0.1` | *audio-trace*: 0–1; unrest of the line with the loudness between beats. |
| `silence_threshold` | number | `0.08` | *audio-trace*: loudness below which it counts as silence (0–1 over −60–0 dBFS). |
| `silence_timeout` | number | `4.0` | *audio-trace*: seconds of silence until no new line is drawn (1–30; 3–5 look best). |
| `color` | colour | per kind | Colour with alpha. *audio-trace*: of the line and the dot (default `"#3dff8b"`); *lyrics*: of the text (default `"#ffffff"`); *tile*: of text, icons and bars, there is no card (default `"#e2e8f0"`, light like the info bar of the homepage). |
| `thickness` | number | `2.5` | *audio-trace*: line width in pixels at 100 % scaling (0.5–20). |
| `glow` | number | `0.6` | *audio-trace*: strength of the glow (0–1). |
| `dot_size` | number | `8.0` | *audio-trace*: diameter of the dot in pixels at 100 % scaling (0–40, 0 = no dot). |
| `dot_after_silence` | `"keep"`, `"fade"` or `"hide"` | `"keep"` | *audio-trace*: what the dot does after `silence_timeout`. |
| `opacity` | number | `1.0` | Opacity of the whole widget (0–1). |
| `font_family` | string | `""` | *lyrics*: the font; empty = Segoe UI. |
| `font_size` | number | `32.0` | *lyrics*: font size in pixels at 100 % scaling (8–160). |
| `align` | `"left"`, `"center"` or `"right"` | `"center"` | *lyrics*: the lines start at `position`, are centred on it or end there. |
| `max_width` | number | `0.6` | *lyrics*: the widest line, as a fraction of the monitor width (0.1–1); a longer line wraps onto a second line, one that does not fit on two is drawn smaller. |
| `shadow` | bool | `true` | *lyrics*: a soft dark shadow behind the text. |
| `offset_ms` | integer | `0` | *lyrics*: shifts the lyrics in time (−10000–10000); positive values show every word later. |
| `online` | bool | `true` | *lyrics*: look lyrics up on LRCLIB, sending title, artist, album and length of the track to lrclib.net. |
| `lyrics_dir` | string | `""` | *lyrics*: a folder with `.lrc` files named `Artist - Title.lrc` or `Title.lrc`; they win over the cache and LRCLIB. |
| `reveal` | `"word"` or `"line"` | `"word"` | *lyrics*: word by word as it is sung, or each line whole from its start. |
| `fallback` | `"title"` or `"hide"` | `"title"` | *lyrics*: without synchronized lyrics artist and title (dimmed), or nothing. |
| `url` | string | `""` | *tile*: the address of the system, `http://` or `https://` with host and optional port and path, without credentials (`kubernetes`: the API server; `glances`: its web server, e.g. `http://host:61208`). A tile without a usable `url` is not drawn. |
| `link` | string | the `url` | *tile*: the page a click opens (`http://` or `https://`, without credentials; `""` = none). Without the key, `kubernetes` and `glances` open nothing. |
| `token` | secret reference | the standard entry | *tile*: sent as `Authorization: Bearer`, as `"vault:<mount>/<path>#<FIELD>"` (the Credential Manager entry `<mount>/<path>/<FIELD>`), `"credman:<name>"` (Windows Credential Manager; a name `apps/<path>/<FIELD>` counts as `"vault:apps/<path>#<FIELD>"`, another name under `apps/` is refused) or `"env:<NAME>"`, never the token itself. Empty: `argocd`, `gatus` and `kubernetes` read their standard entry (`kubernetes`: under its `name`, else the first part of the host of `url`; an IP address gives none), e.g. `apps/server/argocd/api-tessera/TOKEN` (see [wallpapers.md](wallpapers.md#widgets-homelab-status-tiles)). |
| `username` | string | `""` | *tile*: user name of HTTP basic authentication (with `password`). Empty: `backup-ui` and `crontab-ui` read `apps/server/<kind>/api-tessera/USERNAME`. |
| `password` | secret reference | the standard entry | *tile*: password of HTTP basic authentication, as `"vault:…"`, `"credman:<name>"` (a name `apps/<path>/<FIELD>` counts as `"vault:apps/<path>#<FIELD>"`, another name under `apps/` is refused) or `"env:<NAME>"`. Empty: `backup-ui` and `crontab-ui` read `apps/server/<kind>/api-tessera/PASSWORD`. |
| `api_key`, `api_secret` | secret reference | the standard entries | *komodo*: the API key and secret of a read-only key, as `"vault:…"`, `"credman:<name>"` (a name `apps/<path>/<FIELD>` counts as `"vault:apps/<path>#<FIELD>"`, another name under `apps/` is refused) or `"env:<NAME>"`. Empty: `apps/server/komodo/api-tessera/API_KEY` and `…/API_SECRET`. |
| `refresh` | number | `15` | *tile*: seconds between two requests (5–3600). |
| `warn_at`, `critical_at` | number | `85`, `95` | *tile*: from this load in percent on, bars and values turn yellow or red (1–100). |
| `anchor` | `"top-left"`, `"top"`, `"top-right"`, `"left"`, `"center"`, `"right"`, `"bottom-left"`, `"bottom"` or `"bottom-right"` | `"top-left"` | *tile*: which point of the tile sits at `position`. |
| `scale` | number | `1.0` | *tile*: the size on top of the monitor's scaling (0.5–3). |
| `language` | `"auto"`, `"de"` or `"en"` | `"auto"` | *tile*: the language of the labels (`auto`: German when Windows shows German). |
| `longhorn` | bool | `true` | *kubernetes*: show the free space of Longhorn. |
| `mounts` | list of string | `[]` | *glances*: the mount points to show, in this order; empty = every real disk (at most four). |

### [[wallpaper.schedule]]

See [wallpapers.md](wallpapers.md#schedules-and-playlists).

| Key | Type | Default | Description |
|---|---|---|---|
| `from` | `"HH:MM"` |  | Start of the daily time range (local time, inclusive). Needs `to`. |
| `interval_minutes` | integer |  | How long each playlist entry is shown, in minutes (1–10080). |
| `monitor` | integer |  | Monitor index this entry applies to (every monitor when omitted). |
| `playlist` | list of string | `[]` | Wallpapers shown in turn, each for `interval_minutes` (or use `wallpaper`). |
| `shuffle` | bool | `false` | Shuffle the playlist (a different order in every round, the same on every monitor; two wallpapers alternate). |
| `to` | `"HH:MM"` |  | End of the daily time range (exclusive); may be earlier than `from` for a range across midnight. Needs `from`. |
| `wallpaper` | string |  | The wallpaper to show (or use `playlist`). |

## [desktop_icons]

The icons on the desktop: translucent, hidden on request, or faded out while the desktop is not
used. Windows' own *Show desktop icons* setting is never changed, and Tessera gives the icons
back when it stops (also after a crash, see [daemon.md](daemon.md#the-desktop-icons)).

| Key | Type | Default | Description |
|---|---|---|---|
| `auto_hide` | bool | `false` | Fade the icons out after `auto_hide_delay` seconds without activity over the desktop. Activity brings them back and starts the delay again: the mouse moving over the visible desktop, the desktop getting the focus (a click, Win+D, Tessera focusing it on an empty workspace) and keys, clicks or the wheel while it has the focus and the mouse rests on it (not Tessera's hotkeys). Nothing holds them: on an empty workspace they fade out too. |
| `auto_hide_delay` | number | `5.0` | Seconds without activity before the icons fade out (1–3600). |
| `fade` | number | `0.2` | Duration of the fades in seconds (0–2; 0 switches at once). |
| `hidden` | bool | `false` | Hide the icons while Tessera runs; `toggle-desktop-icons` and `show-desktop-icons` show them. A reload resets what the commands did only if this value changed. |
| `opacity` | integer | `100` | Opacity in percent (10–100; 100 leaves the icons as Windows draws them). Values below 10 are rejected: icons you cannot see but can still click would be a trap; hide them instead. |

```toml
[desktop_icons]
opacity = 40
auto_hide = true
auto_hide_delay = 5.0
fade = 0.2

[hotkeys.bindings]
"alt+shift+d" = "toggle-desktop-icons"
```

The commands `toggle-desktop-icons`, `show-desktop-icons` and `hide-desktop-icons` change what
`hidden` sets: a policy that locks `desktop_icons.hidden` (or the whole table) refuses them.
While Tessera is paused the icons look as Windows draws them. If the opacity cannot be changed on
a system, the icons are only shown and hidden; `tesserac desktop-icons` shows the reason. The
opacity has only been tried on the raised desktop of Windows 11 24H2 so far: if the icons look
wrong below 100 %, set `opacity = 100` (see [daemon.md](daemon.md#the-desktop-icons)).

## [rgb]

RGB device control (OpenRGB, WLED, QMK keyboards, Roccat Kone Aimo mice, Corsair Hydro Platinum
and CoolIT-made coolers, HyperX microphones, Gigabyte RGB Fusion 2 mainboards, Razer Chroma,
Nanoleaf, Govee) by `tessera-fx`; see [rgb.md](rgb.md).

| Key | Type | Default | Description |
|---|---|---|---|
| `brightness` | number | `1.0` | Global brightness (0.0–1.0). |
| `devices` | list of RgbDevice | `[]` | Explicitly configured devices. |
| `effect` | string | `"rainbow"` | Effect package used when `source = "effect"`. |
| `effect_params` | table of ParamValue | `{}` | Parameter overrides of the effect. |
| `enabled` | bool | `false` | Drive RGB devices. |
| `fps` | integer | `30` | Update rate of the devices (1–120). |
| `off_when_idle` | bool | `true` | Turn LEDs off while the session is locked, the displays sleep or the PC suspends. |
| `openrgb` | OpenRgbServer | (see template) | Connection to an OpenRGB SDK server. |
| `sample_monitor` | integer | `0` | Monitor whose wallpaper (`source = "wallpaper"`) or picture (`source = "screen"`) is sampled. |
| `source` | `"effect"` \| `"wallpaper"` \| `"screen"` \| `"off"` | `"effect"` | Where the colours come from. |
| `workspace_colors` | list of colour (`"#rrggbb"` / `"#rrggbbaa"`) | `[]` | Flash this colour per workspace index when switching workspaces (empty = disabled). |

### [rgb.openrgb]

| Key | Type | Default | Description |
|---|---|---|---|
| `auto_add` | bool | `true` | Add every controller of the server automatically (stacked on the canvas). |
| `enabled` | bool | `true` | Connect to the OpenRGB server. |
| `host` | string | `"127.0.0.1"` | Host name or address of the server. |
| `port` | integer | `6742` | TCP port of the server. |

### [[rgb.devices]]

| Key | Type | Default | Description |
|---|---|---|---|
| `backend` | `"openrgb"` \| `"wled"` \| `"qmk"` \| `"roccat"` \| `"corsair-hydro"` \| `"hyperx-mic"` \| `"gigabyte-fusion2"` \| `"razer"` \| `"nanoleaf"` \| `"govee"` |  | How the device is driven. |
| `brightness` | number | `1.0` | Per-device brightness multiplier (0.0–1.0). |
| `columns` | integer |  | `layout = "matrix"`: LEDs per row (1–10000; default: about square). |
| `enabled` | bool | `true` | Drive this device. |
| `flip_x` | bool | `false` | Mirror the LED positions left to right inside the rectangle (before `rotation`). |
| `flip_y` | bool | `false` | Mirror the LED positions top to bottom inside the rectangle (before `rotation`). |
| `gamma` | number | `1.0` | Gamma correction exponent (0.1–5.0). |
| `height` | number | `0.1` | Height on the canvas (0.0–4.0; 1.0 = the whole canvas). Not used with `position`. |
| `host` | string |  | Host of a WLED, Nanoleaf or Govee device, or of an OpenRGB server. |
| `layout` | `"auto"` \| `"horizontal"` \| `"vertical"` \| `"ring"` \| `"circle"` \| `"custom"` \| `"matrix"` \| `"point"` | `"auto"` | How the LEDs are laid out within the rectangle. |
| `led_count` | integer |  | 1–10000. WLED: number of LEDs (queried from the controller when omitted). Govee: number of points sampled and averaged into the light's single colour (default 1, the centre; at most 256 are used). Gigabyte Fusion 2 D_LED zones: the number of LEDs on the strip (at most 1024 on the ITE 8297, 256 on the 5702, 5711 and 8950). |
| `leds` | list of `[x, y]` | `[]` | `layout = "custom"`: the position of every LED in LED order, relative to the rectangle (each coordinate −1.0–2.0). |
| `layout_file` | string |  | QMK: path of the keyboard's `keyboard.json`/`info.json`; its `rgb_matrix.layout` gives the key positions of keyboards with SignalRGB's firmware module. |
| `match` | string |  | OpenRGB: controller name to match (defaults to `name`); `"Name #2"` picks the second of several controllers called "Name", as they are listed when added automatically (see [rgb.md](rgb.md)). QMK, Roccat, Corsair Hydro, HyperX microphones, Gigabyte Fusion 2: part of the device's manufacturer and product name, or `vid:pid` in hex (`tesserac fx usb-devices` lists them); without it the first keyboard with Tessera's module, the first Kone Aimo, the first cooler, the first microphone or the first Fusion 2 controller. |
| `name` | string |  | Display name. For OpenRGB devices this is matched (substring, case-insensitive) against the controller name unless `match` is set. |
| `port` | integer |  | Port of the device or OpenRGB server (default: the backend's standard port). |
| `position` | `[x, y]` |  | Places the device on the desktop: the top-left corner of its rectangle in desktop pixels (the coordinates of the monitors, origin at the top-left corner of the primary monitor; −100000–100000). Replaces `x`, `y`, `width` and `height`; needs `size`. See [rgb.md](rgb.md#placing-devices-on-the-desktop). |
| `razer_device` | `"keyboard"` \| `"mouse"` \| `"mousepad"` \| `"headset"` \| `"keypad"` \| `"chromalink"` |  | Razer: device category. |
| `reverse` | bool | `false` | Reverse the LED order. |
| `rotation` | number | `0.0` | Rotates the LED positions clockwise around the centre of the rectangle, in degrees (−360–360). With `position` the whole device turns. |
| `size` | `[width, height]` |  | With `position`: the size of the device rectangle in desktop pixels (1–100000). |
| `token` | string |  | Nanoleaf: the auth token of the local OpenAPI (see [rgb.md](rgb.md#nanoleaf-panels)). |
| `white_point` | colour (`"#rrggbb"` / `"#rrggbbaa"`) | `"#ffffff"` | White point calibration: the colour the device shows for pure white is scaled by this. |
| `width` | number | `1.0` | Width on the canvas (0.0–4.0; 1.0 = the whole canvas). Not used with `position`. |
| `x` | number | `0.0` | Horizontal position of the left edge on the canvas (−1.0–2.0; 0.0–1.0 is on the canvas, which covers the wallpaper). Not used with `position`. |
| `y` | number | `0.0` | Vertical position of the top edge on the canvas (−1.0–2.0). Not used with `position`. |
| `zone` | string |  | OpenRGB: restrict to one zone of the controller. Gigabyte Fusion 2: the zone this device drives, `D_LED1`–`D_LED4` or `LED1`–`LED8`; without it the board's fixed zones (see [rgb.md](rgb.md#a-gigabyte-mainboard-rgb-fusion-2)). |

## [update]

Automatic updates, modelled on the desktop apps of arch-tools. The window manager looks for a
newer GitHub release of Tessera about a minute after it started and then every
`interval_hours`, quietly: a failed check (no network, a proxy, GitHub's limit of requests) is
only logged and tried again later. When it finds one:

* the tray shows a notification once per version (click it to install), the tray menu gets
  *Install update x.y.z…* and the tooltip names the version;
* `tesserac update status` and the *Daemon* page of the settings application show it with its
  release notes.

The repository is private: the checks and downloads need a token with read access in your
credential manager (`latinum/github/releases`; Castellan creates it from Vault,
`apps/extern/github/latinum-releases-read#TOKEN`; how to store it by hand:
[installation.md](installation.md#automatic-updates)); without it GitHub answers with 404, and
`tesserac update status` and the settings application say so.

Nothing is installed before you confirm, in the tray's dialog, in the settings application
(*Install x.y.z…*) or with `tesserac update install`. Tessera then downloads the installer
(`Tessera-<version>-windows-x64.msi`) and the release's `SHA256SUMS.txt` (files of the release,
through GitHub's API), checks the installer's SHA-256 checksum and starts it (`msiexec /passive`).
Windows asks for administrator rights; the installer closes Tessera and its programs, replaces
them and starts the window manager again (see
[installation.md](installation.md#automatic-updates)). A copy that was not installed with the
installer (the zip, a build from source) is never replaced: the dialog opens the release page
instead.

| Key | Type | Default | Description |
|---|---|---|---|
| `channel` | `"stable"` \| `"prerelease"` | `"stable"` | Which releases are offered: `stable` only releases, `prerelease` also release candidates (versions such as `0.3.0-rc.1`); test builds are never offered. A prerelease is replaced by its release. |
| `enabled` | bool | `true` | Look for a new version automatically. `tesserac update check` and *Check now* in the settings look on request also when this is off. |
| `interval_hours` | integer | `6` | Hours between checks (1–720). |

```toml
[update]
enabled = true
channel = "prerelease"   # also offer release candidates
interval_hours = 24
```

Versions are compared by [semantic versioning](https://semver.org): `0.2.0-rc.1` < `0.2.0` <
`0.2.1` < `0.10.0`. The release tags are `v<version>` (see [releasing.md](releasing.md)).

## Value types

| Type | Written as |
|---|---|
| colour | `"#rrggbb"` or `"#rrggbbaa"` (alpha: `00` transparent – `ff` opaque) |
| pixels or `"NN%"` | an integer number of logical pixels, or a percentage of the work area such as `"60%"` |
| `{ left, top, right, bottom }` | inline table of integers; missing sides are 0 |
| name or index | a string (name) or a 0-based integer index |
| command | a command line as for `tesserac`, e.g. `"move-to-workspace 2"` or `"exec wt.exe"` |

## Examples

A minimal configuration that changes a few defaults:

```toml
[general]
focus_follows_mouse = true
default_workspaces = ["code", "web", "chat", "media"]

[layout]
default = "vertical-stack"
container_padding = 6

[[rules]]
exe = "Spotify.exe"
workspace = "media"

[hotkeys.bindings]
"alt+enter" = "exec wt.exe"
"alt+b" = "exec \"C:\\Program Files\\Mozilla Firefox\\firefox.exe\""
```

Two monitors identified by serial number, with a floating picture-in-picture window of Chrome,
Edge (and other Chromium browsers) and Firefox:

```toml
[[monitors]]
name = "left"
match = { serial = "8ZXMH03" }
workspaces = [{ name = "code" }, { name = "web" }]

[[monitors]]
name = "right"
match = { serial = "GSM5B09" }
workspaces = [{ name = "chat", layout = "rows" }]

# Chromium browsers call the window "Picture in picture" (English user interface; other
# languages use their own title).
# `manage`: also if the browser makes it a popup or tool window; it floats (geometry, sticky).
[[rules]]
title = "Picture in picture"
action = "manage"
sticky = true
geometry = { x = "70%", y = "70%", width = "28%", height = "25%" }

# Firefox calls it "Picture-in-Picture". The community rules ignore it by its executable and
# title and, like all of Firefox's dialogs, by its class: a rule of yours lifts both only if it
# looks at all three.
[[rules]]
exe = "firefox.exe"
class = "MozillaDialogClass"
title = "Picture-in-Picture"
action = "manage"
sticky = true
geometry = { x = "70%", y = "70%", width = "28%", height = "25%" }

[[rules]]
exe = "Teams.exe"
monitor = "right"
workspace = "chat"
enforce = "always"
```

See also: [installation.md](installation.md), [migration.md](migration.md), [ipc.md](ipc.md).
