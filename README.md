# Tessera

A tiling window manager for Windows 10 and 11, with a built-in status bar, animated shader
wallpapers and RGB device control — configured with one TOML file, compatible with komorebi's
commands, and able to migrate a komorebi setup in one step.

## Features

* **Tiling:** BSP, columns, rows, vertical/horizontal stacks, ultrawide, grid, scrolling
  (PaperWM style) and custom layouts of columns or rows; stacks with tab bars, monocle, floating windows,
  sticky windows, a scratchpad (pinned to a monitor, always on top or hidden when it loses the focus, as you
  like), workspaces per monitor, layout rules by window count.
* **Built-in hotkeys** with binding modes — no whkd or AutoHotkey needed.
* **Window rules** by executable, class, title or path (equals, contains, prefix, suffix,
  regex): ignore, float or tile windows, give applications a fixed workspace, monitor,
  position or size, and keep windows always on top (or not). komorebi's **community application rules** are downloaded and kept up to
  date automatically (once a day, below your own rules; can be switched off or locked by
  policy).
* **Automatic updates:** Tessera looks for a new release, announces it in the tray and installs
  it after you confirm (the installer's SHA-256 checksum verified); stable or prerelease
  channel, can be switched off or locked by policy.
* **Multi-monitor:** monitors are identified by serial number, device id or name; hot-plugging
  restores the windows of a monitor that comes back.
* **Robust:** the arrangement survives restarts and crashes, windows hidden by Tessera are always
  restored, the configuration is validated (with line numbers and "did you mean" hints) and
  hot-reloaded, an invalid configuration is never applied.
* **Status bar** (`tessera-bar`): workspaces, layout, window title, a taskbar of program icons,
  clock, CPU, GPU, memory, disk, network, Wi-Fi, Bluetooth, battery, power menu, volume,
  microphone, brightness, media, weather, keyboard layout, uptime, notification area, custom
  commands, text and separators; mouse actions, popups and different bars per monitor.
* **Animated wallpapers** (`tessera-fx`): shader wallpapers with schedules and playlists, one
  seamless canvas across all monitors, *scenes*: an image or a video (or a shader) as background
  with up to four image layers over it that move with the mouse (parallax), and *widgets* on chosen monitors, such as an audio trace that jumps with
  the music like a heart monitor:

  ```toml
  [[wallpaper.widgets]]
  kind = "audio-trace"   # a dot draws a line that jumps with the beat
  monitors = [0]
  direction = "left"     # the line travels left and out over the edge
  silence_timeout = 4.0  # flat in silence, stops after 4 s
  ```

  Status tiles show systems of a homelab (Kubernetes, Glances, Gatus, Argo CD, Komodo,
  backup-ui, crontab-ui); their credentials come from the Windows Credential Manager under the
  standard names the Latinum applications share (e.g. `apps/server/argocd/api-tessera/TOKEN`),
  which Castellan creates from Vault, or from `vault:`, `credman:` and `env:` references.
* **Desktop icons:** translucent (say 40 %), hidden with a hotkey without touching Windows' own
  "Show desktop icons" setting, or faded out after a few seconds without activity over the
  desktop and back as soon as the mouse moves over it (`[desktop_icons]`); given back when
  Tessera stops, also after a crash.
* **RGB lighting** (`tessera-fx`), synchronized with an effect, the wallpaper or the screen:
  native drivers for **WLED** controllers, **QMK** keyboards (with Tessera's firmware module or
  SignalRGB's), **Roccat Kone Aimo** mice, **Corsair Hydro** Platinum / Pro XT / Elite RGB
  coolers, **HyperX QuadCast S / DuoCast / QuadCast 2 S** microphones and **Gigabyte RGB Fusion
  2** mainboards, everything **OpenRGB** supports (e.g. RAM and graphics cards; side by side
  with the native drivers), and Razer Chroma, Nanoleaf and Govee.
* **Settings application** (`tessera-settings`): every setting with a search over all pages
  (Ctrl+F), editors for rules, hotkeys, scenes and wallpaper widgets (with live previews), import from komorebi and yasb, and a text
  editor; it keeps the comments and formatting of `tessera.toml` and shows what the machine
  policy locks.
* **komorebi compatible:** `tesserac` accepts komorebic's commands, and `tesserac migrate`
  converts `komorebi.json`, `applications.json`, `whkdrc`/`komorebi.ahk`, `komorebi.bar.json`
  and a yasb configuration (`config.yaml`, `styles.css`) with a detailed report.
* **Enterprise ready:** machine wide defaults and a policy whose settings users cannot change in
  their file (also not per workspace); runtime commands and wallpaper/RGB requests that would
  change a locked setting are refused (every command and request is classified). Machine files
  are only read when only administrators can change them, and a policy that cannot be applied —
  also a policy file users may not read, or one deployed while Tessera runs — fails closed. (A
  machine folder whose own permissions users may not read cannot be verified and is ignored; see
  docs/configuration.md.)
* **Scriptable:** line based JSON over a per-user named pipe, with state subscriptions.

## Quick start

Install the MSI or extract the zip of a [release](https://github.com/axelcypher/windowmanager/releases)
([docs/installation.md](docs/installation.md) compares them and covers silent installation and
upgrades), then:

```powershell
tesserac quickstart      # write a commented %USERPROFILE%\.config\tessera\tessera.toml
tesserac start
tesserac focus left      # komorebic syntax
tesserac commands        # all commands
```

From komorebi:

```powershell
tesserac migrate --dry-run --report   # preview
tesserac migrate                      # write tessera.toml and tessera.migration-report.md
tesserac migrate --yasb $env:USERPROFILE\.config\yasb\config.yaml   # with a yasb bar
komorebic stop --whkd                 # stop komorebi and whkd
tesserac start
```

The configuration that `tesserac quickstart` (or `init`) writes binds `alt+h/j/k/l` focus,
`alt+shift+h/j/k/l` move, `alt+1..5` switch workspace, `alt+shift+1..5` move to workspace,
`alt+t` float, `alt+shift+f` monocle, `alt+r` resize mode and `alt+enter` terminal. Without a
configuration file (or machine defaults with hotkeys) Tessera binds no keys.

## Documentation

| Document | Content |
|---|---|
| [docs/installation.md](docs/installation.md) | Installer or zip, verifying a download, silent installation, autostart (also elevated), upgrade, uninstall |
| [docs/daemon.md](docs/daemon.md) | Running Tessera: what it does to windows, crash recovery, monitors, files, limits |
| [docs/configuration.md](docs/configuration.md) | Every section and key, layering, machine defaults and policy |
| [docs/commands.md](docs/commands.md) | Every command for `tesserac`, hotkeys, bar actions and scripts |
| [docs/cli.md](docs/cli.md) | Every `tesserac` subcommand and option, exit codes |
| [docs/settings.md](docs/settings.md) | The settings application: pages, saving (comments are kept), policy locks |
| [docs/migration.md](docs/migration.md) | Migrating from komorebi: what is converted, approximated or skipped |
| [docs/ipc.md](docs/ipc.md) | The IPC protocol for scripts and integrations |
| [docs/bar.md](docs/bar.md) | The status bar and its widgets |
| [docs/wallpapers.md](docs/wallpapers.md) | Animated wallpapers, scenes with parallax, widgets |
| [docs/rgb.md](docs/rgb.md) | RGB device control: WLED, QMK, Roccat, Corsair Hydro, OpenRGB and more |
| [docs/effects.md](docs/effects.md) | RGB effects and their parameters |
| [docs/streamdeck.md](docs/streamdeck.md) | The Stream Deck plugin: homelab status tiles on Stream Deck keys, set up on each key, without Tessera |
| [docs/releasing.md](docs/releasing.md) | For maintainers: branches, making a release, code signing |

## Command line

| | |
|---|---|
| `tesserac start` / `stop` | Start Tessera in the background / stop it and restore all windows |
| `tesserac <command>` | Run a window manager command (`tesserac commands` lists them) |
| `tesserac state [--json]`, `query <key>`, `visible-windows` | Inspect the state |
| `tesserac subscribe` | Print state changes as JSON lines |
| `tesserac check`, `init`, `quickstart`, `schema`, `paths` | Configuration |
| `tesserac migrate` | Convert a komorebi (and yasb) configuration |
| `tesserac monitor-information` | Monitor ids and serial numbers for `[monitors.match]` |
| `tesserac log [-n N] [--follow] [--app bar]` | Logs (of the daemon, or of the bar, FX service or settings) |
| `tesserac autostart enable\|disable\|status` (komorebic: `enable-autostart` / `disable-autostart`) | Start at login (also a switch in the settings application) |
| `tesserac fx ...` | Wallpapers and RGB |

Exit codes: 0 success, 1 error, 2 usage error, 3 Tessera is not running. [docs/cli.md](docs/cli.md) describes every subcommand and option.

## Building

```powershell
cargo build --release
cargo test
```

The workspace targets Rust 1.89 (edition 2024). The platform independent crates
(`tessera-core`, `tessera-config`, `tessera-ipc`, and `tesserac` without a running daemon) build
and test on Linux and macOS as well. On Windows the build embeds a version resource and the
icon into every program with `rc.exe` of the Windows SDK, which the MSVC toolchain needs anyway.

| Crate | Purpose |
|---|---|
| `crates/core` | Layouts, rules, commands and the window manager state machine (platform independent) |
| `crates/config` | `tessera.toml` schema, loading with machine defaults and policy, validation, komorebi migration |
| `crates/ipc` | The IPC protocol and its named pipe transport |
| `crates/common` | Logging, single instance, process launching, autostart, monitor enumeration |
| `crates/daemon` | `tessera.exe` |
| `crates/cli` | `tesserac.exe` |
| `crates/bar`, `crates/fx`, `crates/rgb`, `crates/settings` | Status bar, wallpapers/RGB service, RGB device backends, settings application |
| `crates/lyrics` | Synchronized lyrics for the bar and the wallpaper widget: LRC parsing, LRCLIB, the cache, the media session reader, a small HTTPS client |
| `crates/build` | Build script helper: the Windows version resource and icon of the programs |

## Changes, security, license

[CHANGELOG.md](CHANGELOG.md) lists the changes of every release (the text of its GitHub release);
configuration changes start with **Configuration:**.
[SECURITY.md](SECURITY.md) says how to report a vulnerability.

Tessera is licensed under the [MIT license](LICENSE). Releases include
`THIRD-PARTY-NOTICES.html` with the licenses of the libraries compiled into the programs.
