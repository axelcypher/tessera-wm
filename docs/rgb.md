# RGB devices

Tessera can drive the RGB lighting of your PC and room in sync with what is on screen, in the
spirit of SignalRGB: keyboards, mice, RAM, fans, LED strips and monitor backlights all show one
shared, animated picture. Three backends are supported:

| backend   | covers                                                         | transport                   |
|-----------|----------------------------------------------------------------|-----------------------------|
| `openrgb` | everything [OpenRGB](https://openrgb.org) supports (hundreds of devices) | OpenRGB SDK server (TCP)  |
| `wled`    | [WLED](https://kno.wled.ge) LED controllers                     | realtime UDP + JSON API     |
| `razer`   | Razer devices through Synapse's Chroma SDK                     | Chroma SDK REST API (HTTP)  |

RGB is off by default. Turn it on with `[rgb] enabled = true` in `tessera.toml`; the
wallpaper/RGB service (`tessera-fx`) then connects to the configured devices.

## Concepts

### The canvas

All devices share one **canvas**: a rectangle with normalized coordinates, `x` from `0.0`
(left) to `1.0` (right) and `y` from `0.0` (top) to `1.0` (bottom). When the source is the
wallpaper, the canvas is exactly the wallpaper of `sample_monitor`.

Every device occupies a rectangle on the canvas (`x`, `y`, `width`, `height`), and its LEDs are
spread inside that rectangle according to its `layout`. Each LED takes the colour of the canvas
at the **centre** of its position: `n` LEDs on a line of length `l` sit at
`(i + 0.5) / n × l`. Rectangles may overlap (two devices then show the same part of the picture)
and may stick out of the canvas (LEDs outside sample the nearest edge).

```text
(0,0) ┌──────────────────────────────────────────┐
      │  ┌──────────── keyboard ─────────────┐   │   x, y, width, height are fractions
      │  │ ● ● ● ● ● ● ● ● ● ● ● ● ● ● ● ● ● │   │   of the canvas
      │  │ ● ● ● ● ● ● ● ● ● ● ● ● ● ● ● ● ● │   │
      │  └───────────────────────────────────┘   │
      │  ● ● ● ● ● ● ● ● strip ● ● ● ● ● ● ● ●   │
      └──────────────────────────────────────────┘ (1,1)
```

### Sources

`[rgb] source` selects what is painted on the canvas:

* `effect` (default) – an animated RGB effect package (`[rgb] effect`, with `effect_params`).
* `wallpaper` – the live wallpaper of monitor `sample_monitor`, so the room lighting follows
  the desktop. Needs `[wallpaper] enabled = true`; otherwise the effect is used.
* `off` – all LEDs are kept off (black) while Tessera runs.

### Layouts

| `layout`     | LED order                                                                          |
|--------------|------------------------------------------------------------------------------------|
| `auto`       | The device's own geometry: OpenRGB matrix zones (keyboards, matrix fans) and Razer grids at their real cell positions; anything else as `horizontal`. |
| `horizontal` | One row through the middle of the rectangle, left to right.                       |
| `vertical`   | One column through the middle of the rectangle, top to bottom.                    |
| `ring`       | Around the edge of the rectangle, **clockwise starting at the top-left corner**: along the top edge to the right, down the right edge, back along the bottom, up the left edge. LEDs are spaced evenly along the *physical* perimeter, taking the canvas aspect ratio into account, so a 16:9 rectangle gets more LEDs on its long edges. |

`reverse = true` inverts the LED order of any layout (a `ring` then runs counter-clockwise,
ending at the top-left corner).

With `auto`, an OpenRGB controller that has a matrix zone is split into horizontal bands, one
per zone, from top to bottom (a matrix zone is as tall as its number of rows, any other zone one
row); its matrix LEDs sit at their cell centres. A device restricted to one `zone` uses that
zone's matrix, if it has one.

### Colour pipeline

For every LED, the canvas colour (sRGB, `0.0–1.0` per channel) goes through these steps, in
this order:

1. clamp each channel to `0.0–1.0` (invalid values become `0`),
2. multiply by `[rgb] brightness` × the device's `brightness` × the service's own dimming
   (for example while fading out),
3. multiply each channel by the device's `white_point` channel / 255,
4. raise to the power `gamma`,
5. scale to `0–255` and round to the nearest integer.

### Connections and status

Each connection – one per OpenRGB server, one per WLED controller, one for the Razer Chroma
SDK – runs in the background and reconnects automatically (after 1 s, doubling up to 30 s).
A slow or unreachable device never slows down rendering: only the newest frame is ever waiting
to be sent, and frames are sent at most `[rgb] fps` times per second. Colours that did not change
are not sent again; only WLED gets the last frame repeated every second as a keepalive, and the
Razer session a heartbeat every five seconds.

`tesserac fx devices` lists every configured device (and every automatically added OpenRGB
controller) with its state – `disabled`, `connecting`, `connected` or `failed` – its LED count
and the last error. A failed connection keeps retrying in the background.

Configuration changes are applied while running: devices whose connection settings (backend,
host, port; for Razer the set of device types) did not change keep their connection, and new
placement, layout, brightness or calibration values take effect with the next frame. Removed
devices are turned off before their connection closes.

When the session locks or the displays sleep (with `off_when_idle = true`), and when RGB is
disabled, the LEDs are turned off. When Tessera exits, OpenRGB devices are set to black, WLED
strips get a final black frame and return to their own effect after one second, and the Razer
session is ended, which hands the devices back to Synapse.

## Reference

### `[rgb]`

| key                | type            | default    | description |
|--------------------|-----------------|------------|-------------|
| `enabled`          | bool            | `false`    | Master switch. When `false`, no network connection is opened at all. |
| `fps`              | integer 1–120   | `30`       | Upper bound of frames sent to each device per second. |
| `brightness`       | float 0.0–1.0   | `1.0`      | Global brightness, multiplied with each device's `brightness`. |
| `source`           | string          | `"effect"` | `effect`, `wallpaper` or `off` (see [Sources](#sources)). |
| `effect`           | string          | `"rainbow"`| Effect package used when `source = "effect"`. |
| `effect_params`    | table           | `{}`       | Parameters passed to the effect. |
| `sample_monitor`   | integer         | `0`        | Monitor whose wallpaper is sampled when `source = "wallpaper"`. |
| `off_when_idle`    | bool            | `true`     | Turn the LEDs off while the session is locked or the displays sleep. |
| `workspace_colors` | list of colours | `[]`       | Flash this colour per workspace index when switching workspaces (empty: disabled). |

### `[rgb.openrgb]`

The default OpenRGB SDK server. Start OpenRGB, open the *SDK Server* tab and click *Start
Server* (or run `OpenRGB --server`); enable *Start at login* and *Start server* in the settings
to have it always available.

| key        | type    | default       | description |
|------------|---------|---------------|-------------|
| `enabled`  | bool    | `true`        | Connect to this server. When `false`, devices that use it are disabled. |
| `host`     | string  | `"127.0.0.1"` | Host name or IP address of the server. |
| `port`     | integer | `6742`        | Port of the SDK server. |
| `auto_add` | bool    | `true`        | Add every controller of this server that no `[[rgb.devices]]` entry uses, stacked in equal, non-overlapping full-width rows covering the canvas (in the server's order). |

The connection is only opened when it is needed: with `auto_add = true` or when at least one
enabled `openrgb` device uses it.

### `[[rgb.devices]]`

One table per device. Keys that only apply to some backends are marked.

| key            | type            | default      | description |
|----------------|-----------------|--------------|-------------|
| `name`         | string          | required     | Display name. For OpenRGB it is also the default `match`. |
| `backend`      | string          | required     | `openrgb`, `wled` or `razer`. |
| `enabled`      | bool            | `true`       | Disabled devices open no connection and show as `disabled`. |
| `host`         | string          | –            | **wled** (required): IP address or host name of the controller. **openrgb**: another OpenRGB server than `[rgb.openrgb]`. |
| `port`         | integer         | –            | **wled**: realtime UDP port (default `21324`). **openrgb**: server port (default: `[rgb.openrgb] port`). |
| `match`        | string          | `name`       | **openrgb**: part of the controller name to look for (case-insensitive). |
| `zone`         | string          | –            | **openrgb**: use only this zone of the controller (case-insensitive; an exact name wins over a partial one). |
| `led_count`    | integer 1–10000 | –            | **wled**: number of LEDs. Read from the controller (`/json/info`) when omitted. |
| `razer_device` | string          | –            | **razer** (required): `keyboard`, `mouse`, `mousepad`, `headset`, `keypad` or `chromalink`. |
| `x`, `y`       | float −1.0–2.0  | `0.0`        | Top-left corner of the device on the canvas. |
| `width`        | float 0.0–4.0   | `1.0`        | Width on the canvas. |
| `height`       | float 0.0–4.0   | `0.1`        | Height on the canvas. |
| `layout`       | string          | `"auto"`     | `auto`, `horizontal`, `vertical` or `ring` (see [Layouts](#layouts)). |
| `reverse`      | bool            | `false`      | Invert the LED order. |
| `brightness`   | float 0.0–1.0   | `1.0`        | Device brightness, multiplied with `[rgb] brightness`. |
| `gamma`        | float 0.1–5.0   | `1.0`        | Gamma exponent applied after brightness and white point. |
| `white_point`  | colour          | `"#ffffff"`  | What pure white is scaled to, per channel (`"#ffd0a0"` warms the device up). |

Rules per backend:

* **OpenRGB.** A device binds to the first controller, in the server's order, whose name
  contains `match` and that no earlier device uses. Two devices with the same `match` therefore
  bind to two identical controllers (two RAM sticks, for example), and devices with different
  `zone`s can share one controller. A device with a `zone` only ever updates that zone; the
  controller's other zones keep what OpenRGB shows there. Each driven controller is switched to
  its *Direct* mode once after connecting. When the controller list changes (a device is
  plugged in, or OpenRGB rescans), the devices are matched again without reconnecting.
* **WLED.** Each controller (`host` and `port`) can be used by one device. Enable *Sync
  interfaces → Realtime → Receive UDP realtime* in WLED (it is on by default).
* **Razer.** All Razer devices share one Chroma SDK session; each `razer_device` type can be
  configured once. The LED grids are fixed by the Chroma SDK: keyboard 6 × 22, mouse 9 × 7,
  keypad 4 × 5, mousepad 15, headset 5, Chroma Link 5.

## Examples

### OpenRGB: everything, automatically

```toml
[rgb]
enabled = true
source = "wallpaper"

[rgb.openrgb]
auto_add = true   # the default
```

Every controller of the local OpenRGB server gets a full-width row of the canvas, top to
bottom in OpenRGB's order. Use `tesserac fx devices` to see what was found.

To place some controllers yourself and leave the rest automatic, add devices for them; a
controller used by a device is no longer added automatically:

```toml
[[rgb.devices]]
name = "Keyboard"
backend = "openrgb"
match = "huntsman"      # part of the controller name shown in OpenRGB
x = 0.1
y = 0.6
width = 0.8
height = 0.3            # layout = "auto": the keyboard's key matrix

[[rgb.devices]]
name = "Front fans"
backend = "openrgb"
match = "motherboard"
zone = "ARGB Header 1"
x = 0.0
y = 0.0
width = 0.2
height = 1.0
layout = "vertical"
```

### A WLED strip behind the monitor

A strip glued around the back of a 16:9 monitor, starting at the top-left corner and running
clockwise (seen from the front):

```toml
[rgb]
enabled = true
source = "wallpaper"

[[rgb.devices]]
name = "Monitor backlight"
backend = "wled"
host = "192.168.1.50"
led_count = 120        # optional: read from the controller when omitted
x = 0.0
y = 0.0
width = 1.0
height = 1.0
layout = "ring"
```

If the strip runs counter-clockwise, add `reverse = true`. If it starts at another corner,
remap it in WLED with an LED map (`ledmap.json`), or start the strip at the top-left corner.

### A Razer keyboard

```toml
[rgb]
enabled = true

[[rgb.devices]]
name = "BlackWidow"
backend = "razer"
razer_device = "keyboard"
x = 0.2
y = 0.7
width = 0.6
height = 0.25          # the 6 × 22 key grid is stretched over this rectangle
```

Razer Synapse with *Chroma Connect* (the Chroma SDK) must be running. Tessera registers as a
Chroma app named "Tessera"; if another Chroma app takes over the lighting, check the Chroma
app settings in Synapse.

### Calibration

LEDs rarely match the screen. Calibrate one device at a time with a plain white or grey
picture:

```toml
[[rgb.devices]]
name = "Desk strip"
backend = "wled"
host = "desk-strip.local"
y = 0.9
brightness = 0.6         # this strip is much brighter than the rest
white_point = "#ffc8a0"  # cheap WS2812B strips are bluish: tone blue and green down
gamma = 2.2              # dark colours look washed out: make them darker
```

* Adjust `white_point` until white looks neutral next to the monitor, then `brightness` until
  the devices match each other. `[rgb] brightness` dims everything at once.
* Raise `gamma` (typically 1.8–2.8) if dark and medium colours look too bright or pale; keep
  `1.0` for devices that already correct gamma themselves. If WLED is set to gamma-correct
  colours itself (LED preferences), correct in one place only.

## Troubleshooting

Run `tesserac fx devices` first: the error of a device says what went wrong. Common messages:

| message | what to do |
|---------|------------|
| `connection refused by 127.0.0.1:6742 – is the OpenRGB SDK server enabled?` | Start OpenRGB and its SDK server (*SDK Server* tab → *Start Server*), check the port. |
| `no answer from … – is the host reachable and the port allowed by the firewall?` | The host does not answer: check the address, the network and the firewall of the remote PC. |
| `no controller on … matches "…" (controllers: …)` | `match` (or `name`) is not part of any controller name; the message lists the names. |
| `controller "…" has no zone "…" (zones: …)` | Use one of the listed zone names. |
| `zone "…" of "…" has no LEDs (resize it in OpenRGB)` | Addressable headers start with size 0 in OpenRGB: set the zone size in OpenRGB first. |
| `every controller matching "…" is already used by another device` | Two devices match the same single controller: make `match` more specific. |
| `cannot read the LED count from WLED: …` | Set `led_count`, or check that the WLED web interface is reachable on port 80. |
| `WLED … does not accept realtime UDP packets` | Enable *Receive UDP realtime* in WLED and check the `port`. |
| `connection refused by localhost:54235 – is Razer Synapse with Chroma Connect (the Chroma SDK) running?` | Install/start Synapse with the Chroma Connect module. |
| `Chroma SDK error 1167 (device not connected)` | Synapse knows no device of this `razer_device` type. |

More tips:

* **Colours look wrong on one device.** Check `white_point`, `gamma` and that the device is in
  the right place (`layout`, `reverse`). OpenRGB devices without a *Direct* mode cannot show
  per-LED colours (a warning is logged).
* **A WLED device shows `connected` but stays dark.** UDP has no acknowledgements, so a WLED
  device counts as connected once packets are being sent. Check the address, that the
  controller is on and that *Receive UDP realtime* is enabled.
* **Another program fights over the LEDs.** Close SignalRGB, iCUE, Armoury Crate, Aura Sync or
  other lighting software that controls the same devices, or make sure OpenRGB is the only
  program accessing them.
* **The lighting stutters.** Lower `[rgb] fps`; slow controllers (some RAM sticks, USB hubs)
  cannot take more than 15–30 updates per second.
* Errors are logged once per change, not on every reconnect attempt, in
  `%LOCALAPPDATA%\Tessera\logs`. For the full connection history, set
  `TESSERA_LOG=tessera_rgb=debug,info`.

## Supported protocol versions

* **OpenRGB SDK.** Tessera announces protocol version 3 and uses the lower of 3 and the
  server's version, so it works with SDK servers of every protocol version: protocol 0 servers
  (the first OpenRGB releases with an SDK server) never answer the version request, and Tessera
  falls back to protocol 0 after one second; servers speaking protocol 4 or later serve
  protocol 3 to it. Packets used: `REQUEST_CONTROLLER_COUNT`,
  `REQUEST_CONTROLLER_DATA`, `REQUEST_PROTOCOL_VERSION`, `SET_CLIENT_NAME`,
  `DEVICE_LIST_UPDATED`, `RGBCONTROLLER_UPDATELEDS`, `RGBCONTROLLER_UPDATEZONELEDS` and
  `RGBCONTROLLER_SETCUSTOMMODE`. Profiles, plugins and segments are not used.
* **WLED.** The realtime UDP protocol (port 21324): DRGB for up to 490 LEDs, DNRGB packets of up
  to 489 LEDs for longer strips (up to 10 000 LEDs), with a 2 s realtime timeout refreshed at
  least every second. The LED count is read from the JSON API (`GET /json/info`, port 80).
  Strips longer than 490 LEDs need a WLED release that supports DNRGB.
* **Razer Chroma SDK REST API** (Razer Synapse with Chroma Connect). Sessions are
  created with `POST http://localhost:54235/razer/chromasdk` (Razer's documented path; if it
  answers 404, `/razer/chromasdkapp` is tried), kept alive with a heartbeat every 5 s and
  deleted on exit. Effects: `CHROMA_CUSTOM` (keyboard, mousepad, headset, keypad, Chroma Link)
  and `CHROMA_CUSTOM2` (mouse). Only plain `http` on the local machine is used.
