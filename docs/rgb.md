# RGB devices

Tessera can drive the RGB lighting of your PC and room in sync with what is on screen, in the
spirit of SignalRGB: keyboards, mice, RAM, fans, LED strips and monitor backlights all show one
shared, animated picture. Six backends are supported:

| backend    | covers                                                         | transport                   |
|------------|----------------------------------------------------------------|-----------------------------|
| `openrgb`  | everything [OpenRGB](https://openrgb.org) supports (hundreds of devices, among them many Corsair, Logitech, ASUS, MSI and Gigabyte products, RAM sticks and fan controllers) | OpenRGB SDK server (TCP)  |
| `wled`     | [WLED](https://kno.wled.ge) LED controllers                     | realtime UDP + JSON API     |
| `qmk`      | QMK keyboards with Tessera's firmware module (or SignalRGB's); every key individually, at its real position | raw HID (USB) |
| `razer`    | Razer devices through Synapse's Chroma SDK                     | Chroma SDK REST API (HTTP)  |
| `nanoleaf` | Nanoleaf Light Panels, Canvas, Shapes, Elements and Lines; every panel is one LED | Nanoleaf OpenAPI (HTTP) + UDP streaming |
| `govee`    | Govee lights with *LAN Control*; one colour per light          | Govee LAN API (UDP)         |

Philips Hue (Entertainment API, DTLS) and the vendors' own SDKs (Corsair iCUE, Logitech G HUB)
are not supported directly; use OpenRGB for Corsair and Logitech devices. Unlike SignalRGB
there is no graphical layout editor: devices are placed with coordinates in `tessera.toml`,
and `tesserac fx devices --leds` shows the result as a text drawing
([Checking the layout](#checking-the-layout)).

RGB is off by default. Turn it on with `[rgb] enabled = true` in `tessera.toml`; the
wallpaper/RGB service (`tessera-fx`) then connects to the configured devices.

## Concepts

### The canvas

All devices share one **canvas**: a rectangle with normalized coordinates, `x` from `0.0`
(left) to `1.0` (right) and `y` from `0.0` (top) to `1.0` (bottom). When the source is the
wallpaper (or the screen), the canvas is exactly the wallpaper (or the picture) of
`sample_monitor`.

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
  the desktop, also while the wallpaper is covered by windows. Needs
  `[wallpaper] enabled = true`; otherwise the effect is used.
* `screen` – whatever monitor `sample_monitor` shows (windows, video, games), captured with
  DXGI desktop duplication: an ambient light for everything on screen.
* `off` – all LEDs are kept off (black) while Tessera runs.

[effects.md](effects.md) describes the sources in detail.

### Layouts

| `layout`     | LED order                                                                          |
|--------------|------------------------------------------------------------------------------------|
| `auto`       | The device's own geometry: OpenRGB matrix zones (keyboards, matrix fans) and Razer grids at their real cell positions, QMK keys at the positions of the keyboard's `g_led_config`, Nanoleaf panels at their positions in your arrangement; anything else as `horizontal`. |
| `horizontal` | One row through the middle of the rectangle, left to right.                       |
| `vertical`   | One column through the middle of the rectangle, top to bottom.                    |
| `ring`       | Around the edge of the rectangle, **clockwise starting at the top-left corner**: along the top edge to the right, down the right edge, back along the bottom, up the left edge. LEDs are spaced evenly along the *physical* perimeter, taking the canvas aspect ratio into account, so a 16:9 rectangle gets more LEDs on its long edges. |
| `circle`     | Evenly on the ellipse inscribed in the rectangle (fans, round lamps), **clockwise starting at the top** (12 o'clock). `rotation` moves the first LED clockwise. |
| `custom`     | At the positions listed in `leds = [[x, y], …]`, in LED order, relative to the rectangle (`[0, 0]` its top-left, `[1, 1]` its bottom-right corner). LEDs beyond the list sample the centre of the rectangle. |

`reverse = true` inverts the LED order of any layout (a `ring` then runs counter-clockwise,
ending at the top-left corner).

`rotation` (degrees, −360 to 360) turns the LED positions clockwise around the centre of the
rectangle. The turn happens in physical units, so `rotation = 90` makes a horizontal strip
vertical even on a wide canvas; for `circle` it moves where the first LED sits instead. Points
rotated out of the canvas sample its nearest edge.

A `circle` is only round if its rectangle is square on the canvas. The canvas has the aspect
ratio of the sampled monitor with `source = "wallpaper"` or `"screen"` (16:9: use a `height` of
`width × 16 / 9`, for example `width = 0.1`, `height = 0.178`) and 2:1 with effects
(`height = width × 2`).

With `auto`, an OpenRGB controller that has a matrix zone is split into horizontal bands, one
per zone, from top to bottom (a matrix zone is as tall as its number of rows, any other zone one
row); its matrix LEDs sit at their cell centres. A device restricted to one `zone` uses that
zone's matrix, if it has one.

### Checking the layout

There is no graphical layout editor (as in SignalRGB): devices are placed with the numbers
above. To check the result, `tesserac fx devices --leds` draws where the running service put
every LED (after `auto` layouts, rotation and the canvas aspect ratio are applied), one letter
per device, the first LED of each device in lower case so the direction shows, `*` where
devices overlap:

```text
LED positions on the RGB canvas (x to the right, y down; lower case: the first LED of a device, *: LEDs of several devices)
+----------------------------------------------------------------+
|aAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA|
|A                                                              A|
|A                                                              A|
|A                                                              A|
|A                         bBBBBBBBBBBB                         A|
|A                         BBBBBBBBBBBB                         A|
|A                         BBBBBBBBBBBB                         A|
|A                         BBBBBBBBBBBB                         A|
|A                                                              A|
…
+----------------------------------------------------------------+
A  Backlight (wled): 120 LEDs, first at (0.000, 0.000), last at (0.000, 0.033)
B  Keyboard (razer): 132 LEDs, first at (0.409, 0.236), last at (0.591, 0.431)
-  Fan (openrgb): LED positions not known (connecting)
```

The drawing assumes a 16:9 canvas (64 × 18 characters). `tesserac fx devices --positions`
lists the exact canvas position of every LED (`leds: [[x, y], …]`, 0–1 from the top-left
corner) instead. Devices whose LED count is not known yet (still connecting) have no positions.

### Colour pipeline

For every LED, the canvas colour (sRGB, `0.0–1.0` per channel) goes through these steps, in
this order:

1. clamp each channel to `0.0–1.0` (invalid values become `0`),
2. multiply by `[rgb] brightness` × the device's `brightness`,
3. multiply each channel by the device's `white_point` channel / 255,
4. raise to the power `gamma`,
5. scale to `0–255` and round to the nearest integer.

### Connections and status

Each connection – one per OpenRGB server, WLED controller, Nanoleaf controller and Govee light,
one for the Razer Chroma SDK – runs in the background and reconnects automatically (after 1 s,
doubling up to 30 s). A slow or unreachable device never slows down rendering: only the newest
frame is ever waiting to be sent, and frames are sent at most `[rgb] fps` times per second
(Govee lights: at most ten colours per second). Colours that did not change are not sent again;
only WLED gets the last frame repeated every second as a keepalive while it shows colours, and
the Razer session a heartbeat every five seconds. While the LEDs are off and the black was sent,
the connections send nothing and do not wake up (except for the Razer heartbeat).

`tesserac fx devices` lists every configured device (and every automatically added OpenRGB
controller) with its state – `disabled`, `connecting`, `connected` or `failed` – its LED count
and the last error. A failed connection keeps retrying in the background.

Configuration changes are applied while running: devices whose connection settings (backend,
host, port, Nanoleaf token; for Razer the set of device types) did not change keep their
connection, and new placement, layout, brightness or calibration values take effect with the
next frame. Removed devices are turned off before their connection closes.

When the session locks, the displays sleep or the PC suspends (with `off_when_idle = true`), the
LEDs are set to black and stay black without further traffic: WLED gets black with the realtime
timeout 255 ("stay in realtime mode until the next packet", sent three times because UDP may
lose a packet), Nanoleaf panels and OpenRGB devices keep the black frame, Govee lights are
switched off (the command is sent three times as well, 0.1 s apart), and the Razer session
keeps showing black. Before the PC suspends, the service
waits up to 0.4 s until the black was sent.

When Tessera exits or RGB is disabled, every device is handed back: OpenRGB devices are set to
black, WLED strips get a final black frame and return to their own effect after one second, the
Razer session is ended (Synapse takes over again), Nanoleaf panels get the effect they showed
before Tessera took over (or black, if that was a solid colour or a temporary effect from the
app), and Govee lights are switched off. The Nanoleaf effect is remembered across reconnects
(a Wi-Fi drop, the PC waking up); an effect picked in the Nanoleaf app meanwhile replaces it.
Only after an unclean exit of `tessera-fx` (a crash, a forced restart) the effect from before is
unknown: the panels still show Tessera's stream when it starts again, and they are set to black
on the next exit.

## Reference

### `[rgb]`

| key                | type            | default    | description |
|--------------------|-----------------|------------|-------------|
| `enabled`          | bool            | `false`    | Master switch. When `false`, no network connection is opened at all. |
| `fps`              | integer 1–120   | `30`       | Upper bound of frames sent to each device per second. |
| `brightness`       | float 0.0–1.0   | `1.0`      | Global brightness, multiplied with each device's `brightness`. |
| `source`           | string          | `"effect"` | `effect`, `wallpaper`, `screen` or `off` (see [Sources](#sources)). |
| `effect`           | string          | `"rainbow"`| Effect package used when `source = "effect"`. |
| `effect_params`    | table           | `{}`       | Parameters passed to the effect. |
| `sample_monitor`   | integer         | `0`        | Monitor whose wallpaper (`source = "wallpaper"`) or picture (`source = "screen"`) is sampled. |
| `off_when_idle`    | bool            | `true`     | Turn the LEDs off while the session is locked, the displays sleep or the PC suspends. |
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
| `backend`      | string          | required     | `openrgb`, `wled`, `qmk`, `razer`, `nanoleaf` or `govee`. |
| `enabled`      | bool            | `true`       | Disabled devices open no connection and show as `disabled`. |
| `host`         | string          | –            | **wled**, **nanoleaf**, **govee** (required): IP address or host name of the controller or light. **openrgb**: another OpenRGB server than `[rgb.openrgb]`. |
| `port`         | integer         | –            | **wled**: realtime UDP port (default `21324`). **nanoleaf**: OpenAPI port (default `16021`). **govee**: LAN API port (default `4003`). **openrgb**: server port (default: `[rgb.openrgb] port`). |
| `token`        | string          | –            | **nanoleaf** (required): the auth token of the local API (see [Nanoleaf panels](#nanoleaf-panels)). Never shown in the status or the log. |
| `match`        | string          | `name`       | **openrgb**: part of the controller name to look for (case-insensitive). **qmk**: part of "manufacturer product" of the keyboard, or `vid:pid` in hex (`"feed:6060"`); without it the first keyboard with the module is used. |
| `layout_file`  | string          | –            | **qmk**: path of the keyboard's `keyboard.json` (or `info.json`) in your QMK sources. Gives the key positions of keyboards with SignalRGB's firmware module (see [A QMK keyboard](#a-qmk-keyboard)). |
| `zone`         | string          | –            | **openrgb**: use only this zone of the controller (case-insensitive; an exact name wins over a partial one). |
| `led_count`    | integer 1–10000 | –            | **wled**: number of LEDs. Read from the controller (`/json/info`) when omitted. **govee**: number of points (laid out by `layout`) whose average colour the light shows (default 1: the centre of the rectangle; at most 256 are used). |
| `razer_device` | string          | –            | **razer** (required): `keyboard`, `mouse`, `mousepad`, `headset`, `keypad` or `chromalink`. |
| `x`, `y`       | float −1.0–2.0  | `0.0`        | Top-left corner of the device on the canvas. |
| `width`        | float 0.0–4.0   | `1.0`        | Width on the canvas. |
| `height`       | float 0.0–4.0   | `0.1`        | Height on the canvas. |
| `layout`       | string          | `"auto"`     | `auto`, `horizontal`, `vertical`, `ring`, `circle` or `custom` (see [Layouts](#layouts)). |
| `leds`         | list of `[x, y]`| `[]`         | `layout = "custom"` (required there): LED positions relative to the rectangle, each coordinate −1.0–2.0. |
| `rotation`     | float −360–360  | `0`          | Clockwise rotation in degrees around the centre of the rectangle (for `circle`: where the first LED sits). |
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
* **Nanoleaf.** Each controller (`host` and `port`) can be used by one device. Every panel with
  LEDs is one LED (controllers, connectors and the Rhythm module are skipped); the panel list is
  read when connecting. Picking an effect in the Nanoleaf app while Tessera drives the panels
  ends Tessera's external control until it reconnects (for example after a restart of
  `tessera-fx`).
* **Govee.** Each light (`host` and `port`) can be used by one device. Enable *LAN Control*
  for the light in the Govee Home app (Settings of the device). A light shows one colour at a
  time, the average of its sample points; Tessera switches it on and sets its own brightness to
  100 % when it takes over, so dim it with `brightness`.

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

### A QMK keyboard

Tessera drives every LED of a QMK keyboard's RGB matrix directly over USB (raw HID), at the key
positions the firmware knows — no OpenRGB, no extra program. The keyboard needs Tessera's small
firmware module, [`firmware/qmk/tessera_rgb.c`](../firmware/qmk/tessera_rgb.c) and
[`tessera_rgb.h`](../firmware/qmk/tessera_rgb.h), built into its QMK firmware (QMK 0.19 or newer,
RGB Matrix):

1. Copy both files into your keymap folder.
2. In the keymap's `rules.mk`:

   ```make
   RAW_ENABLE = yes
   SRC += tessera_rgb.c
   ```

3. In `keymap.c`:

   ```c
   #include "tessera_rgb.h"

   // Without VIA:
   void raw_hid_receive(uint8_t *data, uint8_t length) {
       tessera_rgb_receive(data, length);
   }

   // With VIA (VIA_ENABLE = yes) use this instead; VIA keeps working:
   // bool via_command_kb(uint8_t *data, uint8_t length) {
   //     return tessera_rgb_receive(data, length);
   // }

   bool rgb_matrix_indicators_advanced_user(uint8_t led_min, uint8_t led_max) {
       tessera_rgb_render(led_min, led_max);
       return false;
   }
   ```

   If the keymap already has `raw_hid_receive`, `via_command_kb` or
   `rgb_matrix_indicators_advanced_user`, call the module from it (first, for the first two).

4. Build and flash as usual.

```toml
[[rgb.devices]]
name = "Keyboard"
backend = "qmk"
# match = "corne"      # or "feed:6060"; without it the first keyboard with the module is used
x = 0.15
y = 0.55
width = 0.7
height = 0.35
```

**Keyboards with SignalRGB's QMK module** work without new firmware: Tessera recognises the
module on its own (it tries its own module first, then SignalRGB's protocol 1.0.x). That module
does not tell where its LEDs are, so point `layout_file` at the keyboard's `keyboard.json` (or
`info.json`) in your QMK sources — its `rgb_matrix.layout` has the key positions. With QMK MSYS
the sources are usually in `%USERPROFILE%\qmk_firmware`:

```toml
[[rgb.devices]]
name = "Keyboard"
backend = "qmk"
layout_file = 'C:\Users\you\qmk_firmware\keyboards\vendor\board\keyboard.json'
x = 0.15
y = 0.55
width = 0.7
height = 0.35
```

Without `layout_file` the keys form a row. A file whose LED count differs from the keyboard's
is refused (it belongs to another keyboard). SignalRGB must not run at the same time. The
SignalRGB module has no timeout of its own: Tessera switches its mode off whenever it stops,
but after a crash of `tessera-fx` the keyboard keeps the last colours until it is unplugged or
Tessera runs again. Keyboards with more than 255 LEDs need Tessera's module.

While Tessera sends colours, the keyboard shows them instead of its own effect. When Tessera
stops (or crashes) the keyboard returns to its own effect, at the latest after 2.5 s without a
frame (`#define TESSERA_RGB_TIMEOUT 2500` in `config.h` changes that). The RGB matrix must be on:
if you switch it off on the keyboard, or `RGB_MATRIX_TIMEOUT` turns it off while you are away,
Tessera's colours are not shown either. Brightness and gamma are applied by Tessera
(`brightness`, `gamma` of the device); the keyboard's own brightness setting does not apply to
them. Unchanged keys are not resent; the whole frame is repeated once a second.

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

### Nanoleaf panels

The panels are driven through the controller's local API, which needs a token:

1. Hold the power button of the controller for 5–7 seconds until its LED starts flashing.
2. Within 30 seconds, request a token (PowerShell; use your controller's address):

   ```text
   Invoke-RestMethod -Method Post http://192.168.1.60:16021/api/v1/new
   ```

   The answer contains `auth_token`.

```toml
[[rgb.devices]]
name = "Shapes"
backend = "nanoleaf"
host = "192.168.1.60"
token = "pasteTheAuthTokenHere"
x = 0.6
y = 0.0
width = 0.4
height = 0.5           # layout = "auto": the panels as arranged on the wall
```

With `layout = "auto"` the arrangement from the Nanoleaf app is fitted into the rectangle
without distortion, so the panels show the part of the picture where they hang. `rotation`
turns it if the wall arrangement is rotated relative to the app.

### A Govee lamp

```toml
[[rgb.devices]]
name = "Floor lamp"
backend = "govee"
host = "192.168.1.70"
x = 0.0
y = 0.0
width = 0.3
height = 1.0
layout = "vertical"
led_count = 8          # average 8 points along the left edge into one colour
```

### Fans and free-form layouts

```toml
# A fan with 12 LEDs, round on a 16:9 canvas, first LED at 3 o'clock.
[[rgb.devices]]
name = "Front fan"
backend = "openrgb"
match = "fan 1"
x = 0.85
y = 0.1
width = 0.1
height = 0.178
layout = "circle"
rotation = 90

# A strip in an L shape: three LEDs up the left side, then three along the top.
[[rgb.devices]]
name = "Shelf"
backend = "wled"
host = "shelf.local"
led_count = 6
x = 0.0
y = 0.0
width = 0.3
height = 0.3
layout = "custom"
leds = [[0, 1], [0, 0.5], [0, 0], [0.33, 0], [0.67, 0], [1, 0]]
```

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
| `Nanoleaf … rejected the token – pair again …` | The token is wrong or was revoked (a factory reset does that): request a new one, see [Nanoleaf panels](#nanoleaf-panels). |
| `connection refused by …:16021 – is the Nanoleaf controller online?` / `no answer from …:16021 …` | Check the address (the Nanoleaf app shows it) and that the PC and the controller are in the same network. |
| `Nanoleaf devices need the token of the local API …` | Add `token` to the device. |

More tips:

* **Colours look wrong on one device.** Check `white_point`, `gamma` and that the device is in
  the right place (`layout`, `reverse`). OpenRGB devices without a *Direct* mode cannot show
  per-LED colours (a warning is logged).
* **A WLED device shows `connected` but stays dark.** UDP has no acknowledgements, so a WLED
  device counts as connected once packets are being sent. Check the address, that the
  controller is on and that *Receive UDP realtime* is enabled.
* **A Govee light shows `connected` but does not react.** The same applies: the LAN API never
  answers Tessera (its answers go to a fixed port that other Govee software may hold). Check
  that *LAN Control* is enabled for the light in the Govee Home app, the address, and that the
  light is a model with LAN API support.
* **A WLED strip stays black after Tessera was terminated while the LEDs were off** (for
  example killed in the Task Manager while the session was locked). While off, WLED is told to
  stay in realtime mode until the next packet (timeout 255). Start Tessera again, which takes
  the strip over and hands it back properly on exit, or power-cycle the controller.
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
  least every second while colours are shown, black with the timeout 255 (no timeout) while
  the LEDs are off, and a final black frame with a 1 s timeout on exit. The LED count is read
  from the JSON API (`GET /json/info`, port 80). Strips longer than 490 LEDs need a WLED
  release that supports DNRGB.
* **Razer Chroma SDK REST API** (Razer Synapse with Chroma Connect). Sessions are
  created with `POST http://localhost:54235/razer/chromasdk` (Razer's documented path; if it
  answers 404, `/razer/chromasdkapp` is tried), kept alive with a heartbeat every 5 s and
  deleted on exit. Effects: `CHROMA_CUSTOM` (keyboard, mousepad, headset, keypad, Chroma Link)
  and `CHROMA_CUSTOM2` (mouse). Only plain `http` on the local machine is used.
* **Nanoleaf OpenAPI**, external control version 2 (older firmware that only offers version 1
  is not supported). `GET /api/v1/{token}/panelLayout/layout` for
  the panels, `GET …/effects/select` to remember the current effect (unless it is
  `*ExtControl*`, Tessera's own stream after a reconnect), `PUT …/effects` with
  `"animType": "extControl", "extControlVersion": "v2"` to take over, then UDP frames to port
  60222 (per panel: id, R, G, B, W, transition time 100 ms). Unchanged frames are not sent; the
  panels keep the last frame. On exit the remembered effect is selected again.
* **Govee LAN API** (UDP port 4003): `turn`, `brightness` and `colorwc` commands, at most ten
  colours per second, only when the colour changes; `turn` (on and off, also on exit) is sent
  three times, 0.1 s apart, because a lost datagram is not noticed. Answers (sent by the light
  to port 4002) are not read.

The Nanoleaf and Govee backends were developed against the published API documentation and
tested against simulated devices; real hardware has not been tested yet. Please report
problems with the output of `tesserac fx devices` and the log
(`TESSERA_LOG=tessera_rgb=debug,info`).
