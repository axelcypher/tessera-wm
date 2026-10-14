# Installation

Tessera consists of a few executables that must live in the **same directory**:

| File | Purpose |
|---|---|
| `tessera.exe` | The window manager daemon (tray icon, hotkeys, IPC server). |
| `tesserac.exe` | Command line client (komorebic compatible). |
| `tessera-bar.exe` | The built-in status bar, started by the daemon when `[bar] enabled = true`. |
| `tessera-fx.exe` | Animated wallpapers and RGB control, started when `[wallpaper]` or `[rgb]` is enabled. |
| `tessera-settings.exe` | The settings application (tray menu → Settings, see [settings.md](settings.md)). Needs an OpenGL 2.0 capable graphics driver. |

Requirements: Windows 10 or Windows 11, x64. Some features (system borders, Mica/acrylic bar backdrops) need Windows 11.

## Install

### From a release

* **Installer (`Tessera-<version>-x64.msi`):** installs per machine into `Program Files\Tessera`,
  adds it to the `PATH` and creates Start menu entries. It also creates
  `C:\ProgramData\Tessera` for [machine wide files](#machine-wide-configuration-administrators)
  with the permissions Tessera requires (owner `Administrators`; full control for
  `Administrators` and `SYSTEM`, read for `Users`; no inherited entries), and resets them if
  the directory already exists.
* **Portable archive:**
  1. Extract it to a directory, e.g. `%LOCALAPPDATA%\Programs\Tessera`.
  2. Add that directory to your `PATH` (Settings → System → About → Advanced system settings →
     Environment Variables), so that `tesserac` works in every terminal.

### From source

```powershell
git clone https://github.com/axelcypher/windowmanager
cd windowmanager
cargo build --release
$dest = "$env:LOCALAPPDATA\Programs\Tessera"
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item target\release\tessera*.exe $dest
```

## First start

```powershell
tesserac quickstart      # writes %USERPROFILE%\.config\tessera\tessera.toml (commented defaults)
tesserac check           # validates it
tesserac start           # starts Tessera in the background
```

Coming from komorebi? Run `tesserac migrate` instead of `quickstart` (see
[migration.md](migration.md)), then stop komorebi, whkd and AutoHotkey before `tesserac start`.

`tesserac stop` stops Tessera and restores every window. `tesserac log -f` follows the log
(`%LOCALAPPDATA%\Tessera\logs`).

## Start at login

```powershell
tesserac enable-autostart                    # or: tesserac autostart enable
tesserac enable-autostart --config D:\dotfiles\tessera.toml
tesserac autostart status
tesserac disable-autostart
```

This registers `tessera.exe` in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

### Running elevated

Windows does not let a normal process move windows of elevated (administrator) applications.
To manage those as well, Tessera itself must run elevated. Use a scheduled task instead of the
Run key (from an elevated PowerShell):

```powershell
tesserac disable-autostart
$exe = (Get-Command tessera.exe).Source
schtasks /Create /TN "Tessera" /TR "`"$exe`"" /SC ONLOGON /RL HIGHEST /F
```

While Tessera runs elevated, it starts every program — `exec` commands, the bar, the
wallpaper/RGB service and the settings application — with your normal (unelevated) rights, as a
child of the Windows shell: the configuration file that asks for them can be changed by any
unelevated process. Unelevated programs can still use `tesserac` and the bar, but `exec`,
`reload-configuration`, `load` and `save` requests from unelevated processes are refused.
Configuration changes are still applied automatically when the file is saved. See
[configuration.md](configuration.md#running-elevated).

## Machine wide configuration (administrators)

Defaults and a policy for all users go into `C:\ProgramData\Tessera\defaults.toml` and
`policy.toml`. The directory must be protected (owned by Administrators, not writable by users),
otherwise the files are ignored — see
[configuration.md](configuration.md#machine-defaults-and-policy). The MSI installer creates it
that way; with the portable archive, create it with the PowerShell commands shown there.

## Uninstall

```powershell
tesserac stop
tesserac disable-autostart
schtasks /Delete /TN "Tessera" /F 2>$null        # only if you created the elevated task
Remove-Item -Recurse "$env:LOCALAPPDATA\Programs\Tessera"   # the executables
# Optional: your configuration, logs and session state
Remove-Item -Recurse "$env:USERPROFILE\.config\tessera", "$env:LOCALAPPDATA\Tessera"
# Optional (elevated): machine wide files
Remove-Item -Recurse "$env:ProgramData\Tessera"
```

Remove the directory from your `PATH` as well.
