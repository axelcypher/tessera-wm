# IPC protocol

Tessera processes talk to each other over a local, per-user channel: `tesserac`, the bar and the
settings application send requests to the window manager daemon (`tessera`) and to the
wallpaper/RGB service (`tessera-fx`). Scripts can use the same protocol. The Rust implementation
is the `tessera-ipc` crate (`Client`, `serve`, `serve_with_peer`).

## Transport

| | Windows | Other platforms (development) |
|---|---|---|
| Endpoint | named pipe `\\.\pipe\tessera-<service>-<session id>-<user SID>` | Unix socket `$XDG_RUNTIME_DIR/tessera-<service>-<uid>.sock` (mode `0600`) |
| Services | `wm` (daemon), `fx` (wallpapers and RGB) | same |

Security on Windows:

* The pipe's DACL grants access only to the current user and `SYSTEM`; remote clients are
  rejected. It carries a medium integrity label, so an elevated daemon is reachable from normal
  processes of the same user, but not from sandboxed (low integrity) processes.
* The daemon creates the pipe with `FILE_FLAG_FIRST_PIPE_INSTANCE`: it never serves a pipe name
  that another process created first.
* **Pipe name taken by another user.** The name is predictable, and named pipes are visible to
  every user of the machine, so another user can create it first (on a terminal server, for
  example). The daemon then probes the pipe: if it is served by another user (or every instance
  stays busy), it serves under a private name instead — the standard name followed by 128
  random bits — and writes that name to `%LOCALAPPDATA%\Tessera\ipc\<service>.pipe`, which
  other users can neither read nor write. `tessera-ipc` clients read that file when the standard
  name does not exist, belongs to another user or stays busy for half a second (a squatter can
  keep its own instance busy; a server that is merely busy is still waited for until the
  timeout). Scripts that connect to the pipe directly should do the same (see the example). If
  the name is held by the same user, another instance is running and the daemon does not start a
  second one.
* Clients open the pipe with `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` (the server may
  identify the client but cannot impersonate it) and verify that the server process runs as the
  same user with at least medium integrity (`GetNamedPipeServerProcessId` and the process token:
  a sandboxed process of the same user is refused like another user; for an elevated server
  whose token cannot be read, the pipe's owner must be `Administrators` or `SYSTEM`, or the user
  with a pipe whose integrity label is at least medium — a sandboxed process can hide its token,
  but not raise the label of its pipe).
* The server learns the client's process id, elevation and integrity level
  (`GetNamedPipeClientProcessId` and the client's token). While the daemon runs elevated it
  refuses `exec`, `reload-configuration`, `load` and `save` from clients that are not elevated.

**Separate namespace (tests and development).** With the environment variable
`TESSERA_IPC_NAMESPACE` set to 1–64 letters, digits, `-` or `_`, a process and the processes it
starts use `<namespace>.<service>` in place of the service name, for example
`\\.\pipe\tessera-dev.wm-<session id>-<user SID>` and `%LOCALAPPDATA%\Tessera\ipc\dev.wm.pipe`.
They neither reach nor disturb a Tessera that runs with the standard names. Any other value
(also an empty one) gives a namespace derived from it (`invalid-<hash>`), never the standard
names. The test suites use a random namespace, so `cargo test` never talks to a Tessera that
runs on the same machine.

The variable applies to every build, also to an installed Tessera (for example to keep the programs
of a development build away from the installed ones). Set in your profile or in `HKCU\Environment`, it moves
`tesserac`, the settings application and every Tessera program started afterwards into that
namespace, while a Tessera started without it (for example at sign-in, before the variable was
set) keeps the standard names: then `tesserac` and the settings report `Tessera is not running
in the IPC namespace "<name>" (TESSERA_IPC_NAMESPACE)`, and `tesserac start` cannot start
another one (only one Tessera runs per user) and names the namespace as well. Remove the
variable to reach that Tessera. The bar names the namespace in its log the same way.

PowerShell example:

```powershell
$sid  = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$sess = (Get-Process -Id $PID).SessionId
$name = "tessera-wm-$sess-$sid"
# Written by the daemon while another user holds the standard name (see above).
$private = "$env:LOCALAPPDATA\Tessera\ipc\wm.pipe"
if (Test-Path $private) { $name = Split-Path -Leaf (Get-Content $private) }
$pipe = New-Object System.IO.Pipes.NamedPipeClientStream('.', $name, 'InOut')
$pipe.Connect(2000)
$w = New-Object System.IO.StreamWriter($pipe); $w.AutoFlush = $true
$r = New-Object System.IO.StreamReader($pipe)
$w.WriteLine('{"type":"command","command":"focus left"}')
$r.ReadLine()    # {"status":"ok"}
```

## Framing

* One JSON document per line (UTF-8, terminated by `\n`; a preceding `\r` is ignored).
* Requests are limited to **64 KiB**. A longer request is answered with an `error` response and
  the connection is closed.
* Responses and notifications are limited to 16 MiB.
* Every request gets exactly one response, in order. A connection can carry any number of
  requests.

## Timeouts

| Who | Limit |
|---|---|
| Server | The first complete request must arrive within **5 s** after connecting. |
| Server | A connection without a request for **30 s** is closed (subscriptions are exempt). |
| Client (`tessera-ipc`) | A response must arrive within **7 s** (`Client::set_timeout`). Connections idle for longer than 20 s, or whose previous request failed, are re-established before the next request. Data that arrives while a read times out is kept: a notification line interrupted by `Subscription::set_timeout` continues with the next read. |
| Daemon | A command that the window manager does not answer within 5 s gets an `error` response. |

## Requests to the window manager (`wm`)

Requests are objects with a `type`:

| Request | Response |
|---|---|
| `{"type":"command","command":"<command line>"}` | `ok` (optionally with a `message`) or `error` |
| `{"type":"query","what":"<key>"}` | `text` or `error` |
| `{"type":"state"}` | `state` |
| `{"type":"subscribe"}` | `ok`, then notifications |
| `{"type":"ping"}` | `pong` |
| `{"type":"community-rules"}` | `json`: the status of the community rules (below) |
| `{"type":"update-community-rules"}` | `ok` at once (the check runs in the background), or `error` while they are disabled or when the updater is not running (`the community rules updater is not running`: the daemon could not start its background thread, or it stopped after an internal error) |
| `{"type":"desktop-icons"}` | `json`: what Tessera does with the desktop icons (below) |
| `{"type":"update-status"}` | `json`: the status of the automatic updates (below) |
| `{"type":"check-for-update"}` | `ok` at once (the check runs in the background), or `error` while an update is being installed, while the machine policy switched the updates off, or when the updater is not running |
| `{"type":"install-update","version":"0.2.1"}` | `ok` at once (download, verification and installation run in the background), or `error` when `version` is not the version offered, the copy was not installed with the installer, an installation runs already, the policy switched the updates off, or Tessera runs elevated and the client does not. The client asks the user first. |

`command` takes every command of the [command reference](commands.md) in komorebic syntax, e.g.
`"move-to-workspace 2"`, `"focus-named-workspace \"my web\""` or `"exec wt.exe"`. Commands that
change a setting locked by the machine policy are refused with an `error` (see
[configuration.md](configuration.md#locked-keys)).

`query` keys: `focused-monitor-index`, `focused-workspace-index`, `focused-workspace-name`,
`focused-workspace-layout`, `focused-container-index`, `focused-window-index`,
`focused-window-title`, `focused-window-exe`, `monitor-count`, `workspace-count`,
`managed-window-count`, `paused` (`tesserac query list`).

`community-rules` describes komorebi's community application rules (`[community_rules]` in
[configuration.md](configuration.md#community_rules); `tesserac rules community` prints it).
Times are Unix times in seconds, `null` when unknown:

```json
{"status":"json","value":{"enabled":true,"locked":false,
 "url":"https://raw.githubusercontent.com/LGUG2Z/komorebi-application-specific-configuration/master/applications.json",
 "interval_hours":24,"cache_file":"C:\\Users\\me\\AppData\\Local\\Tessera\\community-rules.json",
 "checking":false,"checks":1,"last_check":1760509200,"downloaded_at":1760422800,"next_check":1760595600,
 "entries":226,"rules":366,"excluded":2,"skipped":[],"last_error":null,"last_error_at":null,
 "overridden":[{"entry":"Zoom","conditions":"exe = \"Zoom.exe\"","effect":"ignore",
   "by":"exe = \"Zoom.exe\"","instead":"manage"}],
 "uncovered":[{"entry":"IntelliJ IDEA","conditions":"class = \"SunAwtDialog\"",
   "by":"exe = \"idea64.exe\"","missing":["class"]}],"preparing":false}}
```

`checks` counts the checks finished since Tessera started: after `update-community-rules`, a
client waits until it grows and `checking` and `preparing` are `false`, then reads `last_error`
(`null` when the check succeeded). `preparing` is `true` while the background thread converts
the rules for a changed configuration; `rules`, `entries`, `excluded`, `skipped`,
`overridden` and `uncovered` describe the rules in use. `overridden` lists the community rules
that the configured rules override: the entry, the community rule's conditions and effect, the
configured rule (its name or conditions) and what applies instead. `uncovered` lists the
community `ignore`s that keep some windows of a configured rule ignored because the rule does
not cover them: the entry, the community rule's conditions, the configured rule and the
properties it would have to look at as well (see `[community_rules]` in
[configuration.md](configuration.md#community_rules)).

`update-status` describes the automatic updates (`[update]` in
[configuration.md](configuration.md#update); `tesserac update status` prints it). `activity` is
`idle`, `checking`, `asking` (the tray's dialog is open), `downloading` (`downloaded` and
`total` in bytes) or `installing` (the installer runs and closes Tessera). `available` is the
newest release of the channel that is newer than `current`, `null` when there is none (or no
check succeeded yet). `build` is the build number of the running version (the fourth field of
its file version, which tells test builds of one version apart), `null` for a local build;
clients show `current (build N)`. `checks` counts the checks finished since Tessera started: after
`check-for-update`, a client waits until it grows and `activity` is no longer `checking`, then
reads `last_error` (a check that was already running when it asked finishes first). After
`install-update` it waits until `installs` (requests carried out, also refused or cancelled
ones) grows, or `activity` is `installing`, and reads `install_error`. `installable` is `false` for a copy that was not installed with the installer; `elevated` is
`true` while Tessera runs elevated (it then refuses `install-update` from clients that are not).
`token` is `true` when the last check or download sent the token from the credential manager
(`latinum/github/releases`; never the token itself), and `installer_asset` and `checksums_asset`
are the API addresses the files are downloaded from:

```json
{"status":"json","value":{"current":"0.2.0","build":57,"enabled":true,"locked":false,"channel":"stable",
 "interval_hours":6,"activity":"idle","available":{"version":"0.2.1","tag":"v0.2.1",
 "name":"Tessera 0.2.1","notes":"## Fixed\n…","page":"https://github.com/axelcypher/tessera-wm/releases/tag/v0.2.1",
 "published_at":"2026-11-20T10:00:00Z","prerelease":false,"installer":"Tessera-0.2.1-windows-x64.msi",
 "installer_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.2.1/Tessera-0.2.1-windows-x64.msi",
 "installer_size":17240064,"checksums_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.2.1/SHA256SUMS.txt",
 "installer_asset":"https://api.github.com/repos/axelcypher/tessera-wm/releases/assets/707715575",
 "checksums_asset":"https://api.github.com/repos/axelcypher/tessera-wm/releases/assets/707715587"},
 "last_check":1763632800,"next_check":1763654400,"last_error":null,"install_error":null,
 "downloaded":0,"total":null,"installable":true,"elevated":false,"checks":1,"installs":0,
 "releases_page":"https://github.com/axelcypher/tessera-wm/releases","token":true}}
```

`desktop-icons` describes the desktop icons (`[desktop_icons]` in
[configuration.md](configuration.md#desktop_icons); `tesserac desktop-icons` prints it): the
configured `opacity` (percent), `hidden` (by a command or the configuration), `auto_hide`, its
delay, whether auto-hide faded them out (`auto_hidden`), the pause, the look Tessera asked for
last (`visible`, `alpha` 0–255; requested from the style worker, not read back from the window),
whether the opacity can be changed on this system
(`opacity_supported`), the last `problem` (omitted when there is none) and whether the policy
locks the commands (`locked`):

```json
{"status":"json","value":{"opacity":40,"hidden":false,"auto_hide":true,"auto_hide_delay_ms":5000,
 "auto_hidden":false,"paused":false,"visible":true,"alpha":102,"opacity_supported":true,"locked":false}}
```

Examples:

```json
→ {"type":"command","command":"focus left"}
← {"status":"ok"}

→ {"type":"command","command":"focuss left"}
← {"status":"error","message":"unknown command 'focuss' (did you mean 'focus'?)"}

→ {"type":"command","command":"focus-follows-mouse enable"}
← {"status":"error","message":"'focus-follows-mouse enable' was refused: the setting general.focus_follows_mouse is locked by the machine policy"}

→ {"type":"query","what":"focused-workspace-name"}
← {"status":"text","text":"code"}

→ {"type":"ping"}
← {"status":"pong","version":"0.1.0","protocol":1}

→ {"type":"bogus"}
← {"status":"error","message":"invalid request: unknown variant `bogus`, expected one of `command`, `query`, `state`, `subscribe`, `ping` ..."}
```

## Requests to the FX service (`fx`)

| Request | Response |
|---|---|
| `{"type":"set-wallpaper","monitor":0,"name":"aurora"}` (`monitor: null` = all) | `ok` / `error` |
| `{"type":"list-wallpapers"}` | `json` |
| `{"type":"set-effect","name":"rainbow"}` | `ok` / `error` |
| `{"type":"list-effects"}` | `json` |
| `{"type":"list-devices"}` | `json` |
| `{"type":"rgb-retry","device":"Desk strip"}` (no `device` = every device with a problem) | `ok` / `error` |
| `{"type":"rgb-preview"}` | `json` |
| `{"type":"set-paused","paused":true}` | `ok` |
| `{"type":"status"}` | `json` |
| `{"type":"subscribe"}` | `ok`, then notifications |
| `{"type":"ping"}` | `pong` |

The content of the `json` responses is described in [wallpapers.md](wallpapers.md) and
[rgb.md](rgb.md). Each entry of `list-devices` also carries `leds`: the canvas position of every
LED in LED order as `[x, y]`, from 0 to 1 measured from the top-left corner of the canvas
(`tesserac fx devices --leds` draws them), and `geometry`: the geometry the device reports for
`layout = "auto"` (`"line"`, `{"zones": [{"leds": n, "matrix": {"width", "height", "map"}}]}` or
`{"points": {"points": [[x, y], …], "aspect": a}}`). An OpenRGB controller that was added
automatically (`auto_add`) has `controller`: its name as OpenRGB reports it (`name` adds ` #2`,
` #3` … for the second, third … of identical controllers in the server's order, also when an
earlier one is configured; `match` set to that `name` binds exactly that controller); configured
devices have none.

Every entry of `list-devices` carries the device's status (see [rgb.md](rgb.md#device-status)):
`state` (`connected`, `connecting`, `failed`, `disabled`), `error` (the last error, human-readable)
and `problem`, the kind of problem `error` describes: `name-not-resolved`, `unreachable`,
`refused`, `not-found`, `in-use`, `no-reply`, `protocol`, `ignored`, `config` or `internal`. A
`connected` device may have one too (a WLED controller that does not answer: Tessera keeps
sending). Times are milliseconds since the Unix epoch, each only when known: `since` (when the
state and problem began), `last_frame` (the last frame handed to the device without an error),
`attempts` (failed attempts in a row), `retry_at` (the next attempt) and `answered` (WLED: the last
answer to the reachability check).

`rgb-retry` ends the wait of the named device's connection (a working connection is opened anew);
it answers `error` if no device of that name is known, if the device has no connection (disabled,
or left out for its configuration: its status has no `since`) or if RGB is disabled.

`rgb-preview` is the live preview of the settings app's device layout: `monitors` (`index`,
`id`, `name`, `primary`, `rect` = `[x, y, width, height]` in desktop pixels), `sample_monitor`,
`frame` (where the RGB canvas lies on the desktop: `area`, `legacy` = the rectangle canvas
coordinates refer to, `visible` = the rectangles an LED outside is moved onto; each
`{"x", "y", "width", "height"}`), `image` (the last canvas image the devices were fed:
`width`, `height` and `rgb`, 8-bit RGB as hexadecimal text, row by row; `null` while the LEDs are
off) and `devices` (as `list-devices`). It is refreshed about once a second.

## Responses

Every response has a `status`:

| `status` | Fields |
|---|---|
| `ok` | `message` (optional string) |
| `error` | `message` |
| `state` | `state`: the complete window manager state (below) |
| `text` | `text` |
| `json` | `value` (any JSON) |
| `pong` | `version` (of the answering process, with the build number of a numbered build: `0.2.0 (build 57)`), `protocol` (currently `1`) |

## The state

`{"type":"state"}` and notifications carry a snapshot of the window manager:

```json
{
  "status": "state",
  "state": {
    "paused": false,
    "focus_follows_mouse": false,
    "mouse_follows_focus": true,
    "focused_monitor": 0,
    "monitors": [
      {
        "index": 0,
        "id": "DEL4310-5&1a6c0954&0&UID209155",
        "name": "DELL U2720Q",
        "alias": "main",
        "rect": { "x": 0, "y": 0, "width": 3840, "height": 2160 },
        "work_area": { "x": 0, "y": 0, "width": 3840, "height": 2100 },
        "dpi": 144,
        "focused_workspace": 0,
        "workspaces": [
          {
            "index": 0,
            "name": "code",
            "layout": "bsp",
            "monocle": false,
            "tiling": true,
            "focused_container": 0,
            "containers": [
              { "windows": [ { "id": 263362, "title": "main.rs - Visual Studio Code", "exe": "Code.exe", "class": "Chrome_WidgetWin_1" } ], "focused": 0 }
            ],
            "floating": []
          }
        ]
      }
    ],
    "focused_window": { "id": 263362, "title": "main.rs - Visual Studio Code", "exe": "Code.exe", "class": "Chrome_WidgetWin_1" },
    "foreground": null,
    "sticky": [],
    "scratchpad": [],
    "scratchpad_visible": false
  }
}
```

(`tesserac state --json` prints the same; the JSON schema of all types is part of
`tessera-core`. Fields may be added in later versions; clients should ignore unknown fields.)

## Notifications

After `{"type":"subscribe"}` is answered with `ok`, the connection only carries notifications,
one per line, until either side closes it:

```json
{"event":"focus","state":{ ... }}
{"event":"workspace","state":{ ... }}
```

| Field | Meaning |
|---|---|
| `event` | What happened: `focus`, `workspace`, `layout`, `stack`, `float`, `sticky`, `maximize`, `resize`, `retile`, `lock`, `scratchpad`, `title`, `window-managed`, `window-unmanaged`, `window-moved`, `window-minimized`, `window-restored`, `window-destroyed`, `rule-enforced`, `monitors`, `pause`, `settings`, `session-restored`. New events may be added. |
| `state` | The window manager state after the change (`null` for FX notifications). |
| `data` | Service specific payload; the field is left out when there is none. |

The FX service sends `wallpaper-changed`, `effect-changed`, `paused`, `shader-error`,
`media-error`, `gpu-disabled` and `gpu-enabled` (`state` is `null`, the payload is in `data`).
`wallpaper-changed` carries `{"span": …, "monitors": [{"monitor": 0, "name": "aurora"}, …]}`,
where `span` is written like `[wallpaper] span` in the file: `false`, `true` or, since the
desktop canvas, the string `"desktop"`. A subscriber that expects a boolean must accept the
string as well. `media-error` carries `{"path": …, "message": …}` for an image or video
background that cannot be shown (once per file version, again after a video that played breaks).

Each notification is serialized once and sent to every subscriber. A subscriber that reads too
slowly misses notifications; it then receives

```json
{"event":"lagged","state":null,"data":{"skipped":12}}
```

and should request the full state if it needs it. The daemon only builds state snapshots while
at least one client is subscribed.

## Versioning

`protocol` in `pong` is incremented on incompatible changes. New request types, response fields
and notification events can be added without a new protocol version.
