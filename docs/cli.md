# Command line reference: `tesserac`

<!-- Generated from crates/cli/src/main.rs (the clap definitions); run
     `TESSERA_BLESS=1 cargo test -p tessera-cli cli_reference` after changing them. -->

`tesserac` controls Tessera and works with its configuration. It is installed next to
`tessera.exe` (and on the `PATH` by the MSI installer).

* **Window manager commands** are given directly, in komorebic's syntax: `tesserac focus left`,
  `tesserac move-to-workspace 2`, `tesserac komorebic focus left`. The
  [command reference](commands.md) lists them all (`tesserac commands` prints the same list).
* **Subcommands** (below) start and inspect Tessera, check and migrate the configuration and
  control the wallpaper/RGB service. `tesserac <subcommand> --help` shows the help of one.
* **Output:** results go to stdout, status messages and diagnostics to stderr, so
  `tesserac migrate --dry-run > tessera.toml` writes a clean file. When the reader of stdout
  goes away (`tesserac subscribe | Select-Object -First 1`), `tesserac` ends quietly.
* **Typos** are compared with the subcommands and the window manager commands:
  `tesserac chek` answers `did you mean 'check'?`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success. |
| 1 | Error (the daemon refused a command, an invalid configuration, a missing file, ...). |
| 2 | Usage error: unknown command or subcommand, missing or invalid arguments. |
| 3 | Tessera (or `tessera-fx` for `tesserac fx`) is not running. |

## Subcommands

| Subcommand | Description |
|---|---|
| [`start`](#tesserac-start) | Start Tessera in the background. |
| [`stop`](#tesserac-stop) | Stop Tessera and restore all windows. |
| [`ping`](#tesserac-ping) | Check whether Tessera is running. |
| [`state`](#tesserac-state) | Print the window manager state. |
| [`query`](#tesserac-query) | Answer a question about the state (e.g. `focused-workspace-name`). |
| [`subscribe`](#tesserac-subscribe) | Print state change notifications as JSON lines until interrupted. |
| [`commands`](#tesserac-commands) | List all window manager commands. |
| [`check`](#tesserac-check) | Validate the configuration. |
| [`schema`](#tesserac-schema) | Print the JSON schema of the configuration file. |
| [`static-config-schema`](#tesserac-static-config-schema) | Print the JSON schema of the configuration file (komorebic compatible name). |
| [`init`](#tesserac-init) | Write the commented default configuration. |
| [`quickstart`](#tesserac-quickstart) | Create a configuration and show the next steps (komorebic compatible). |
| [`migrate`](#tesserac-migrate) | Convert a komorebi configuration (komorebi.json, applications.json, whkdrc/komorebi.ahk, komorebi.bar.json or a yasb bar) into tessera.toml. Files are auto-detected when not given. |
| [`log`](#tesserac-log) | Show the log directory, the end of the newest log file, or follow it. |
| [`autostart`](#tesserac-autostart) | Start Tessera automatically at login. |
| [`enable-autostart`](#tesserac-enable-autostart) | Start Tessera automatically at login: `autostart enable` under its komorebic name. |
| [`disable-autostart`](#tesserac-disable-autostart) | Do not start Tessera at login: `autostart disable` under its komorebic name. |
| [`monitor-information`](#tesserac-monitor-information) | Print the connected monitors with the identifiers used by `[monitors.match]`. Works without a running Tessera. |
| [`visible-windows`](#tesserac-visible-windows) | Print the windows on the visible workspaces of every monitor as JSON. |
| [`fx`](#tesserac-fx) | Control animated wallpapers and RGB devices. |
| [`rules`](#tesserac-rules) | Window rules: the status and update of komorebi's community application rules. |
| [`desktop-icons`](#tesserac-desktop-icons) | Show what Tessera does with the desktop icons: opacity, hidden, auto-hide, and why the opacity cannot be changed if so. `toggle-desktop-icons`, `show-desktop-icons` and `hide-desktop-icons` change it. |
| [`update`](#tesserac-update) | New versions of Tessera: the status of the automatic updates, a check now, and the installation of the version found. |
| [`paths`](#tesserac-paths) | Print configuration and data paths. |

## `tesserac start`

Start Tessera in the background.

Usage: `tesserac start [OPTIONS]`

| Argument | Description |
|---|---|
| `-c, --config <CONFIG>` | Use this configuration file instead of the default one. |
| `--ffm` | Enable focus follows mouse after starting (komorebic --ffm). |
| `--clean-state` | Do not restore the window arrangement of the previous run (komorebic --clean-state). |
| `--whkd` | Accepted for komorebic compatibility: hotkeys are built into Tessera (`[hotkeys]`). |
| `--ahk` | Accepted for komorebic compatibility: hotkeys are built into Tessera (`[hotkeys]`). |
| `--bar` | Accepted for komorebic compatibility: the built-in bar starts when `[bar] enabled = true`. |
| `--masir` | Accepted for komorebic compatibility; ignored. |

## `tesserac stop`

Stop Tessera and restore all windows.

Usage: `tesserac stop [OPTIONS]`

| Argument | Description |
|---|---|
| `--whkd` | Accepted for komorebic compatibility: hotkeys are built into Tessera (`[hotkeys]`). |
| `--ahk` | Accepted for komorebic compatibility: hotkeys are built into Tessera (`[hotkeys]`). |
| `--bar` | Accepted for komorebic compatibility: the built-in bar starts when `[bar] enabled = true`. |
| `--masir` | Accepted for komorebic compatibility; ignored. |

## `tesserac ping`

Check whether Tessera is running.

Usage: `tesserac ping`

## `tesserac state`

Print the window manager state.

Usage: `tesserac state [OPTIONS]`

| Argument | Description |
|---|---|
| `--json` | Print JSON instead of a tree. |

## `tesserac query`

Answer a question about the state (e.g. `focused-workspace-name`).

Usage: `tesserac query <WHAT>`

| Argument | Description |
|---|---|
| `<WHAT>` | What to query; run with `list` to see all keys. Required. |

## `tesserac subscribe`

Print state change notifications as JSON lines until interrupted.

Usage: `tesserac subscribe [OPTIONS]`

| Argument | Description |
|---|---|
| `--fx` | Subscribe to the wallpaper/RGB service instead of the window manager. |

## `tesserac commands`

List all window manager commands.

Usage: `tesserac commands`

## `tesserac check`

Validate the configuration.

Usage: `tesserac check [OPTIONS]`

| Argument | Description |
|---|---|
| `--config <CONFIG>` | Configuration file to check (default: the user configuration). |

## `tesserac schema`

Print the JSON schema of the configuration file.

Usage: `tesserac schema`

## `tesserac static-config-schema`

Print the JSON schema of the configuration file (komorebic compatible name).

Usage: `tesserac static-config-schema`

## `tesserac init`

Write the commented default configuration.

Usage: `tesserac init [OPTIONS]`

| Argument | Description |
|---|---|
| `--force` | Overwrite an existing file. |
| `--output <OUTPUT>` | Write to this path instead of the default location. |

## `tesserac quickstart`

Create a configuration and show the next steps (komorebic compatible).

Usage: `tesserac quickstart`

## `tesserac migrate`

Convert a komorebi configuration (komorebi.json, applications.json, whkdrc/komorebi.ahk, komorebi.bar.json or a yasb bar) into tessera.toml. Files are auto-detected when not given.

Usage: `tesserac migrate [OPTIONS]`

| Argument | Description |
|---|---|
| `--komorebi <KOMOREBI>` | komorebi.json (default: auto-detected). |
| `--applications <APPLICATIONS>` | applications.json (default: app_specific_configuration_path of komorebi.json, then the directory of komorebi.json). |
| `--whkd <WHKD>` | whkdrc. |
| `--ahk <AHK>` | komorebi.ahk (ignored when a whkdrc is migrated). |
| `--bar <BAR>` | komorebi.bar.json. |
| `--yasb <CONFIG.YAML>` | yasb's config.yaml: migrates the yasb bar (instead of komorebi.bar.json). |
| `--yasb-styles <STYLES.CSS>` | yasb's styles.css (default: styles.css next to config.yaml). |
| `--output <OUTPUT>` | Output file (default: the user configuration path). |
| `--dry-run` | Print the result to stdout instead of writing it. |
| `--report` | Print the migration report (Markdown) to stderr. |
| `--force` | Overwrite an existing configuration, and write the result even if it is invalid. |

## `tesserac log`

Show the log directory, the end of the newest log file, or follow it.

Usage: `tesserac log [OPTIONS]`

| Argument | Description |
|---|---|
| `-n, --lines <LINES>` | Number of lines to print from the newest log file. |
| `-f, --follow` | Keep printing new log lines until interrupted (like `tail -f`). |
| `--app <APP>` | Whose log: the window manager (default), the bar, the wallpaper/RGB service or the settings application. One of `daemon`, `bar`, `fx`, `settings`. Default: `daemon`. |

## `tesserac autostart`

Start Tessera automatically at login.

Usage: `tesserac autostart <COMMAND>`

### `tesserac autostart enable`

Start Tessera at login.

Usage: `tesserac autostart enable [OPTIONS]`

| Argument | Description |
|---|---|
| `-c, --config <CONFIG>` | Start with this configuration file. |

### `tesserac autostart disable`

Do not start Tessera at login.

Usage: `tesserac autostart disable`

### `tesserac autostart status`

Show whether Tessera starts at login.

Usage: `tesserac autostart status`

## `tesserac enable-autostart`

Start Tessera automatically at login: `autostart enable` under its komorebic name.

Usage: `tesserac enable-autostart [OPTIONS]`

| Argument | Description |
|---|---|
| `-c, --config <CONFIG>` | Start with this configuration file. |
| `--ffm` | Accepted for komorebic compatibility: set general.focus_follows_mouse in tessera.toml. |
| `--whkd` | Accepted for komorebic compatibility: hotkeys are built into Tessera (`[hotkeys]`). |
| `--ahk` | Accepted for komorebic compatibility: hotkeys are built into Tessera (`[hotkeys]`). |
| `--bar` | Accepted for komorebic compatibility: the built-in bar starts when `[bar] enabled = true`. |
| `--masir` | Accepted for komorebic compatibility; ignored. |

## `tesserac disable-autostart`

Do not start Tessera at login: `autostart disable` under its komorebic name.

Usage: `tesserac disable-autostart`

## `tesserac monitor-information`

Print the connected monitors with the identifiers used by `[monitors.match]`. Works without a running Tessera.

Usage: `tesserac monitor-information [OPTIONS]`

| Argument | Description |
|---|---|
| `--json` | Print JSON. |

## `tesserac visible-windows`

Print the windows on the visible workspaces of every monitor as JSON.

Usage: `tesserac visible-windows`

## `tesserac fx`

Control animated wallpapers and RGB devices.

Usage: `tesserac fx <COMMAND>`

### `tesserac fx status`

Show the service status.

Usage: `tesserac fx status`

### `tesserac fx wallpaper`

Set the wallpaper (on all monitors, or one with --monitor).

Usage: `tesserac fx wallpaper [OPTIONS] <NAME>`

| Argument | Description |
|---|---|
| `<NAME>` | Name of the wallpaper package. Required. |
| `--monitor <MONITOR>` | Only this monitor. |

### `tesserac fx wallpapers`

List installed wallpapers.

Usage: `tesserac fx wallpapers`

### `tesserac fx effect`

Set the RGB effect.

Usage: `tesserac fx effect <NAME>`

| Argument | Description |
|---|---|
| `<NAME>` | Name of the effect package. Required. |

### `tesserac fx effects`

List installed RGB effects.

Usage: `tesserac fx effects`

### `tesserac fx devices`

List RGB devices.

Usage: `tesserac fx devices [OPTIONS]`

| Argument | Description |
|---|---|
| `--leds` | Draw where the LEDs of every device sit on the canvas (a text preview of the layout). |
| `--positions` | Include the canvas position of every LED (`leds: [[x, y], ...]`, 0-1 from the top-left corner). |

### `tesserac fx rgb-status`

Show the status of every RGB device: working or not, why, and whether the cause is the network or the device, another program, the configuration or Tessera.

Usage: `tesserac fx rgb-status [OPTIONS]`

| Argument | Description |
|---|---|
| `--json` | Print JSON (as `devices`, without LED positions). |

### `tesserac fx rgb-retry`

Let an RGB device try to connect again now instead of waiting for its next attempt.

Usage: `tesserac fx rgb-retry [DEVICE]`

| Argument | Description |
|---|---|
| `<DEVICE>` | The device's name (as `rgb-status` shows it); without it, every device with a problem. |

### `tesserac fx usb-devices`

List the USB and HID devices of this PC (vendor:product id, usage page, interfaces, name) and the RGB devices among them that Tessera recognises. Works without a running Tessera (Windows only); send the output when asking for support for a device.

Usage: `tesserac fx usb-devices [OPTIONS]`

| Argument | Description |
|---|---|
| `--json` | Print JSON. |

### `tesserac fx pause`

Pause rendering.

Usage: `tesserac fx pause`

### `tesserac fx resume`

Resume rendering.

Usage: `tesserac fx resume`

## `tesserac rules`

Window rules: the status and update of komorebi's community application rules.

Usage: `tesserac rules <COMMAND>`

### `tesserac rules community`

Show the status of the community application rules: whether they are enabled, the last and the next check, the number of applications and rules, entries that could not be converted, community rules your own rules override, community `ignore`s that still apply to some windows of your rules and the last error.

Usage: `tesserac rules community [OPTIONS]`

| Argument | Description |
|---|---|
| `--json` | Print JSON. |

### `tesserac rules update`

Check for a new version of the community application rules now and wait for the result.

Usage: `tesserac rules update`

## `tesserac desktop-icons`

Show what Tessera does with the desktop icons: opacity, hidden, auto-hide, and why the opacity cannot be changed if so. `toggle-desktop-icons`, `show-desktop-icons` and `hide-desktop-icons` change it.

Usage: `tesserac desktop-icons [OPTIONS]`

| Argument | Description |
|---|---|
| `--json` | Print JSON. |

## `tesserac update`

New versions of Tessera: the status of the automatic updates, a check now, and the installation of the version found.

Usage: `tesserac update <COMMAND>`

### `tesserac update status`

Show the installed version, the version available (with its release notes), the last and the next check and the last error.

Usage: `tesserac update status [OPTIONS]`

| Argument | Description |
|---|---|
| `--json` | Print JSON. |

### `tesserac update check`

Look for a new version now and wait for the result (also while the automatic checks are off).

Usage: `tesserac update check`

### `tesserac update install`

Download the version found, verify it against the release's SHA256SUMS.txt and install it. Asks first unless --yes is given. Windows asks for administrator rights; the installer closes Tessera and starts it again.

Usage: `tesserac update install [OPTIONS]`

| Argument | Description |
|---|---|
| `-y, --yes` | Do not ask. |

## `tesserac paths`

Print configuration and data paths.

Usage: `tesserac paths`
