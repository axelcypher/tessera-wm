# Running Tessera

`tessera.exe` is the window manager itself: it watches the desktop, arranges windows, registers
the hotkeys, shows the tray icon and starts the bar (`tessera-bar.exe`) and the wallpaper/RGB
service (`tessera-fx.exe`). `tesserac.exe` is the command line client that talks to it.

This page covers starting and stopping, what Tessera does to your windows and to the desktop
icons, crash recovery, elevation, multiple monitors, files and logs, and the known limits.

## Starting and stopping

```text
tesserac start            start Tessera in the background (returns once it answers)
tesserac stop             stop it; every window is restored
tesserac ping             is it running (and is its window manager responsive)?
tesserac autostart enable start Tessera at login (per user, no administrator rights needed;
                          the settings application has a switch for it as well)
```

`tesserac start` launches `tessera.exe` detached from the terminal: closing the terminal does
not stop Tessera, and programs started with the `exec` command never inherit that terminal.
You can also start `tessera.exe` directly:

| Option | Meaning |
|---|---|
| `--config <file>` / `-c` | Use another configuration file instead of `%USERPROFILE%\.config\tessera\tessera.toml`. |
| `--clean` | Do not restore the window arrangement of the previous run. |
| `--no-companions` | Do not start the bar and the wallpaper/RGB service. |
| `--foreground` | Stay attached to the terminal and log to it. Ctrl+C or closing the terminal stops Tessera (and restores the windows). |

Only one instance runs per user session; a second start reports "already running" (exit code
2).

Tessera stops cleanly when you sign out or shut down: the session end is handled before any
other pending notification, all windows are made visible and opaque again and the arrangement is
saved, all within the few seconds Windows allows. When an installer needs its files (an
upgrade with the MSI, through the Windows Restart Manager), it stops the same way, as with
`tesserac stop`, and is started again with the same `--config` once the installation is done
(see [installation.md](installation.md#upgrading-with-the-installer)).

### Start at sign-in

`tesserac autostart enable [--config <file>]` writes the value `Tessera` under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`: the quoted path of the `tessera.exe` next
to `tesserac.exe`, followed by `--config <file>` (made absolute) when given. `disable` removes
it, `status` prints it and says on stderr when it starts another `tessera.exe` than the one next
to `tesserac.exe` (an old install location). `tesserac enable-autostart` and `disable-autostart` are the same
commands under their komorebic names. The entry is per user and needs no administrator rights.
Windows replaces `%NAME%` (environment variables) in the entry when it runs it: in a
`REG_EXPAND_SZ` value always, in a plain `REG_SZ` value as observed (not verified at a sign-in).
A path that contains the name of a defined variable between `%` signs is therefore refused. When a
scheduled task starts Tessera elevated at sign-in
([Running elevated](installation.md#running-elevated)), `enable` says so on stderr, and so does
`status` while the entry exists (without it, the task alone starts Tessera, as intended). Both
name the tasks there that cannot be read, as far as the Task Scheduler lists them.

The switch **Start Tessera when I sign in** on the **Daemon** page of the settings application
manages the same entry (see [settings.md](settings.md#start-at-sign-in)); it also tells you when
the entry starts another `tessera.exe` (an old install location) or another configuration file,
and rewrites it with **Fix**. When a scheduled task starts Tessera elevated
([Running elevated](installation.md#running-elevated)), it advises leaving the switch off.

To start Tessera elevated, or for every user of the computer, see
[installation.md](installation.md#start-at-login).

### The tray icon

The icon is the app symbol (three frames and a dot, white lines on a transparent background,
like every Latinum app icon; on a light taskbar it shows faintly); while Tessera is paused its
lines are grey. The symbol is drawn at runtime
from one source, `tessera_common::symbol`, which also gives the settings window its icon and
writes `packaging/tessera.ico` and the Stream Deck plugin icon
(`TESSERA_BLESS=1 cargo test -p tessera-common --test symbol_files`).

Double-clicking the icon opens the settings application (`tessera-settings.exe`, see
[settings.md](settings.md)); when Tessera runs with `--config`, the settings edit that file. The
context menu offers: pause, reload the configuration, open the configuration file (a commented
default is created if there is none), open the settings, open the log folder, restart the bar
and the FX service, and quit.
The tooltip shows the version, whether Tessera is paused and the active hotkey mode. The icon
comes back on its own when Explorer restarts.

## What Tessera does to windows

Tessera never sends messages to other applications' windows and waits for them. Moves and
resizes are asynchronous (`SetWindowPos` with `SWP_ASYNCWINDOWPOS`), showing and hiding uses
`ShowWindowAsync`, and the few calls that make Windows send messages to the target (changing
the transparency style, removing and restoring title bars, restore placement) run on a separate
worker thread. Before such a change the worker checks that the window responds; the changes of
a window that does not wait and are retried every second, the changes of other windows go
ahead. A hung application therefore cannot freeze window management or delay other windows; at
worst its own transparency or title bar changes late. When Tessera stops it waits up to two
seconds for the worker; a window that still does not respond keeps its entry in the recovery
list, and the next start of Tessera gives it back its title bar and opacity.

**Moving windows.** After a move to another monitor Tessera checks the position again 150 ms
later (the application resizes itself for the new DPI) and corrects it. Every later position
request replaces that correction, so a window does not jump back to an earlier place, also while
a `move` key is held across the monitor border. (Only a correction that is being carried out at
the very moment the new request is sent, a window of microseconds, can still land after it; the
window then stays at the corrected earlier place until Tessera positions it again.) A position
requested while a window is minimized is applied when it is shown or restored again. Only
windows Tessera manages are moved when they are restored, and only to a place Tessera asked for
since you last dragged them: a window you unmanaged and moved stays where you put it. A floating
window, or a window of a workspace without tiling, that you moved with `Win+Arrow` or that its
application moved stays there, too.

**Hiding windows of inactive workspaces** (`[general] window_hiding`):

- `hide` (default): `SW_HIDE`. Windows of inactive workspaces disappear from the taskbar. Every
  state change is unambiguous, which makes this the most robust mode.
- `minimize`: windows stay in the taskbar; restoring one from the taskbar switches to its
  workspace. If you minimize a window within a few milliseconds of a workspace switch, Windows
  reports exactly the same thing as Tessera's own minimize, so that minimize may be taken for
  Tessera's. An application that hides one of these minimized windows (closing to the tray,
  for example) keeps it hidden: Tessera stops managing the window when its workspace comes into
  view instead of showing it, and when the application shows it again Tessera restores it and
  tiles it on the current workspace. That also holds after Tessera was stopped or restarted in
  between: such a window stays in the recovery list until its application shows it.

komorebi's default, "cloak", depends on undocumented shell COM interfaces whose identifiers and
layouts change between Windows builds. Tessera only uses documented APIs.

**Invisible borders.** Windows 10 and 11 windows have an invisible resize border of several
pixels. Tessera measures it per window (DWM extended frame bounds) so that the *visible* frames
line up with the configured gaps. The measurement is skipped while a window is hidden,
minimized or still maximized and done again after it is shown.

**Focus.** Windows only lets the foreground application change the foreground window. Tessera
uses the documented input trick (a synthetic zero mouse move) so that focus commands and
`focus-follows-mouse` work reliably. With `mouse_follows_focus` (default on) the cursor moves to
where the focused window is going, even while it is still moving there; once you move or resize
a window yourself, the cursor goes to where you put it.

**Maximized and fullscreen windows.** A window you maximize through its title bar stays
maximized; Tessera tiles it again when you restore it. A window that covers its whole monitor
without a frame — games in borderless mode, video players, a browser in fullscreen mode — is
left exactly as it is (no position, border or transparency) until it leaves fullscreen.

**Borders** (`[border]`): `implementation = "system"` uses the Windows 11 DWM border colour
(zero overhead, width fixed by Windows); `"overlay"` draws a transparent click-through window
around the focused window (any width, works on Windows 10, scales with the monitor DPI).

**Transparency** (`[transparency]`) makes unfocused windows translucent with layered window
attributes. Windows that use layering themselves (colour keys, per-pixel alpha) are left alone.
A window is layered only while it is translucent: when it gets the focus (or the transparency
ends for it) it becomes opaque and loses the layered style as soon as it answers, as Windows
advises for layered windows that are opaque again (a window that does not answer looks opaque
at once and stays layered until it answers, also over a restart of Tessera). Programs that draw with OpenGL,
Vulkan or DirectX (the settings app, games, many editors) flicker in a layered window, also at
full opacity. After a crash, the next start gives windows left translucent their normal look
back; a window left layered at full opacity is not touched, because it may use layering itself.

**Hotkeys** are registered with `RegisterHotKey`. Bindings whose commands are all incremental
(focus, move, resize, cycling, padding) repeat while the keys are held; everything else fires
once per press. A combination another program already holds is reported once (tray
notification and log) and Tessera keeps running without it. A combination passed to the
focused application (`"pass"`) is typed again with its modifiers, also if you released them
before Tessera got to it, and also in a oneshot mode that ends with the key. Application
specific bindings that name the file description of a program (whkd's application names) read
it from the program file in the background when the program's window gets the focus; a hotkey
waits at most 100 ms for it.

## The desktop icons

`[desktop_icons]` (see [configuration.md](configuration.md#desktop_icons)) makes the icons on the
desktop translucent, hides them on request (`hide-desktop-icons`, `toggle-desktop-icons`, e.g. on
a hotkey) or fades them out while the desktop is not used (`auto_hide`). `tesserac desktop-icons`
shows what Tessera does with them right now.

**What Tessera changes.** Explorer's icon view (`SysListView32` inside `SHELLDLL_DefView`, a
child of `Progman` or of a `WorkerW`, depending on the Windows build). Nothing is loaded into
Explorer — no injected code, no hooks. The opacity is the same technique as `[transparency]`: the
view becomes a layered window (`WS_EX_LAYERED`, possible for child windows since Windows 8) with
an alpha value. On the raised desktop of Windows 11 24H2 and later the shell itself makes
`SHELLDLL_DefView` a layered window whose surface carries the transparency between the icons;
there Tessera gives that window the alpha value instead (only the value, the style stays the
shell's, and Explorer gets no message). A layered icon view inside it would get a surface of its
own that Windows draws opaque: its transparent background laid a dark film over the whole
wallpaper, as dark as the icons were opaque, which came and went with every auto-hide fade
(0.1.0). Hiding uses `ShowWindowAsync` on the view; Windows' own *Show desktop icons* setting is
never changed (Tessera shows the view again only if that setting is on and the policy *Hide and
disable all items on the desktop*, `NoDesktop`, does not apply). The wallpaper windows are never
changed (on the raised desktop the live wallpaper is a child of `Progman` directly below
`SHELLDLL_DefView`). Changes that make Windows send messages to Explorer (the layered style) run
on the style worker after Explorer answered, like every other style change: a busy Explorer
delays the icons, never window management, and while it does not respond only the latest look
waits. Fades are ten alpha steps over `fade` seconds.

**Tried on the raised desktop only.** On the raised desktop of Windows 11 24H2 with a live
wallpaper the translucent icons were checked on a real desktop (10 November 2026): translucent,
the wallpaper as bright as without icons, no drawing errors. Clicks, drag and drop, the selection
frame and renaming were not checked yet, nor Windows 10 and Windows 11 before 24H2 (with and
without a wallpaper program that split the desktop), where the view itself is layered; elsewhere
the opacity has only been checked through the window attributes Windows reports back. Hiding
does not use the layering. If the icons look wrong with an `opacity` below 100 (no change, a dark
or filled area instead of the wallpaper, icons that do not repaint):

* set `opacity = 100`: hiding and auto-hide work without the layering;
* to get the icons back right away: `tesserac show-desktop-icons` (or the hotkey), or stop
  Tessera (`tesserac stop`), which gives them their normal look back;
* or switch the feature off: remove `[desktop_icons]` (the defaults leave the icons alone).

**When the opacity is not possible.** Tessera checks the result through window attributes: the
layered style must stick, the alpha value must read back as set (`GetLayeredWindowAttributes`),
and a view that was shown must still be shown with a size once it became layered. If a check
fails, Tessera makes the view opaque again at once, logs a warning, and from then on only shows
and hides the icons (without fades); `tesserac desktop-icons` says *not available on this system*
with the reason. These checks cannot see what is drawn: if Windows accepts the attributes but
draws the view wrongly, the status still says the opacity is available (see above).

**Auto-hide.** The icons fade out after `auto_hide_delay` seconds without activity over the
desktop. Activity brings them back and starts the delay again; nothing holds them. Activity is:

* the mouse moving over the visible desktop (the desktop is the window under the cursor);
* the desktop getting the focus: a click on it, *Show desktop* (Win+D, the corner of the
  taskbar), or Tessera focusing it when you switch to an empty workspace;
* input other than mouse movement (a key, a click, the wheel) while the desktop has the focus
  and the cursor rests over it, so typing to select an icon brings them back. With the cursor
  on another window the same input does not count: the wheel over a window on another monitor,
  a click on Tessera's bar, keys typed while the mouse rests on a window. Tessera's own hotkeys
  do not count either: input up to a second after a hotkey is taken as its keys, and input
  while a modifier key (Shift, Ctrl, Alt or Win) is held counts only once the modifiers are
  released without a hotkey in between (or after a second at most, if the desktop still has
  the focus and the cursor still rests over it), so the modifier you press before the hotkey's
  key does not count. A key combination with a modifier on the desktop (Ctrl+A to select all
  icons) therefore counts when you let go of the modifier. Input elsewhere after the modifier
  (the Win key opens the Start menu and you type there, the mouse moves over a window) drops
  it: it never counts later. Tessera
  cannot tell keys from clicks this way, and programs that inject keys (keep-awake tools) count
  while the desktop has the focus and the cursor rests over it, for example on an empty
  workspace;
* Tessera resuming from a pause.

On an empty workspace the icons therefore fade out after the delay like anywhere else, also
while the desktop keeps the focus. Auto-hide watches only while it is on, the icons are not
hidden by a command, Tessera is not paused, no fullscreen application (a game, a video) has the
focus and the session is not locked. Then Tessera's UI thread looks four times per second
whether there was any input since the last look (`GetLastInputInfo`, one call); only if there
was, it reads the cursor position, the window under it and, for other input, the foreground
window. It registers no raw input and no hook for this: a mouse with a high report rate does not
wake Tessera up more often. The manager hears of activity at once when the mouse moves onto the
desktop, then about twice per second while it goes on (at most every 0.4 s), and of its end at
most one look later. So the icons do not fade out while the mouse moves over the desktop, also
with the smallest delay of one second, and the delay counts from the last activity.

While Tessera is paused the icons look exactly as Windows draws them. With a fullscreen
application on one monitor and the desktop on another, a click on that desktop brings the icons
back (the mouse alone does not, see above).

**Explorer restarts.** `TaskbarCreated` (Explorer started again, or rebuilt its taskbar, for
example after a DPI change) makes Tessera apply the current look again at once and once more
three seconds later. Every look is compared with the window as it is now, not with what Tessera
did last, so a view whose style Explorer reset gets it again. A new icon view (another window or
another Explorer process: a real restart) is left as Explorer created it and the current look is
faded in from there; the same view keeps its look (hidden icons are not shown in between). If the
view is missing (Explorer not running) Tessera tries again every two seconds, ten times — one
attempt per interval, however many fade steps found it missing — and with the next Explorer
start. After display and setting changes the look is applied again too.

**Windows' own setting.** If you switch *Show desktop icons* on again while Tessera hides the
icons, Explorer shows them. The next `tesserac desktop-icons`, desktop icons command or look at
the settings tab takes them as shown (two seconds after Tessera hid them at the earliest), so the
status says so and one `toggle-desktop-icons` hides them again. A display or setting change
before that hides them again. A shown view is taken as your choice only if it is the view
Tessera hid (the same window of the same Explorer process) and Tessera has seen the hiding take
effect: two seconds after hiding Tessera reads the view once (again every two seconds, up to
five times, while Explorer has not handled the hide yet), and every status question reads it
too. So a busy Explorer that hides the icons late is not taken for the setting, and neither is a
new view: while Explorer starts again (also before Tessera hears of `TaskbarCreated`, an attempt
to find the view is due, or the view was not found) Explorer creates a new view shown, and the
next attempt (or the next `TaskbarCreated`) gives it the current look.

**Stopping** gives the icons back their normal look (visible, opaque, no layering). If Tessera
stops without doing so, the crash recovery below does.

## Crash recovery

Tessera is built so that a window can never stay hidden, translucent or without its title bar
because Tessera stopped unexpectedly (and neither can the desktop icons):

1. **Internal errors** inside the window manager are caught. Tessera undoes everything it did
   to windows (shows hidden windows, removes transparency, borders, stack bars and gives removed
   title bars back), starts the
   window manager again from the current desktop and shows a notification. After more than
   three internal errors within ten minutes it stops instead, again with all windows restored.
2. **Process crashes** (killed from the Task Manager, power loss of the process, an error on the
   UI thread): Tessera keeps a recovery list (`%LOCALAPPDATA%\Tessera\recovery.json`) of the
   windows it currently hides, the windows it made translucent and the windows whose title bar
   it removed (until the title bar is back), each with its *identity* (window handle,
   executable, process id and process start time). It is updated immediately whenever that set
   changes; a write that fails (a virus scanner holding the file, a full disk) is retried every
   second. The next start shows those windows again, resets their transparency and gives back
   their title bars — but only if the identity still matches. Window handles are reused by
   Windows; after a reboot or once an application restarted, a handle from the list can belong
   to an unrelated, intentionally hidden window, which is left alone. The list also notes what
   Tessera changed on the desktop icons — made the view layered, hid it — before the first
   change; the next start, and `tesserac stop` while Tessera does not run, undo exactly that: they
   remove an alpha layering (never a colour key) if Tessera added one, and show the view if
   Tessera hid it, unless the shell hides the icons on its own by now (Windows' *Show desktop
   icons* setting, the `NoDesktop` policy). A layering the shell had added itself is not listed.
   That needs no identity — it is the look Explorer creates the view with. If Explorer does not
   respond at a stop, the entry stays for the next start.
3. **The session** (`session.json`, the arrangement of windows on monitors and workspaces) is
   saved at most every five seconds and on exit. After a restart Tessera puts the windows back
   on their workspaces — again only windows whose identity matches. `--clean` or
   `[daemon] restore_session = false` start from scratch.

If the window manager thread stops responding, `tesserac ping` reports an error after five
seconds instead of claiming that Tessera is healthy, and the tray menu's *Quit* or
`taskkill /im tessera.exe` followed by `tesserac start` recovers everything as described above.

## Elevated applications

Windows prevents a normal process from moving the windows of an elevated (administrator)
process. Tessera recognises such windows and leaves them unmanaged instead of fighting with
them. To manage them too, run Tessera elevated (for example with a scheduled task "run with
highest privileges" at logon). The tray icon then keeps working across Explorer restarts. An
elevated Tessera still starts programs — `exec` commands, the bar, the wallpaper/RGB service,
the settings application — with your normal rights, as children of the Windows shell, because
the configuration file that asks for them is writable by unelevated processes (see
[configuration.md](configuration.md#running-elevated)).

## Monitors, DPI and sleep

- Monitors are identified by their device and serial number. Connecting, disconnecting and
  rearranging monitors is debounced (half a second) and then applied in one step: windows of a
  removed monitor move to the remaining ones and return when it comes back, with their
  workspaces.
- Moving a window between monitors with different scaling is followed by a short fix-up once
  the application has rescaled itself.
- After sleep, hibernation or unlocking the session the monitor configuration is checked again.
- Changing the scaling or the taskbar of a monitor re-arranges its windows.

## Virtual desktops

Windows' virtual desktops cloak the windows of the desktops that are not shown. Tessera treats a
cloaked window as *parked*: it leaves the layout of its workspace (no empty tile, no focus) but
keeps its place. When it is uncloaked (you switch back, or move the window back) it returns to
the same workspace, container, stack position and order — also around locked containers, and
also when the arrangement changed in the meantime. A parked window that is minimized meanwhile
comes back minimized. The place is kept when its monitor is disconnected and reconnected
meanwhile (a window that returns while the monitor is away waits on another monitor and goes
back with the monitor's other windows) and across a restart of Tessera with `restore_session`
(a window of the session that is on another desktop at the start is parked, too). It is lost
if its workspace is closed meanwhile; the window then returns as a new window. Tessera's own
workspaces remain the recommended way to organise windows; mixing both works.

## Bar and FX companions

With `[daemon] start_bar` / `start_fx` (default on) Tessera starts `tessera-bar.exe` when
`[bar] enabled = true`, and `tessera-fx.exe` when wallpapers or RGB are enabled. Both run next to
`tessera.exe`, follow the same configuration file and exit when Tessera exits. A companion that
crashes is restarted after 1 s, then 2 s, 4 s … up to one minute; a run of a minute resets the
delay. A companion that exits normally stays stopped until the configuration changes or you
choose *Restart bar and FX* in the tray menu. Tessera learns about a companion's exit from the
operating system; it does not poll.

## Files

| Path | Content |
|---|---|
| `%USERPROFILE%\.config\tessera\tessera.toml` | Your configuration (`TESSERA_CONFIG_HOME` overrides the directory). Reloaded automatically when saved (`[daemon] watch_config`). |
| `%ProgramData%\Tessera\defaults.toml`, `policy.toml` | Machine defaults and locked settings for managed environments (see the configuration documentation). |
| `%LOCALAPPDATA%\Tessera\session.json` | Window arrangement of the last run. |
| `%LOCALAPPDATA%\Tessera\recovery.json` | Windows currently hidden or made translucent by Tessera, and whether it changed the desktop icons (crash recovery). |
| `%LOCALAPPDATA%\Tessera\quicksave.json` | `quick-save` / `quick-load`. |
| `%LOCALAPPDATA%\Tessera\community-rules.json` | The last good download of komorebi's community application rules, with the time of the download and of the last check, the server's `ETag` and the source address (see `[community_rules]` in the configuration documentation). Deleting it makes Tessera download the file again. |
| `%LOCALAPPDATA%\Tessera\update.json` | What the last check for a new version of Tessera found, the server's `ETag` and the last version announced (see `[update]` in the configuration documentation). |
| `%LOCALAPPDATA%\Tessera\updates\` | The last installer the updater downloaded and verified, with the installer's log. |
| `%LOCALAPPDATA%\Tessera\logs\` | Daily log files, kept for `[daemon] log_retention_days` (default 7). |
| `%LOCALAPPDATA%\Latinum\credentials\tessera.json` | Tessera's app list for Castellan: the Windows Credential Manager entries it reads (the standard entries and `vault:` references of the enabled status tiles, and the update token), written after every applied configuration change when its content changes; a failed write is tried once more after 5 seconds and again after the next applied configuration (see [wallpapers.md](wallpapers.md#widgets-homelab-status-tiles)). The folder is shared by the Latinum applications; `TESSERA_DATA_HOME` does not move it. |

`TESSERA_DATA_HOME` moves everything under `%LOCALAPPDATA%\Tessera`. `tesserac paths` prints the
locations in use and `tesserac log` shows the end of the newest log file. The log level is
`[daemon] log_level` (`error`, `warn`, `info`, `debug`, `trace`).

State files are written atomically (a temporary file renamed over the old one) by a background
thread, so a slow or busy disk never delays window management. A write that fails is retried
every second until it succeeds (or a newer version replaces it). The session file is flushed to
the disk; the recovery list only matters until the next reboot and is not.

## Network

Tessera itself makes two kinds of outbound connections: the check for a new version of Tessera
(below) and the download of komorebi's community application rules (`[community_rules]`, see the
[configuration documentation](configuration.md#community_rules)). A background thread sends an
HTTPS GET request to `raw.githubusercontent.com` (or the configured `url`) shortly after the
start when the cached copy is older than `interval_hours` (default 24), then every
`interval_hours`, and when `tesserac rules update` or the settings application's *Update now*
asks for it. The request uses WinHTTP, part of Windows: the system's proxy configuration
(including WPAD and PAC scripts) and the Windows certificate store apply, and no TLS library is
bundled. Requests are conditional (`If-None-Match`), limited to 4 MiB and time out after
30 seconds per step and 90 seconds in all (a server that sends slowly cannot hold the thread);
failures are retried after 2 minutes, doubling up to 6 hours, and never affect window
management. Error messages name WinHTTP's text for the error code (e.g. "The operation timed
out"). `[community_rules] enabled = false` — also from the machine policy —
switches the download off.

The updater (`[update]`, see the [configuration documentation](configuration.md#update)) asks
`api.github.com` for the list of Tessera's releases a minute after the start and then every
`interval_hours` (default 6), with the same WinHTTP client, conditional requests (an unchanged
list is a "304 Not Modified") and the same retries. Only after you confirm an update it
downloads the installer and `SHA256SUMS.txt` from the release on `github.com` (at most 512 MiB,
15 minutes in all). `[update] enabled = false` switches the automatic checks off. The bar's
weather widget makes its own requests (see
[bar.md](bar.md)); the wallpaper/RGB service talks to devices on the local network.

## Resource use

Tessera does nothing while nothing happens on the desktop: it sleeps until a desktop
notification, a hotkey or a command arrives. The only periodic work is a check once a minute for
windows that vanished without a notification (and the community rules thread, which looks at
the clock every 15 minutes and downloads at most once per `interval_hours`, and the update
thread, which does the same for `[update] interval_hours`, see [Network](#network)). Auto-hiding desktop icons adds a timer on the UI thread four times per
second while auto-hide watches; each tick is one `GetLastInputInfo` call, and the cursor
position and the window under it are only read after input (no raw input, so the report rate of
the mouse does not matter), see [The desktop icons](#the-desktop-icons).
Location change notifications are only
subscribed for processes that own managed windows. Hide, minimize and move notifications of
windows Tessera does not manage (other than the foreground window) are dropped without asking
Windows anything. A window that is shown, restored from the minimized state, gets the focus or
changes its title is examined, whether Tessera manages it or not (it may have to be managed now,
a rule may match its title, the bar shows the focused window's title): that takes about fifteen
calls into Windows to read the window's properties, and, at most every five seconds per process,
a few more to read the process's executable, elevation and start time. The window manager's own
work is well under a microsecond per notification, and roughly 25 µs for a change of a managed
window including publishing the new state to the bar (measured without the calls into Windows,
`review3_bench_event_load`).

## Troubleshooting

| Symptom | What to do |
|---|---|
| A hotkey does nothing | Another program holds the combination; the tray notification and the log name it. Choose another binding. |
| A window is not tiled | `tesserac state` shows whether it is managed; elevated windows need an elevated Tessera; add a rule with `action = "manage"` for unusual windows. |
| A window keeps fighting its position | Add a rule with `action = "float"` for it, or report the application. |
| The configuration has an error | Tessera keeps the last valid configuration and shows a notification; `tesserac check` lists every problem. At startup it applies what it can and keeps the machine policy enforceable (see [configuration.md](configuration.md#when-a-file-cannot-be-applied)). |
| Windows are still hidden after a crash | Start Tessera again: it shows them. If Tessera cannot start, `tesserac stop` is not needed — the recovery list is applied by the next start. |
| The desktop icons are still translucent or hidden after a crash | `tesserac stop` (or the next start) gives them back. Icons hidden with Windows' own *Show desktop icons* setting (or the `NoDesktop` policy) stay hidden: right-click the desktop, *View*. |
| The desktop icons do not become translucent, or look wrong with an opacity below 100 (a dark or filled area, icons that do not repaint) | `tesserac desktop-icons` says whether Tessera found the opacity unavailable and why; its checks only read window attributes, so it may say *available* although the icons look wrong (the opacity has not been tried on Windows yet). Set `opacity = 100`: hiding and auto-hide work without it. To get the icons back at once: `tesserac show-desktop-icons`, `tesserac stop`, or remove `[desktop_icons]`. |

## Known limits

- Windows of elevated processes need an elevated Tessera (see above).
- Windows' virtual desktops are supported only as described above.
- Applications that enforce their own size (fixed-size dialogs, some games) may not fill their
  tile; give them a `float` rule.
- Minimize hiding cannot tell a user minimize from Tessera's own within a few milliseconds of a
  workspace switch (see *Hiding windows*).
