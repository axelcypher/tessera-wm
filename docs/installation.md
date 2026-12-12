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

## Contents

- [Install](#install): [installer or zip](#installer-or-zip), [verifying a download](#verifying-a-download), [from source](#from-source)
- [Silent installation and software distribution](#silent-installation-and-software-distribution)
- [First start](#first-start), [start at login](#start-at-login), [machine wide configuration](#machine-wide-configuration-administrators)
- [Upgrade](#upgrade): [automatic updates](#automatic-updates), [installer](#upgrading-with-the-installer), [zip](#upgrading-the-portable-installation), [configuration across versions](#configuration-across-versions)
- [Uninstall](#uninstall)

## Install

### Installer or zip

Every [release](https://github.com/axelcypher/windowmanager/releases) has four files:

| File | Content |
|---|---|
| `Tessera-<version>-windows-x64.msi` | The installer. |
| `Tessera-<version>-windows-x64.zip` | The portable archive: the same programs, plus `README.md`, `CHANGELOG.md`, `SECURITY.md` and the documentation (`docs\`). |
| `Tessera-StreamDeck-<version>-windows-x64.streamDeckPlugin` | The optional [Stream Deck plugin](streamdeck.md), installed by the Stream Deck application. It is a zip archive with `tessera-streamdeck.exe`, `LICENSE` and `THIRD-PARTY-NOTICES.html`; the program inside is signed like the others, the package itself carries no signature. |
| `SHA256SUMS.txt` | The SHA-256 checksums of the other three (see [Verifying a download](#verifying-a-download)). |

The installer and the zip contain the five programs, `LICENSE`, `THIRD-PARTY-NOTICES.html` (the licenses of the
libraries compiled into the programs), the JSON schema of `tessera.toml` and the QMK firmware
module (`firmware\qmk`, see [rgb.md](rgb.md#a-qmk-keyboard)).

| | Installer (MSI) | Portable zip |
|---|---|---|
| Needs administrator rights | Yes (installs per machine; there is no per-user MSI) | No |
| Location | `C:\Program Files\Tessera` (changeable with `INSTALLFOLDER`) | Any folder, e.g. `%LOCALAPPDATA%\Programs\Tessera` |
| `PATH`, Start menu entries | Set up (system `PATH`) | By hand |
| `C:\ProgramData\Tessera` for machine files | Created with the required permissions | By hand ([configuration.md](configuration.md#the-files-must-be-protected)) |
| Upgrade | Install the new MSI ([below](#upgrading-with-the-installer)) | Replace the files ([below](#upgrading-the-portable-installation)) |
| Uninstall | Apps & Features or `msiexec /x` | Delete the folder |
| Software distribution (Intune, SCCM, GPO) | Yes ([below](#silent-installation-and-software-distribution)) | No |

Either way your configuration (`%USERPROFILE%\.config\tessera`), logs and session state
(`%LOCALAPPDATA%\Tessera`) live outside the program folder, are shared by both kinds of
installation and are never touched by installing, upgrading or uninstalling.

* **Installer:** installs per machine into `Program Files\Tessera`, adds it to the `PATH` and
  creates Start menu entries. It also creates `C:\ProgramData\Tessera` for
  [machine wide files](#machine-wide-configuration-administrators) with the permissions Tessera
  requires (owner `Administrators`; full control for `Administrators` and `SYSTEM`, read for
  `Users`; no inherited entries), and resets them if the directory already exists. Without
  administrator rights, use the zip.
* **Portable archive:**
  1. Extract it to a directory, e.g. `%LOCALAPPDATA%\Programs\Tessera`.
  2. Add that directory to your `PATH` (Settings → System → About → Advanced system settings →
     Environment Variables), so that `tesserac` works in every terminal.

### Verifying a download

**Code signing:** the programs (also the one inside the Stream Deck plugin) and the installer
are signed with Authenticode, with the self-issued **Latinum** code signing certificate that all
Latinum apps (Tessera, Castellan, Cavea, Scry, Fenestra) share, and with a timestamp; test builds
too. Releases up to 0.5.0 are unsigned. Windows does not know a self-issued certificate: the
administrator prompt shows an unknown publisher unless you trust the certificate (below).
SmartScreen warns when you open the downloaded MSI ("Windows protected your PC" → *More info* →
*Run anyway*) even then, because it goes by the reputation of a publisher, which only a
purchased certificate builds up. The signature still shows that the file is unchanged since it
was signed with this certificate. Check it in PowerShell:

```powershell
$signature = Get-AuthenticodeSignature .\Tessera-<version>-windows-x64.msi
$signature.SignerCertificate.Thumbprint
$signature.Status
```

The thumbprint must be `ACBC5CA496DA5A78048D7257EFC973874D5233E3` (subject `CN=Latinum`). The status
is `UnknownError` as long as Windows does not trust the certificate, and `Valid` after you
trusted it; `NotTrusted` means the certificate is blocked on this PC (in the *Untrusted
Certificates* store), and `HashMismatch` or `NotSigned` mean the file is damaged or not the one
that was signed.

*Optional: trusting the certificate.* Only if you trust the source of the file. Windows then
trusts **everything** signed with this certificate, i.e. all Latinum apps, and shows *Latinum*
as the publisher; AppLocker and WDAC (App Control) can then allow them with a publisher rule. In
a PowerShell window started as administrator, in the download folder:

```powershell
$signature = Get-AuthenticodeSignature .\Tessera-<version>-windows-x64.msi
if ($signature.SignerCertificate.Thumbprint -ne 'ACBC5CA496DA5A78048D7257EFC973874D5233E3') { throw 'Wrong certificate.' }
Export-Certificate -Cert $signature.SignerCertificate -FilePath latinum-codesign.cer
Import-Certificate -FilePath latinum-codesign.cer -CertStoreLocation Cert:\LocalMachine\Root
Import-Certificate -FilePath latinum-codesign.cer -CertStoreLocation Cert:\LocalMachine\TrustedPublisher
```

The certificate then sits in *Trusted Root Certification Authorities* (a self-issued
certificate is its own root) and in *Trusted Publishers*. If you trusted it once for another
Latinum app, nothing needs to be done. To undo it, delete it from both stores (`certlm.msc`). The
same public certificate is in the repository as
[`packaging/latinum-codesign.cer`](../packaging/latinum-codesign.cer).

**Version information:** every program carries a version resource (Explorer: *Properties →
Details*; PowerShell: `(Get-Item .\tessera.exe).VersionInfo`): product *Tessera*, the
manufacturer *Tessera contributors*, the product version (e.g. `0.2.0-rc.1`) and a numeric file
version that equals the version of the MSI (`<major>.<minor>.<patch>.<build>`).

**Checksums:** `SHA256SUMS.txt` lists the SHA-256 checksum of every file of the release. Check
the files you downloaded with PowerShell (in the download folder):

```powershell
Get-Content SHA256SUMS.txt | ForEach-Object {
    $expected, $name = $_ -split '\s+', 2
    if (Test-Path $name) {
        $actual = (Get-FileHash $name -Algorithm SHA256).Hash
        '{0}  {1}' -f $(if ($actual -eq $expected) { 'OK      ' } else { 'MISMATCH' }), $name
    }
}
```

Every file must show `OK`. The checksums come from the same release page as the files: they
detect a damaged download, not a tampered release.

**Build provenance:** releases of the public repository carry a build provenance attestation
for the zip, the MSI and the Stream Deck plugin. Check it with the [GitHub CLI](https://cli.github.com/), naming the
release workflow and the tag of the version you downloaded:

```powershell
gh attestation verify Tessera-0.2.0-windows-x64.msi --repo axelcypher/windowmanager `
    --signer-workflow axelcypher/windowmanager/.github/workflows/release.yml `
    --source-ref refs/tags/v0.2.0
```

This proves that the file was built by the release workflow of this repository from the commit
of that tag. With `--repo` alone, the command only checks that some workflow of the repository
attested the file.

While the repository is private, releases have no attestation (see
[releasing.md](releasing.md#build-provenance)).

### From source

```powershell
git clone https://github.com/axelcypher/windowmanager
cd windowmanager
cargo build --release
$dest = "$env:LOCALAPPDATA\Programs\Tessera"
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item target\release\tessera*.exe $dest
```

## Silent installation and software distribution

The MSI installs per machine and needs administrator rights (or a deployment tool that runs it
as `SYSTEM`). From an elevated prompt:

```powershell
# Install or upgrade, without user interface, with a log
msiexec /i Tessera-0.1.0-windows-x64.msi /qn /norestart /l*v "$env:TEMP\tessera-install.log"
# Another folder (pass it again with every upgrade, or the upgrade moves Tessera back)
msiexec /i Tessera-0.1.0-windows-x64.msi /qn /norestart INSTALLFOLDER="D:\Apps\Tessera"
# Uninstall with the same MSI file
msiexec /x Tessera-0.1.0-windows-x64.msi /qn /norestart
```

In PowerShell, `msiexec` returns before it is done; to wait for it and get its exit code use
`$p = Start-Process msiexec.exe -ArgumentList '/i Tessera-0.1.0-windows-x64.msi /qn /norestart' -Wait -PassThru; $p.ExitCode`.

| Exit code | Meaning |
|---|---|
| 0 | Done. |
| 3010 | Done; files that were in use are cleaned up at the next restart (see [Upgrade](#upgrading-with-the-installer)). Tessera works without that restart. |
| 1603 | Failed, e.g. without administrator rights (the log says why); nothing was changed. |
| 1618 | Another installation is running; try again later. |

* **Always pass `/norestart`**: without it, a silent installation that ends with 3010 may
  restart the computer.
* **Identification:** the *upgrade code* `{8D4FE21D-5C60-487B-9497-97AAF47CE2CE}` is the same
  for every version; the *product code* changes with every build. The entry in Apps & Features
  is called *Tessera*, its version is `<major>.<minor>.<patch>.<build>` (the full version,
  e.g. `0.2.0-rc.1`, is in its comment). Intune detects the MSI by its product code by itself.
* **Machine wide configuration:** deploy `defaults.toml` and `policy.toml` into
  `C:\ProgramData\Tessera` after the MSI, which creates the folder with the right permissions
  (see [configuration.md](configuration.md#the-files-must-be-protected)).
* **Start at login for all users:** the MSI does not enable autostart (users do that in the
  settings application or with `tesserac autostart enable`). To start Tessera for everyone, add
  it to the machine's Run key, e.g. with a Group Policy Preference, an Intune script or:

  ```powershell
  New-ItemProperty -Path 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Tessera `
    -PropertyType String -Value '"C:\Program Files\Tessera\tessera.exe"' -Force
  ```

  Users cannot turn that entry off with `tesserac autostart disable` or the switch of the
  settings application (both manage only the user's own entry). A user who also has their own
  entry is not affected: the second instance exits right away ("already running").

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

Turn on **Start Tessera when I sign in** on the **Daemon** page of the settings application, or
use the command line:

```powershell
tesserac autostart enable                    # or: tesserac enable-autostart (komorebic name)
tesserac autostart enable --config D:\dotfiles\tessera.toml
tesserac autostart status
tesserac autostart disable                   # or: tesserac disable-autostart
```

Both register the `tessera.exe` of this installation in
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (per user, no administrator rights needed).
When the settings application edits another file than the default one (`--config`, e.g. opened
from the tray of a Tessera started with `--config`), the switch registers that file. After
moving the installation to another folder, the settings application shows that the entry still
points to the old location; **Fix** (or `tesserac autostart enable` from the new location)
updates it. `tesserac autostart status` points out such an entry as well.

Windows replaces environment variables such as `%LOCALAPPDATA%` in a `REG_EXPAND_SZ` entry when
it runs it, and Tessera reads entries the same way, so an entry written by a script with them is
understood. That the Explorer does so in a plain `REG_SZ` entry as well (the kind `reg add` and
most tools write) has been observed but not verified at a sign-in; Tessera assumes it, for the
program and its arguments. For this reason a path that contains the name of a defined variable
between `%` signs (a folder named `%USERNAME%`) cannot be registered: both commands refuse it,
because the entry might start another file.

### Running elevated

Windows does not let a normal process move windows of elevated (administrator) applications.
To manage those as well, Tessera itself must run elevated. Use a scheduled task instead of the
Run key (from an elevated PowerShell):

```powershell
tesserac autostart disable
$exe = (Get-Command tessera.exe).Source
schtasks /Create /TN "Tessera" /TR "`"$exe`"" /SC ONLOGON /RL HIGHEST /F
```

Leave **Start Tessera when I sign in** in the settings application off then: with the Run key
entry as well, two instances start at sign-in, and if that one is first, Tessera runs without
administrator rights. The settings application and `tesserac autostart enable` point this out
when they find such a task (in the root folder of the Task Scheduler, named `Tessera` or starting
a `tessera.exe`; they only read the Task Scheduler), and so does `tesserac autostart status`
while the Run key entry exists. Should the Task Scheduler list tasks there that your account may
not read (for example one that another administrator account created), they are named as well,
since one of them might be it. Whether Windows lists such tasks to your account at all has not
been verified; if it does not, no note can point to them.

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


## Upgrade

Read the release's section in `CHANGELOG.md` (also the text of the GitHub release) first:
changes to the configuration are the entries that start with **Configuration:**, first in
*Added*, *Changed* and *Removed*.

### Automatic updates

Tessera looks for a new version itself (`[update]` in
[configuration.md](configuration.md#update); on by default, stable releases only, every six
hours). When it found one, the tray shows a notification, and the tray menu an entry
*Install update x.y.z…*. Click either, read the release notes and choose *Yes*; or use the
*Daemon* page of the settings application, or the command line:

```powershell
tesserac update status    # installed and available version, release notes, last check
tesserac update check     # look now
tesserac update install   # asks, then downloads, verifies and installs (--yes: without asking)
```

Tessera downloads the installer of the release and the release's `SHA256SUMS.txt` (only files of
that release of `axelcypher/tessera-wm`, through GitHub's API, which sends the download on to
GitHub's storage), installs the file only if its SHA-256 checksum matches, and keeps it with the installer's log in
`%LOCALAPPDATA%\Tessera\updates` (the next update replaces them). The installer runs with a
progress bar and no questions (`msiexec /i … /passive /norestart`) after Windows asked for
administrator rights; it closes Tessera's programs as described in
[the next section](#upgrading-with-the-installer) and starts the window manager again. If you
cancel the administrator prompt, nothing changes and the update stays offered.

* The updater checks the checksum, not the signature (see
  [Verifying a download](#verifying-a-download)): the checksum protects against damaged and
  swapped downloads, HTTPS against a forged server, but not against a compromised release on
  GitHub.
* Only a copy installed with the MSI updates itself. The portable zip and builds from source
  are told about new versions too, but get the release page instead of an installation.
* An elevated Tessera (the scheduled task of [Running elevated](#running-elevated)) starts the
  installer with your normal rights as well, so Windows asks here too; it may come back without
  administrator rights after the update, as below. While it runs elevated, install updates from
  the tray menu (or with `tesserac update install` from an elevated terminal): the settings
  application runs with normal rights and its *Install* button is off. The installer is then kept
  in `C:\ProgramData\Tessera\updates` (only administrators can change it) and its log in your
  temporary folder.
* **The repository is private:** GitHub shows its releases only with a token, read from the
  generic credential `latinum/github/releases` of your Windows account. With Castellan and its
  automatic sync switched on, Castellan creates it from Vault
  (`apps/extern/github/latinum-releases-read#TOKEN`; the entry is always on Tessera's app list for
  Castellan). Without Castellan, create a fine-grained personal access token on GitHub
  (*Settings › Developer settings › Fine-grained tokens*) for the repository
  `axelcypher/tessera-wm` with the permission *Contents: Read-only* (GitHub adds *Metadata:
  Read-only*) and store it in the settings under **System › Credentials** (*Store value…*), or in
  a terminal:

  ```powershell
  cmdkey /generic:latinum/github/releases /user:latinum /pass
  ```

  `cmdkey` then asks for the password: paste the token there. That way it is neither on the
  command line, where other programs could read it, nor in the history of the shell. An entry
  stored earlier with another user name (`/user:token`) keeps working: only the name of the
  entry and its value count.

  The other Latinum applications (Scry, Cavea, Castellan) read the same entry, so one token with
  read access to their repositories serves all of them. Tessera reads it for every check and
  download (no restart needed), sends it only to `api.github.com` and never to the storage the
  download is sent on to, and neither logs nor saves it. Without it GitHub answers with 404, and
  `tesserac update status` and the settings application say how to store one; a token that is
  invalid or expired is reported as such (status 401), while checking as well as while
  downloading. Remove it with `cmdkey /delete:latinum/github/releases`.
* If the repository is ever renamed or moved, GitHub's API answers with a redirect. Tessera does
  not follow it (the releases at the new address would not pass its checks); it reports the
  move and points at the release page, from which that update is installed by hand.
* What a check found is kept in `%LOCALAPPDATA%\Tessera\update.json`, so a version is announced
  only once and the tray entry is back after a restart.

### Upgrading with the installer

Run the new MSI (double click, or `msiexec /i … /qn /norestart`); there is no need to uninstall
the old version first. The new version replaces the old one in the same folder.

* **The reliable way, also for scripts:** stop Tessera first and start it afterwards.

  ```powershell
  tesserac stop            # restores every window
  msiexec /i Tessera-0.2.0-windows-x64.msi /qn /norestart
  tesserac start
  ```

* **If Tessera is running** when the installer replaces its files, Windows Installer asks the
  programs to close through the Windows Restart Manager. *This path has not been verified with a
  real upgrade on Windows yet; until it has, stop Tessera before upgrading as shown above.* The
  programs handle the request (`ENDSESSION_CLOSEAPP`) like a regular stop:
  * the window manager restores every window, saves the arrangement and exits, as with
    `tesserac stop`;
  * the bar gives its screen space back and exits;
  * the wallpaper/RGB service releases the RGB devices (they return to their own lighting),
    removes the wallpaper and exits;
  * the settings application closes, unless it has unsaved changes: then it stays open and says
    so. Save or discard the changes, close it, and choose to retry in the installer; a silent
    installation cannot wait for that and ends as described in the next point.

  The window manager and the settings application register themselves for this case, so
  Windows starts them again when the installation is done (with the same `--config`; the window
  manager restores the arrangement of the session and starts the new bar and wallpaper/RGB
  service). With the full user interface Windows may first show which programs it will close.
  To keep the installer from closing programs at all, pass `MSIRESTARTMANAGERCONTROL=Disable`;
  files in use are then replaced at the next restart (exit code 3010, as below).

  A *forced* shutdown does not wait for anyone: with `MSIRMSHUTDOWN=1` (the Restart Manager's
  `RmForceShutdown`) Windows ends the settings application after about 30 seconds even when it
  refused because of unsaved changes, and those changes are lost. Do not force it while someone
  may be editing the settings; stop Tessera first instead.
* **Another program's installer** may close only the bar or only the wallpaper/RGB service
  through the Restart Manager, when it replaces a file that only this process has loaded. They
  exit as on a regular stop (exit code 0), and the window manager, which keeps running, treats
  that like any deliberate exit of a companion: it does not start them again by itself (see
  [daemon.md](daemon.md#bar-and-fx-companions)), and neither registers itself with Windows for a
  restart (only the window manager and the settings application do). The bar stays away and the
  wallpaper and RGB effects stay off until the configuration changes or you choose *Restart bar
  and FX* in the tray menu (or run `tesserac stop` and `tesserac start`).
* **If Windows cannot close it** — Tessera runs in another user's session (several users signed
  in, Remote Desktop servers), or the installation runs as `SYSTEM` from a deployment tool — the
  installer replaces the files anyway: the old files are moved aside and deleted at the next
  restart, and msiexec ends with exit code **3010**. The running instances keep the old version
  until they are restarted, at the next sign-in or with `tesserac stop` and `tesserac start`.
  Pass `/norestart`, or the computer may be restarted at the end of a silent installation.
  Restart Tessera after such an upgrade rather than leaving it running: a bar or wallpaper
  service restarted by an old daemon would be the new version.
* **An elevated Tessera** (the scheduled task of [Running elevated](#running-elevated)) may not
  get its administrator rights back when Windows starts it again. Stop it before the upgrade and
  start the task afterwards: `tesserac stop`, install, `schtasks /Run /TN Tessera`.
* **Prereleases and rebuilds:** a prerelease (e.g. `0.2.0-rc.1`) and the release of the same
  version (`0.2.0`) replace each other, and so does a rebuild of the same version: there is
  only ever one *Tessera* in Apps & Features.
* **Going back to an older version** (e.g. `0.2.0` → `0.1.0`): the installer refuses to install
  an older version over a newer one. Stop Tessera (`tesserac stop`, so that no window stays
  hidden), uninstall the newer version, then install the older one. Your configuration is kept;
  see [Configuration across versions](#configuration-across-versions).

### Upgrading the portable installation

```powershell
tesserac stop                                        # restores every window
$dest = "$env:LOCALAPPDATA\Programs\Tessera"          # where you extracted it
Remove-Item "$dest\*" -Recurse                         # drops files the new version no longer has
Expand-Archive Tessera-0.2.0-windows-x64.zip -DestinationPath $dest
tesserac start
```

Programs in use cannot be replaced, so stop Tessera first (also the settings application, if it
is open). The autostart entry points to the folder, not to a version, and stays valid.

### Configuration across versions

* **Upgrade:** a newer version reads the configuration of an older one. When a key is renamed
  or removed, `CHANGELOG.md` says so and `tesserac check` points at it.
* **Going back** to an older version, or sharing one `tessera.toml` between computers with
  different versions: a key the older version does not know is an **error** in the user file
  (typos never pass silently). The older version then runs without the whole user file — with
  the machine and built-in defaults — and reports it ([When a file cannot be applied](configuration.md#when-a-file-cannot-be-applied)).
  `tesserac check` lists the keys; remove them, or keep a copy of the file from before the
  upgrade. In `defaults.toml` and `policy.toml` unknown keys are only warnings, so machine
  files written for a newer version still apply to the keys the older version knows.
* **State files:** a session file (`session.json`) that an older version cannot read is ignored:
  the windows stay where they are and Tessera arranges them anew. Stop Tessera with
  `tesserac stop` before switching versions, so that no window is left hidden for the other
  version to restore.

## Uninstall

### Installed with the MSI

Stop Tessera and turn off its autostart (for every user who enabled it), then uninstall it in
*Settings → Apps → Installed apps → Tessera* or from an elevated prompt:

```powershell
tesserac stop
tesserac autostart disable
schtasks /Delete /TN "Tessera" /F 2>$null        # only if you created the elevated task
# With the MSI file of the installed build (every build has its own product code, so another
# MSI file of the same version does not uninstall it):
msiexec /x Tessera-0.1.0-windows-x64.msi /qn /norestart
# Without it (any installed build):
Get-ItemProperty HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\* |
    Where-Object DisplayName -eq 'Tessera' |
    ForEach-Object { Start-Process msiexec.exe -ArgumentList "/x $($_.PSChildName) /qn /norestart" -Wait }
```

This removes the programs, the Start menu entries and the `PATH` entry. It keeps
`C:\ProgramData\Tessera` (the administrator's machine files) and every user's configuration,
logs and session state; remove those by hand if you no longer need them (see below).

### Portable installation

```powershell
tesserac stop
tesserac autostart disable
schtasks /Delete /TN "Tessera" /F 2>$null        # only if you created the elevated task
Remove-Item -Recurse "$env:LOCALAPPDATA\Programs\Tessera"   # the executables
```

Remove the directory from your `PATH` as well.

### Your data

```powershell
# Your configuration, logs and session state
Remove-Item -Recurse "$env:USERPROFILE\.config\tessera", "$env:LOCALAPPDATA\Tessera"
# Elevated: machine wide files
Remove-Item -Recurse "$env:ProgramData\Tessera"
```
