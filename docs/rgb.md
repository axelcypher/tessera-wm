# RGB devices

Tessera can drive the RGB lighting of your PC and room in sync with what is on screen, in the
spirit of SignalRGB: keyboards, mice, RAM, fans, LED strips and monitor backlights all show one
shared, animated picture. These backends are supported:

| backend    | covers                                                         | transport                   |
|------------|----------------------------------------------------------------|-----------------------------|
| `openrgb`  | everything [OpenRGB](https://openrgb.org) supports (hundreds of devices, among them many Corsair, Logitech, ASUS, MSI and Gigabyte products, RAM sticks and fan controllers) | OpenRGB SDK server (TCP)  |
| `wled`     | [WLED](https://kno.wled.ge) LED controllers                     | realtime UDP + JSON API     |
| `qmk`      | QMK keyboards with Tessera's firmware module (or SignalRGB's); every key individually, at its real position | raw HID (USB) |
| `roccat`   | Roccat Kone Aimo and Kone Aimo Remastered mice; every LED individually, at its place on the mouse | USB HID feature reports |
| `corsair-hydro` | Corsair Hydro Platinum, Pro XT and iCUE Elite RGB liquid coolers (pump head, and the fans of the Platinum models); the pump LED of the CoolIT-made H80i, H100i, H100i GT, H110i and H110i GT | USB HID |
| `hyperx-mic` | HyperX QuadCast S and DuoCast microphones (the upper and the lower zone), HyperX QuadCast 2 S (108 LEDs) | USB HID |
| `gigabyte-fusion2` | Gigabyte mainboards with an RGB Fusion 2 USB controller: the addressable D_LED headers (every LED individually) and the board's fixed lighting zones and 12 V headers (one colour each) | USB HID feature reports |
| `razer`    | Razer devices through Synapse's Chroma SDK                     | Chroma SDK REST API (HTTP)  |
| `nanoleaf` | Nanoleaf Light Panels, Canvas, Shapes, Elements and Lines; every panel is one LED | Nanoleaf OpenAPI (HTTP) + UDP streaming |
| `govee`    | Govee lights with *LAN Control*; one colour per light          | Govee LAN API (UDP)         |

Philips Hue (Entertainment API, DTLS) and the vendors' own SDKs (Corsair iCUE, Logitech G HUB)
are not supported directly; use OpenRGB for other Corsair and Logitech devices (the
Asetek-made Corsair coolers, the H110i GTX among them, are recognised but not supported: see [A
Corsair liquid cooler](#a-corsair-liquid-cooler)). Like in SignalRGB,
the devices are arranged on a canvas: in the settings app's **Device layout** (RGB page, see
[settings.md](settings.md#device-layout)) with the mouse, or with coordinates in `tessera.toml`;
`tesserac fx devices --leds` shows the result as a text drawing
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

These *canvas coordinates* cover one monitor. To light devices beside and below the monitors,
or devices on more than one monitor, place them on the desktop instead
([Placing devices on the desktop](#placing-devices-on-the-desktop)).

### Placing devices on the desktop

With `position` and `size` a device is placed in **desktop pixels**: the coordinates Windows
gives the monitors (Settings → System → Display arrangement), the same coordinates the window
manager and the wallpapers use. The origin is the top-left corner of the primary monitor; a
monitor left of or above it has negative coordinates, a monitor turned to portrait is simply a
tall rectangle, and every monitor counts in its own physical pixels whatever its scaling. A
device can lie on a monitor, beside it (a microphone) or below it (the keyboard, the mouse):

```text
                                                             ┌──────────┐
               ┌─────────────────────────────────────────────┤monitor 2 │
┌──────────────┤  monitor 1 (primary): (0, 0)                │(portrait)│
│ monitor 0    │                                             │          │
│ (-1920, 300) │   ● ● ● ● ● ● ●   strip   ● ● ● ● ● ● ●     │          │
└──────────────┴─────────────────────────────────────────────┤          │
 ┌─┐          ┌──── keyboard ─────┐  ┌mouse┐                 │          │
 │●│          │ ● ● ● ● ● ● ● ● ● │  │ ● ● │                 └──────────┘
 └─┘          └───────────────────┘  └─────┘
 mic
```

```toml
[[rgb.devices]]
name = "Keyboard"
backend = "qmk"
position = [300, 1520]     # top-left corner, desktop pixels
size = [1700, 560]         # width, height in desktop pixels
rotation = -4              # turned slightly anticlockwise
```

The canvas then covers the desktop (`tesserac fx status` shows it under `rgb.frame`):

* **Effects** cover the monitors and all devices. An effect is a picture of its own, so a wave
  that leaves the monitors simply continues across the keyboard and the microphone.
* **Wallpaper and screen**: there is only a picture where there is a monitor. A device beside or
  below the monitors takes the colour of the **nearest point of the nearest monitor**, like an
  ambient light, and never the colour of an empty corner between monitors of different sizes.
  With a wallpaper that spans all monitors (`[wallpaper] span = true`) the whole span is
  sampled, so every device follows the monitor it is next to and an effect that runs across the
  monitors runs across the devices. With one wallpaper per monitor (and with `source =
  "screen"`), only `sample_monitor` is sampled: devices next to other monitors take the colour
  of its nearest edge. The same holds for the desktop canvas (`span = "desktop"`): every
  monitor renders its own part of it, and the canvas samples the part of `sample_monitor`.

As soon as one device has a `position`, devices with canvas coordinates (`x`, `y`, `width`,
`height`) are placed on `sample_monitor` (with an effect as well: then they are no longer on the
2:1 effect canvas but on that monitor). Without any `position` nothing changes.

The device positions are not tied to a monitor: if you rearrange the monitors in Windows or make
another monitor the primary one, the desktop coordinates of the monitors change, and the devices
need to be moved too. The device layout of the settings app shows the monitors where they are
now (it takes them from the running FX service, which follows every change, also while the
settings are open), so the devices can be moved to them there.

All LED positions are computed when the configuration, a device's LED count or the monitors
change, never per frame.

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
| `auto`       | The device's own geometry: OpenRGB matrix zones (keyboards, matrix fans) and Razer grids at their real cell positions, QMK keys at the positions of the keyboard's `g_led_config`, the LEDs of a Roccat mouse or a Corsair cooler where they sit on the device, the zones of a HyperX microphone (the upper one above the lower one; the QuadCast 2 S's LEDs as a 12 × 9 grid), Nanoleaf panels at their positions in your arrangement; anything else as `horizontal`. |
| `horizontal` | One row through the middle of the rectangle, left to right.                       |
| `vertical`   | One column through the middle of the rectangle, top to bottom.                    |
| `ring`       | Around the edge of the rectangle, **clockwise starting at the top-left corner**: along the top edge to the right, down the right edge, back along the bottom, up the left edge. `start_corner` (`top-left`, `top-right`, `bottom-right` or `bottom-left`) moves the first LED to another corner; the LEDs still run clockwise from there. LEDs are spaced evenly along the *physical* perimeter, taking the canvas aspect ratio into account, so a 16:9 rectangle gets more LEDs on its long edges. |
| `circle`     | Evenly on the ellipse inscribed in the rectangle (fans, round lamps), **clockwise starting at the top** (12 o'clock). `rotation` moves the first LED clockwise. |
| `custom`     | At the positions listed in `leds = [[x, y], …]`, in LED order, relative to the rectangle (`[0, 0]` its top-left, `[1, 1]` its bottom-right corner). LEDs beyond the list sample the centre of the rectangle. |
| `matrix`     | Rows of `columns` LEDs, row by row from the top-left corner (an LED matrix panel; without `columns` about square). |
| `point`      | Every LED at the centre of the rectangle: one colour (a lamp, a single LED). |

`reverse = true` inverts the LED order of any layout (a `ring` then runs counter-clockwise,
starting and ending at its start corner). `flip_x = true` mirrors the LED positions left to
right inside the rectangle, `flip_y = true` top to bottom (a device seen from behind, a strip
mounted upside down); mirroring happens before the rotation and takes the start corner along (a
`ring` from `top-right` with `flip_x` starts at the top-left and runs counter-clockwise).

`rotation` (degrees, −360 to 360) turns the LED positions clockwise around the centre of the
rectangle. The turn happens in physical units, so `rotation = 90` makes a horizontal strip
vertical even on a wide canvas; for `circle` it moves where the first LED sits instead. Points
rotated out of the canvas sample its nearest edge. A device placed on the desktop (`position`)
turns as a whole, also a `circle`.

A `circle` is only round if its rectangle is square on the canvas. The canvas has the aspect
ratio of the sampled monitor with `source = "wallpaper"` or `"screen"` (16:9: use a `height` of
`width × 16 / 9`, for example `width = 0.1`, `height = 0.178`) and 2:1 with effects
(`height = width × 2`).

With `auto`, an OpenRGB controller that has a matrix zone is split into horizontal bands, one
per zone, from top to bottom (a matrix zone is as tall as its number of rows, any other zone one
row); its matrix LEDs sit at their cell centres. A device restricted to one `zone` uses that
zone's matrix, if it has one.

### Checking the layout

The settings app's **Device layout** (RGB page) shows the monitors and every device with its
LEDs, in the colours the running service gives them ([settings.md](settings.md#device-layout)).
On the command line, `tesserac fx devices --leds` draws where the running service samples every
LED on the canvas (after `auto` layouts, rotation, the canvas aspect ratio and, for devices on
the desktop, the nearest monitor are applied), one letter per device, the first LED of each
device in lower case so the direction shows, `*` where devices overlap:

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

Each connection – one per OpenRGB server, WLED controller, Nanoleaf controller, Govee light and
USB device (QMK keyboard, Roccat mouse, Corsair cooler, HyperX microphone, Gigabyte Fusion 2
controller with all its zones), one for the Razer Chroma SDK – runs in the background and
reconnects automatically (after 1 s, doubling up to 30 s). A slow or unreachable device never
slows down rendering: only the newest frame is ever waiting to be sent, and frames are sent at
most `[rgb] fps` times per second (Govee lights and CoolIT-made Corsair coolers: at most ten
colours per second; HyperX microphones: at most one frame every 30 ms; Gigabyte Fusion 2
controllers: at most 30 updates per second). Colours that did not change are not sent again;
only WLED, QMK keyboards with Tessera's module, Roccat mice and the HyperX QuadCast 2 S get the
last frame repeated a second after the last report as a keepalive while they show colours (also
while the same frame keeps coming), the HyperX QuadCast S and DuoCast every 40 ms (without
reports they soon return to their own lighting), Gigabyte Fusion 2 controllers get everything
sent again every two seconds while frames come (see [A Gigabyte
mainboard](#a-gigabyte-mainboard-rgb-fusion-2)), and the Razer session a heartbeat every five
seconds. While the LEDs are
off and the black was sent, the connections send nothing and do not wake up (except for the
Razer heartbeat and the black frame repeated for QMK keyboards with Tessera's module, Roccat
mice and HyperX microphones, which would otherwise return to their own effect).

`tesserac fx devices` lists every configured device (and every automatically added OpenRGB
controller) with its state – `disabled`, `connecting`, `connected` or `failed` – its LED count
and the last error. A failed connection keeps retrying in the background. See [Device
status](#device-status) for what the status tells and where it is shown.

Configuration changes are applied while running: devices whose connection settings (backend,
host, port, Nanoleaf token; for Razer the set of device types) did not change keep their
connection, and new placement, layout, brightness or calibration values take effect with the
next frame. Removed devices are turned off before their connection closes.

When the session locks, the displays sleep or the PC suspends (with `off_when_idle = true`), the
LEDs are set to black and stay black with little or no further traffic: WLED gets black with the
realtime timeout 255 ("stay in realtime mode until the next packet", sent three times because
UDP may lose a packet), Nanoleaf panels, OpenRGB devices, Corsair coolers, Gigabyte mainboards
and QMK keyboards with SignalRGB's module keep the black frame, QMK keyboards with Tessera's
module, Roccat mice and the HyperX QuadCast 2 S get it repeated once a second, the HyperX
QuadCast S and DuoCast every 40 ms, Govee lights are switched off (the command is sent three
times as well, 0.1 s apart), and the Razer session keeps showing black. Before the PC suspends,
the service waits up to 0.4 s until the black was sent.

When the PC wakes up from standby, USB devices may have been reset meanwhile (a Gigabyte Fusion
2 controller then shows its own blue, a Roccat mouse its own effect). Tessera opens every USB
device it drives (QMK keyboards, Roccat mice, Corsair coolers, HyperX microphones, Gigabyte
Fusion 2 controllers) anew, sets it up as after a reconnect and sends the last frame again (or
black, while the LEDs are off), also when the picture does not change. The devices are not
handed back in between.

When Tessera exits or RGB is disabled, every device is handed back: OpenRGB devices are set to
black, WLED strips get a final black frame and return to their own effect after one second, the
Razer session is ended (Synapse takes over again), QMK keyboards, Roccat mice and HyperX
microphones return to their own effect, Hydro Platinum coolers are set to black, CoolIT-made
coolers get back the LED mode and colours they had before Tessera took over, the D_LED headers
of Gigabyte mainboards return to their own effect while the board's fixed zones Tessera drove go
dark, Nanoleaf panels get the effect they showed before Tessera took over (or black, if that
was a solid colour or a temporary effect from the app), and Govee lights are switched off. The
Nanoleaf effect is remembered across reconnects (a Wi-Fi drop, the PC waking up); an effect
picked in the Nanoleaf app meanwhile replaces it.
Only after an unclean exit of `tessera-fx` (a crash, a forced restart) the effect from before is
unknown: the panels still show Tessera's stream when it starts again, and they are set to black
on the next exit.

### Device status

Every device has a status that tells whether it works and, if not, why – and whether the cause
lies in the network or the device, in another program, in the configuration or in Tessera. The
settings app shows it on the RGB page: under each device on the *Lighting* tab a coloured dot with
the status in a few words (click it for the details: the error, what to check, since when, the
last frame, failed attempts and the next one) and **Retry now** while the device has a problem;
on the *Device layout* tab the dot in the device list (the tooltip has the details) and, for a
device with a problem, a dot next to its name on the canvas. `tesserac fx rgb-status` prints the
same, `tesserac fx rgb-retry [DEVICE]` tries again at once.

| dot | status | meaning |
|-----|--------|---------|
| green | Connected | Tessera drives the device. |
| yellow | Not answering | Connected, but the device does not answer the reachability check (WLED): Tessera keeps sending, the frames are probably lost on the network or the device is off. |
| yellow | Not receiving | The WLED controller answers, but does not show Tessera's frames: *Receive UDP realtime* is off, another port, realtime is overridden in WLED, or a firewall drops outgoing UDP. |
| yellow | In use | The WLED controller shows the realtime data of another address (another program or device sends to it). |
| yellow | Reconnecting | The device worked and failed less than a minute ago; Tessera is connecting again. |
| grey ring | Connecting | The first attempt is under way. |
| red | Unreachable | No answer on the network (a timeout, the host or network unreachable): the device is off, out of Wi-Fi range or has a new address. |
| red | Name not resolved | The host name does not resolve (DNS). |
| red | Connection refused | The host answers but refuses the connection: the service (the OpenRGB SDK server, WLED's web server) does not run, or listens on another port. |
| red | Not found | No matching USB device is connected (unplugged, or the `match` does not fit). |
| red | In use | The USB device is there, but another program holds it (iCUE, SignalRGB, Swarm, NGENUITY, OpenRGB) or access is denied. |
| red | Not responding | The device is connected but stopped replying (another program may be talking to it). |
| red | Protocol error | The device answered something Tessera does not understand (firmware, version). |
| red | Configuration problem | The configuration does not fit the device (no such controller or zone, a missing host). |
| red | Tessera error | Tessera itself failed: please report it with the log. |
| – | Disabled / Left out | `enabled = false`, or an OpenRGB controller left out because a native backend drives the device. |

The status comes from what the connections do anyway, with one exception: UDP gives no answer,
so a connected **WLED** controller is asked for `GET /json/info` now and then – 4 s after the
connection starts, then every 30 s; while it does not answer every 5 s, doubling up to 60 s; not
while the LEDs are off. The check runs on its own thread and never delays a frame. Its answer
also tells whether the controller shows Tessera's frames (`live`) and from which address
(`lip`); "Not receiving" and "In use" are reported only when two checks in a row agree and
Tessera has been sending for at least 3 s. The LED count a WLED controller reported is kept
across reconnects, so a controller on a weak Wi-Fi link has to answer HTTP only once (with
`led_count` set, never); its HTTP requests wait up to 3 s.

A connection that fails again within 10 s of opening (a flapping one) continues the row of
failed attempts: the attempts add up and "since" keeps the time the row began, so after a minute
it shows the problem instead of "Reconnecting". A WLED warning is not shown while the LEDs are
off (nothing is sent or checked then); when they come back on, and after a reconnect, the last
verdict holds until the next check.

**Retry now** ends the wait of a failed connection (the next attempt follows at once and the
wait starts over at 1 s); a working connection is opened anew (USB devices are set up again, a
WLED controller is checked again). Devices without a connection (disabled, or left out for their
configuration) have nothing to retry.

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
| `auto_add` | bool    | `true`        | Add every controller of this server that no `[[rgb.devices]]` entry uses, stacked in equal, non-overlapping full-width rows covering the canvas (in the server's order). Controllers of devices that a native backend drives are never added (see [Native drivers next to OpenRGB](#native-drivers-next-to-openrgb-and-signalrgb)). |

The connection is only opened when it is needed: with `auto_add = true` or when at least one
enabled `openrgb` device uses it.

### `[[rgb.devices]]`

One table per device. Keys that only apply to some backends are marked.

| key            | type            | default      | description |
|----------------|-----------------|--------------|-------------|
| `name`         | string          | required     | Display name. For OpenRGB it is also the default `match`. |
| `backend`      | string          | required     | `openrgb`, `wled`, `qmk`, `roccat`, `corsair-hydro`, `hyperx-mic`, `gigabyte-fusion2`, `razer`, `nanoleaf` or `govee`. |
| `enabled`      | bool            | `true`       | Disabled devices open no connection and show as `disabled`. |
| `host`         | string          | –            | **wled**, **nanoleaf**, **govee** (required): IP address or host name of the controller or light. **openrgb**: another OpenRGB server than `[rgb.openrgb]`. |
| `port`         | integer         | –            | **wled**: realtime UDP port (default `21324`). **nanoleaf**: OpenAPI port (default `16021`). **govee**: LAN API port (default `4003`). **openrgb**: server port (default: `[rgb.openrgb] port`). |
| `token`        | string          | –            | **nanoleaf** (required): the auth token of the local API (see [Nanoleaf panels](#nanoleaf-panels)). Never shown in the status or the log. |
| `match`        | string          | `name`       | **openrgb**: part of the controller name to look for (case-insensitive). **qmk**: part of "manufacturer product" of the keyboard, or `vid:pid` in hex (`"feed:6060"`); without it the first keyboard with the module is used. **roccat**, **corsair-hydro**, **hyperx-mic**, **gigabyte-fusion2**: the same, to pick one of several mice, coolers, microphones or controllers (without it the first one found is used). |
| `layout_file`  | string          | –            | **qmk**: path of the keyboard's `keyboard.json` (or `info.json`) in your QMK sources. Gives the key positions of keyboards with SignalRGB's firmware module (see [A QMK keyboard](#a-qmk-keyboard)). |
| `zone`         | string          | –            | **openrgb**: use only this zone of the controller (case-insensitive; an exact name wins over a partial one). **gigabyte-fusion2**: the zone this device drives, `D_LED1`–`D_LED4` or `LED1`–`LED8`; without it the board's fixed zones (see [A Gigabyte mainboard](#a-gigabyte-mainboard-rgb-fusion-2)). **wled**: one segment of the controller, by its name (case-insensitive) or else its number (`1`, or `Segment 1` as WLED shows an unnamed segment); its LEDs are read from the controller (see [A WLED strip in zones](#a-wled-strip-in-zones)). |
| `led_count`    | integer 1–10000 | –            | **wled**: number of LEDs of the whole strip. Read from the controller (`/json/info`) when omitted; not used with `zone`. **govee**: number of points (laid out by `layout`) whose average colour the light shows (default 1: the centre of the rectangle; at most 256 are used). **gigabyte-fusion2** D_LED zones: the number of LEDs on the strip (at most 1024; 256 on the 5711 and 8950). |
| `razer_device` | string          | –            | **razer** (required): `keyboard`, `mouse`, `mousepad`, `headset`, `keypad` or `chromalink`. |
| `x`, `y`       | float −1.0–2.0  | `0.0`        | Top-left corner of the device on the canvas. Not used with `position`. |
| `width`        | float 0.0–4.0   | `1.0`        | Width on the canvas. Not used with `position`. |
| `height`       | float 0.0–4.0   | `0.1`        | Height on the canvas. Not used with `position`. |
| `position`     | `[x, y]`, ±100000 | –          | Places the device on the desktop: the top-left corner of its rectangle in desktop pixels, before the rotation (see [Placing devices on the desktop](#placing-devices-on-the-desktop)). Needs `size`. |
| `size`         | `[width, height]`, 1–100000 | – | With `position`: the size of the rectangle in desktop pixels. |
| `layout`       | string          | `"auto"`     | `auto`, `horizontal`, `vertical`, `ring`, `circle`, `custom`, `matrix` or `point` (see [Layouts](#layouts)). |
| `columns`      | integer 1–10000 | –            | `layout = "matrix"`: LEDs per row (default: about square). |
| `start_corner` | string          | `"top-left"` | `layout = "ring"`: the corner of the rectangle where the first LED sits, `top-left`, `top-right`, `bottom-right` or `bottom-left`; the LEDs run clockwise from it (with `reverse` counter-clockwise). |
| `leds`         | list of `[x, y]`| `[]`         | `layout = "custom"` (required there): LED positions relative to the rectangle, each coordinate −1.0–2.0. |
| `rotation`     | float −360–360  | `0`          | Clockwise rotation in degrees around the centre of the rectangle (for `circle` on the canvas: where the first LED sits; with `position` the whole device turns). |
| `reverse`      | bool            | `false`      | Invert the LED order. |
| `flip_x`, `flip_y` | bool        | `false`      | Mirror the LED positions left to right (`flip_x`) or top to bottom (`flip_y`) inside the rectangle, before the rotation. |
| `brightness`   | float 0.0–1.0   | `1.0`        | Device brightness, multiplied with `[rgb] brightness`. |
| `gamma`        | float 0.1–5.0   | `1.0`        | Gamma exponent applied after brightness and white point. |
| `white_point`  | colour          | `"#ffffff"`  | What pure white is scaled to, per channel (`"#ffd0a0"` warms the device up). |

The keys each backend reads besides `name`, `backend`, `enabled`, the placement, the LED layout
and the calibration; `tesserac check` warns about the others, and the settings app shows only
these:

| backend            | keys |
|--------------------|------|
| `openrgb`          | `host`, `port`, `match`, `zone` |
| `wled`             | `host`, `port`, `zone`, `led_count` |
| `razer`            | `razer_device` |
| `nanoleaf`         | `host`, `port`, `token` |
| `govee`            | `host`, `port`, `led_count` |
| `qmk`              | `match`, `layout_file` |
| `roccat`           | `match` |
| `corsair-hydro`    | `match` |
| `hyperx-mic`       | `match` |
| `gigabyte-fusion2` | `match`, `zone`, `led_count` |

A `gigabyte-fusion2` device uses `led_count` only with a `D_LED` zone (an LED strip header): the
fixed zones `LED1`–`LED8`, and a device without `zone` (the board's fixed zones), have one colour
each. A `wled` device with a `zone` takes its LEDs from the segment, not from `led_count`.
`tesserac check` warns about it there, and the settings app does not show it.

Rules per backend:

* **OpenRGB.** A device binds to the first controller, in the server's order, whose name
  contains `match` and that no earlier device uses. Two devices with the same `match` therefore
  bind to two identical controllers (two RAM sticks, for example), and devices with different
  `zone`s can share one controller. Identical controllers that are added automatically are
  listed as "Name", "Name #2", "Name #3" … by their place in the server's order; `match =
  "Name #2"` binds exactly the second controller called "Name" (unless a controller's name
  contains the whole text), and such devices are bound before the others, so the order of the
  devices in the file does not matter. The settings app's device layout writes this `match`
  when "… #2" is placed. The number follows the server's order (for RAM sticks the order of
  their SMBus addresses); if a stick is no longer detected, the numbers of the ones after it
  shift. Earlier versions of the device layout wrote `name = "G.Skill Trident Z Neo #2"` with
  `match = "G.Skill Trident Z Neo"` instead: that plain `match` binds the first free stick, so
  such a device may drive the wrong one, and the stick it was meant for is listed as "G.Skill
  Trident Z Neo #2" a second time. `tesserac check`, the settings app and the log of the FX
  service warn about such a device; set its `match` to its name to bind the second stick:
  `match = "G.Skill Trident Z Neo #2"`. Devices with a `zone` are not warned about: "Desk Strip
  #1" and "Desk Strip #2" with `match = "Desk Strip"` and a zone each split one controller and
  stay as they are. A device with a `zone` only ever updates that zone; the
  controller's other zones keep what OpenRGB shows there. Each driven controller is switched to
  its *Direct* mode once after connecting. When the controller list changes (a device is
  plugged in, or OpenRGB rescans), the devices are matched again without reconnecting. Every
  device (one controller, or one zone of it) is placed on its own, also on the desktop: the
  graphics card's zones, each RAM stick, a fan header.
* **WLED.** A controller (`host` and `port`) is driven by one device as a whole, or split into
  zones: several devices with the same `host` and a `zone` each, one per segment of the
  controller (see [A WLED strip in zones](#a-wled-strip-in-zones)). Every device of a split
  controller needs a zone, and no two may name the same segment or overlapping ones. A
  controller is known by its `host` as written: the same controller under its name and its
  address would be two, both sending the whole strip. Enable *Sync interfaces → Realtime →
  Receive UDP realtime* in WLED (it is on by default).
* **Razer.** All Razer devices share one Chroma SDK session; each `razer_device` type can be
  configured once. The LED grids are fixed by the Chroma SDK: keyboard 6 × 22, mouse 9 × 7,
  keypad 4 × 5, mousepad 15, headset 5, Chroma Link 5.
* **Nanoleaf.** Each controller (`host` and `port`) can be used by one device. Every panel with
  LEDs is one LED (controllers, connectors and the Rhythm module are skipped); the panel list is
  read when connecting. Picking an effect in the Nanoleaf app while Tessera drives the panels
  ends Tessera's external control until it reconnects (for example after a restart of
  `tessera-fx`).
* **QMK, Roccat, Corsair Hydro, HyperX microphones.** USB devices, found by their vendor and
  product id (and, for QMK and the microphones, the HID interface); each can be used by one
  device. `host`, `port` and `led_count` do not apply: the LED count and positions come from the device. These backends work on
  Windows only. A physical device is driven by one configured device at a time: a device without
  `match` leaves the devices alone that another device of its backend selects with `match` and
  takes the next one found, and a device that is already driven is reported (`… is already
  driven by device '…'`) instead of being opened twice.
* **Gigabyte Fusion 2.** A USB device as above, but one device per zone of the board: all
  devices with the same `match` (or none) share one connection to one controller, each with its
  own `zone` (`D_LED1`–`D_LED4` with `led_count`, or `LED1`–`LED8`); one device without `zone`
  takes the fixed zones no other device names. A zone can be used by one device. Changing a
  `zone` or `led_count` reconnects (the controller is handed back and taken over again).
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

### Native drivers next to OpenRGB and SignalRGB

Tessera drives QMK keyboards, Roccat mice, Corsair coolers, HyperX microphones and Gigabyte
Fusion 2 mainboards itself, over USB; RAM and most graphics cards it can only drive through
OpenRGB. Both work at the same time, but **only one program may talk to each device**: two
programs streaming colours to one device make it flicker between them, and some devices are
set up again by the other program (OpenRGB resets a Fusion 2 controller whenever it starts or
rescans, and keeps sending a HyperX QuadCast S its own colours every 50 ms, even when no client
uses it). So in OpenRGB, turn off the detection of the devices Tessera drives itself and keep
the ones it drives through OpenRGB:

1. In OpenRGB open **Settings → Supported Devices**.
2. Untick the devices that a native backend of Tessera drives, for example "HyperX Quadcast S"
   (`hyperx-mic`), "Gigabyte RGB Fusion 2 USB" (`gigabyte-fusion2`), "Roccat Kone Aimo" and
   "Roccat Kone Aimo 16K" (`roccat`), the "Corsair Hydro …" entry of your cooler, such as
   "Corsair Hydro H115i Platinum" (`corsair-hydro`), and a QMK keyboard's "QMK OpenRGB" entry
   (`qmk`). Leave the RAM (for example "G.Skill Trident Z Neo") and the graphics card (for
   example "Gigabyte RTX2070S Gaming OC") ticked.
3. Save, then **Rescan Devices** (or restart OpenRGB). OpenRGB lets go of the unticked devices
   only then.

Tessera checks this when it connects to an OpenRGB server on the same PC: a controller whose
location names the USB ids of a device a native backend drives (or, for a HID device without
ids, whose name fits) is not added by `auto_add`. It is listed in `tesserac fx devices` as
`disabled` with a warning, which is also logged: "OpenRGB still drives this device, which
'Microphone' drives natively …". As long as that entry is there, OpenRGB still holds the
device; untick it as above. A configured `openrgb` device can still use such a controller on
purpose.

How a device is recognised:

* **`match = "vid:pid"`**: exactly that USB device.
* **No `match`**: any device of the backend's models (every HyperX microphone, every Fusion 2
  controller, …); for `qmk` any keyboard with a QMK raw HID interface (usage page `ff60`), since
  the backend takes the first one.
* **A text `match`** (`"duocast"`, `"gmmk"`): Tessera lists the HID interfaces of the USB ids
  OpenRGB names (on this PC, read-only: their manufacturer and product name) and leaves out only
  the devices whose name contains the text, as the backend picks its device; for `qmk` it must
  also have the raw HID interface. If they cannot be listed, a QMK keyboard counts when
  OpenRGB's name for it contains the text, and for the other backends every device of their
  models counts (the safe side). A `vid:pid` `match` is the most precise.

"The same PC" means: `localhost`, a loopback address (`127.x.x.x`, `::1` in any form), this
PC's name (also with a domain, `mypc.fritz.box`) or one of the addresses of its own network
interfaces. Tessera asks Windows for these; it resolves no names and sends nothing. A server
given by another name that only DNS knows counts as remote: then nothing is left out.

**SignalRGB** drives the same devices itself (HyperX microphones, Gigabyte mainboards, Corsair
coolers, Roccat mice, QMK keyboards with its firmware module). Quit it before Tessera drives
them – also its icon in the notification area; it starts with Windows unless that is turned off
in its settings – or switch these devices off in SignalRGB's device list. The same holds for the
makers' own programs (NGENUITY, RGB Fusion 2.0 / Gigabyte Control Center, iCUE, Roccat Swarm).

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
led_count = 120        # optional: read from the controller when omitted (set it for a weak Wi-Fi link)
x = 0.0
y = 0.0
width = 1.0
height = 1.0
layout = "ring"
```

If the strip starts at another corner, set `start_corner` (`"top-right"`, `"bottom-right"` or
`"bottom-left"`); if it runs counter-clockwise, add `reverse = true`.

### A WLED strip in zones

One strip that runs around two panels, a pegboard above a desk for example: first around the
lower panel, then up and around the upper one. In WLED the strip is split into two segments,
*Zone 1* for the LEDs of the lower panel and *Zone 2* for the upper one. Each becomes a device
of its own with a `zone`, and each is placed where its panel hangs, here on the desktop beside
the monitor. Tessera reads where the segments start and stop from the controller
(`GET /json/si`), so the configuration needs no LED numbers, and it follows when the segments
are changed in WLED.

```toml
# The lower panel: the strip starts at its top-right corner and runs clockwise
# (down the right edge, left along the bottom, up, right along the top).
[[rgb.devices]]
name = "Pegboard bottom"
backend = "wled"
host = "pegboard.example.internal"
zone = "Zone 1"            # the segment's name, or its number: "0"
position = [-1500, 700]
size = [760, 560]
layout = "ring"
start_corner = "top-right"

# The upper panel: the strip comes up on the right and starts at the bottom-right corner,
# again clockwise (left along the bottom, up, right along the top, down the right edge).
[[rgb.devices]]
name = "Pegboard top"
backend = "wled"
host = "pegboard.example.internal"
zone = "Zone 2"
position = [-1500, 100]
size = [760, 560]
layout = "ring"
start_corner = "bottom-right"
```

A zone names a segment by its name (case-insensitive) or by its number; a name wins over a
number, and `Segment 1`, as WLED shows a segment without a name, means number 1. In the
settings app's device layout, **Duplicate for another zone** (⋯ menu) copies a WLED device for
the next segment. LEDs that lie in no zone (a piece of strip between the panels) stay dark. If
the controller loses every zone at runtime (the segments renamed or deleted, or a preset with
other segments loaded), Tessera hands the strip back to WLED's own effects and takes it again
as soon as a zone is found; "all off" still darkens it. A strip whose zones are all missing
from the start is left to WLED, also during "all off".

The realtime packets address the strip's LEDs directly, so WLED's own options of a segment
(reverse, mirror, grouping, spacing) do not apply to them; set the direction in Tessera instead.
That holds with WLED's default settings. Zones do not fit with:

* *Sync interfaces → Realtime → Use main segment only*: WLED then puts the realtime data into its
  main segment and keeps its effects on the others. Leave it off.
* an LED map (`ledmap.json`) together with *Respect LED maps* in the realtime settings: the
  segments then name mapped LEDs, not positions on the strip.
* a 2D setup (*2D Configuration*, an LED matrix): its segments are areas. Tessera refuses zones
  there; drive such a controller without one.

### A QMK keyboard

Tessera drives every LED of a QMK keyboard's RGB matrix directly over USB (raw HID), at the key
positions the firmware knows — no OpenRGB, no extra program. The keyboard needs Tessera's small
firmware module, [`firmware/qmk/tessera_rgb.c`](../firmware/qmk/tessera_rgb.c) and
[`tessera_rgb.h`](../firmware/qmk/tessera_rgb.h), built into its QMK firmware (QMK 0.19 or newer,
RGB Matrix). Both files come with every release: in the folder `firmware\qmk` of the zip, and
in `C:\Program Files\Tessera\firmware\qmk` with the installer.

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
them. Tessera's module scales the colours to the keyboard's `RGB_MATRIX_MAXIMUM_BRIGHTNESS`, the
limit many keyboards set in their firmware so that all LEDs at full white stay within the USB
power budget; SignalRGB's module ignores it, so keep `brightness` low on such a keyboard with
that module. Unchanged keys are not resent; the whole frame is repeated a second after the last
report, also while the same frame keeps coming (a still screen, a paused or static source), so
the module's timeout never runs out while Tessera runs. SignalRGB's module has no timeout and
gets no repeats.

### A Roccat Kone Aimo mouse

Tessera drives the Roccat Kone Aimo (`1e7d:2e27`) and the Kone Aimo Remastered (`1e7d:2e2c`)
directly over USB – no Roccat Swarm, no OpenRGB. Each of its eleven LEDs sits where it is on the
mouse (75 × 130 mm, seen from above with the buttons at the top, fitted into the rectangle
without distortion), so `layout = "auto"` shows gradients and moving effects across the mouse
the right way round:

| LED  | where                                  |
|------|----------------------------------------|
| 0    | scroll wheel                           |
| 1–4  | left side strip, front to back         |
| 5–8  | right side strip, front to back        |
| 9    | lower left, at the back                |
| 10   | lower right, at the back               |

```toml
[[rgb.devices]]
name = "Mouse"
backend = "roccat"
# match = "1e7d:2e2c"   # one of several mice; without it the first Kone Aimo found is used
x = 0.85
y = 0.7
width = 0.08
height = 0.25
```

When Tessera connects, it switches the mouse to host control of its LEDs; while nothing
changes it repeats the frame once a second. Like Roccat's software (and OpenRGB) it reads the
mouse's status report before taking control and after every colour report; the answer goes to
the debug log only, and a mouse that does not answer it is driven all the same. When Tessera
stops (or a report fails) the mouse gets its own effect back – the one stored on the mouse.
After a crash of `tessera-fx` nothing hands the LEDs back: the mouse probably keeps the last
colours until it is unplugged or Tessera runs again. Close Roccat Swarm (Turtle Beach Swarm II)
and SignalRGB first, and turn off the mouse in OpenRGB if it runs for other devices: only one
program can drive the LEDs (see [Native drivers next to
OpenRGB](#native-drivers-next-to-openrgb-and-signalrgb)).

**Needs hardware verification.** The backend follows the public protocol knowledge (OpenRGB's
Roccat controllers) and was tested against simulated mice only. Not verified yet:

* the report that hands the LEDs back (`0E 06 01 00 00 FF`, as Roccat's Burst mice use it;
  OpenRGB never hands a Kone Aimo back) – if the mouse stays on Tessera's last colours after
  Tessera stopped, unplug it once;
* the order of the LEDs within the side strips (front to back) and their exact positions –
  `reverse` or `layout = "custom"` fix a wrong order;
* whether the mouse needs the keepalive, or drops host control after a while on its own;
* the status report (feature report `04`, `04 s 00` with `s = 1` ready and `3` busy, as Roccat's
  mice use it): whether the Kone Aimo has it, and whether quick colour changes need to wait for
  "ready" (Tessera does not wait) – if fast effects stutter or lose frames, lower `[rgb] fps`;
* what the mouse shows after a crash of `tessera-fx` (presumably the last colours);
* the Remastered's product id (`2e2c`, listed by OpenRGB as "Kone Aimo 16K").

If the mouse is not found or does not react, send the output of `tesserac fx usb-devices` and
the log (`TESSERA_LOG=tessera_rgb=debug,info`).

### A Corsair liquid cooler

Corsair's coolers come from different makers and speak different protocols. Tessera drives the
**Hydro Platinum family** and the **CoolIT-made coolers** directly over USB HID – no iCUE, no
Corsair Link – and recognises the Asetek-made ones. `tesserac fx usb-devices` shows which one
you have ([Which USB device is it?](#which-usb-device-is-it)); `backend = "corsair-hydro"` picks
the protocol from the product id:

| coolers | product ids (`1b1c:…`) | protocol | Tessera |
|---------|------------------------|----------|---------|
| Hydro H100i Platinum, H115i Platinum, H100i Platinum SE, H60i/H100i/H115i/H150i Pro XT, iCUE H100i/H115i/H150i Elite RGB (also white) | `0c17`–`0c19`, `0c20`–`0c22`, `0c29`, `0c35`–`0c37`, `0c40`, `0c41` | Hydro Platinum, HID | `backend = "corsair-hydro"` |
| Hydro H80i GT, H100i GTX, H110i GTX, H80i v2, H100i v2, H115i, H80i/H100i/H110i/H115i/H150i Pro (made by Asetek) | `0c02`, `0c03`, `0c07`–`0c0a`, `0c12`–`0c16` | USB bulk transfers, not HID | recognised, not supported |
| Hydro H80i, H100i, H100i GT, H110i, H110i GT, also the older H80 and H100 (made by CoolIT; other Corsair Link devices share the id) | `0c04` | Corsair Link, HID | `backend = "corsair-hydro"`: one colour for the pump LED |

**The H110i.** No H110i belongs to the Platinum family (its successor there is the H115i
Platinum): the H110i and H110i GT are CoolIT coolers (`0c04`), the H110i GTX and H110i Pro are
Asetek coolers (`0c07`, `0c14`). The CoolIT ones work with `backend = "corsair-hydro"` (one
colour for the pump LED, below). The Asetek ones would need a WinUSB/libusb driver, as they do
not use HID; a configured `corsair-hydro` device names such a cooler in `tesserac fx devices`
(`… is recognised, but not supported: …`) instead of just failing. The ids come from liquidctl
and OpenCorsairLink; which H110i you have, `tesserac fx usb-devices` tells.

```toml
[[rgb.devices]]
name = "AIO"
backend = "corsair-hydro"
# match = "1b1c:0c18"   # one of several coolers; without it the first one found is used
x = 0.35
y = 0.4
width = 0.3
height = 0.1
```

LEDs 0–15 are the pump head, drawn as a ring (clockwise from the top). The Platinum models add
the LEDs of their two fans (four each, sixteen each on the Platinum SE: 24 or 48 LEDs in all),
drawn as two circles to the right of the pump. Pro XT and Elite RGB coolers address only the
pump head's 16 LEDs. For another arrangement use `layout = "circle"` or `"custom"`.

Tessera never sends cooling commands: pump and fan speeds stay what the cooler's firmware (or
iCUE, before) set. When it connects it reads the cooler's status (firmware version and liquid
temperature go to the debug log) and sends the LED setup the cooler needs once per power-on;
after that it sends the colours only when they change (the cooler keeps them, so there is no
keepalive). On exit the LEDs are set to black: the cooler has no effect of its own to return to
until iCUE runs or it is power-cycled. Close iCUE, liquidctl and SignalRGB first, and turn off
the cooler in OpenRGB if it runs for other devices ([Native drivers next to
OpenRGB](#native-drivers-next-to-openrgb-and-signalrgb)) – two programs talking to the cooler at
once make it miss commands, including iCUE's cooling settings. A colour whose request got no
answer (lost on the way, or the cooler was busy) is sent again after 50 ms, also when the
picture does not change.

**Needs hardware verification.** The backend follows liquidctl's documentation of the protocol
and was tested against simulated coolers only. Not verified yet: the LED setup tables (observed
in Corsair's software, meaning unknown), the LED order (pump head first, then the fans; where
the ring starts), and that the cooler keeps the colours without a keepalive.

**CoolIT-made coolers** (`0c04`: H80i, H100i, H100i GT, H110i, H110i GT; H80, H100) have one
RGB LED in the pump head, which shows one colour: the colour of the canvas at the centre of the
device's rectangle (a small rectangle works best). Tessera reads which cooler it is (its device
id: `0x41` is the H110i GT, `0x3e` and `0x42` the H110i, `0x3c` the H100i, `0x40` the H100i GT,
`0x3b` the H80i), its firmware version (debug log) and its LED count; a cooler that reports more
LEDs gets each of them, side by side. Corsair Link hubs that share the id (Commander Mini,
Cooling and Lighting Node) are not driven. When it connects, Tessera also reads the LED's mode
and colours; every colour change then sets the static colour mode with the new colour, at most
ten times a second, and the cooler keeps it (no keepalive). On exit the mode and colours from
before are written back (a static white if they could not be read); after a crash of
`tessera-fx` the pump keeps the last colour, and the next start finds that colour as the one to
restore. A colour whose request got no answer is sent again. Tessera only writes the LED
registers, never the fan or pump settings. Close Corsair Link, iCUE, liquidctl, OpenCorsairLink
and SignalRGB first, and turn off the cooler in OpenRGB.

**Needs hardware verification (CoolIT).** The backend follows the public protocol knowledge of
OpenCorsairLink, liquidctl's `coolit` driver and CorsairLinkPlusPlus and was tested against
simulated coolers only. Not verified yet:

* the framing over Windows HID: report id 0, then the 64 bytes (length byte, commands), and one
  64-byte input report as the reply to each request;
* that the reply echoes each command's id and operation (Tessera does not rely on it, and logs a
  mismatch at debug level);
* reading the LED mode and the four cycle colours back (block read of 12 bytes) to restore them
  on exit;
* the static colour mode (`0x00`) and the colour written into all four cycle colours, as
  OpenCorsairLink does; and that the cooler keeps it without a keepalive;
* how many colour changes per second the cooler takes (Tessera sends at most ten) and whether it
  fades between colours;
* the device ids and names (they differ between OpenCorsairLink and CorsairLinkPlusPlus for the
  H110i, so both `0x3e` and `0x42` count as H110i) and whether the H80 and H100 (without "i")
  have an RGB LED at all.

### A HyperX microphone

Tessera drives the lights of HyperX's RGB microphones directly over USB – no NGENUITY, no
OpenRGB. Kingston-made microphones (`0951:…`) and the newer HP-made ones (`03f0:…`) speak the
same protocol:

| microphone | ids (`vid:pid`) | lights | Tessera |
|---|---|---|---|
| QuadCast S | LED controller `0951:171f` (Kingston); `03f0:028c`, `03f0:0f8b`, `03f0:048c`, `03f0:068c`, `03f0:0d8b` (HP); audio device `03f0:0294` | upper and lower zone | `backend = "hyperx-mic"`, 2 LEDs |
| DuoCast | LED controller `03f0:098c` | as the QuadCast S | `backend = "hyperx-mic"`, 2 LEDs |
| QuadCast 2 S | LED controller `03f0:02b5`; audio device `03f0:0d84` | 108 LEDs, 12 columns of 9 around the capsule | `backend = "hyperx-mic"`, 108 LEDs |
| QuadCast | `0951:16df` | red, shows only whether it is muted | recognised, not controllable |
| QuadCast 2 | `03f0:09af` | only its brightness can be set | recognised, not controllable |

A microphone shows up as two USB devices: the audio device (with the mute button) and an LED
controller. `tesserac fx usb-devices` names both (`HyperX QuadCast S, LED controller`,
`HyperX QuadCast S, audio device`). Tessera opens only the lighting HID collection of the LED
controller, shared with other programs, and sends nothing but lighting reports. On the QuadCast S
and DuoCast that is the vendor collection on interface 0 with 64-byte feature reports: usage page
`ff90` (the one the QuadCast S has), or another vendor page (`ff00`–`ffff`) if a model has none,
as OpenRGB opens interface 0 whatever its usage page; on the QuadCast 2 S `ff13:ff00` on
interface 1. The audio device is never opened for reading or writing, so recording is not
affected (`tesserac fx usb-devices` opens its HID collection without access rights, only to read
its names), and gain, mute, the polar pattern and the lighting stored in the microphone are never
touched (nothing is saved to it, no firmware commands).

```toml
[[rgb.devices]]
name = "Microphone"
backend = "hyperx-mic"
# match = "03f0:028c"   # one of several microphones; without it the first one found is used
x = 0.02
y = 0.3
width = 0.05
height = 0.4
```

LED 0 is the upper zone, LED 1 the lower one. With `layout = "auto"` the upper zone takes the
colour at the top edge of the rectangle and the lower zone the colour at its bottom edge (as the
outer LEDs of a Roccat mouse); `layout = "vertical"` takes the middles of the upper and the lower
half instead. The QuadCast 2 S's LEDs form a grid of 12 columns and 9 rows, fitted into the
rectangle without distortion: columns 1–6 are the front half of the capsule, 7–12 the back (as
OpenRGB arranges them).

The QuadCast S and DuoCast show Tessera's colours only while they keep coming: Tessera sends
them when they change (at most one frame every 30 ms) and repeats them every 40 ms while nothing
changes, also while the LEDs are off (black). A frame is two 64-byte feature reports, so that is
about 50 small USB transfers per second, sent by the device's own background thread. The
QuadCast 2 S gets its frame (seven reports, each answered by the microphone) repeated once a
second; a frame with a missing answer is sent again after 30 ms, and three missing answers in a
row end the connection, which is then reopened. When Tessera stops, nothing more is sent and the
microphone returns to its own lighting (the one set in NGENUITY), also after a crash of
`tessera-fx`. Close NGENUITY, SignalRGB and quadcastrgb first, and turn off "HyperX Quadcast S"
in OpenRGB if it runs for other devices: only one program can stream colours to the microphone,
and OpenRGB streams its own as long as it detects the microphone ([Native drivers next to
OpenRGB](#native-drivers-next-to-openrgb-and-signalrgb)).

**Needs hardware verification.** The backend follows the public protocol knowledge (OpenRGB's
HyperX microphone controllers and quadcastrgb) and was tested against simulated microphones
only. Not verified yet:

* the order of the two reports of a frame: Tessera sends the display header (`04 F2`) first and
  the colours after it, as quadcastrgb does; OpenRGB sends the colours first and the header after
  them (in a running stream both give the same sequence) – if the colours lag one frame behind,
  report it;
* how long the QuadCast S keeps the colours without reports: Tessera repeats them every 40 ms
  (OpenRGB after 50 ms, quadcastrgb every 55 ms) – if the microphone flickers to its own lighting
  now and then, report it;
* that it returns to its own lighting when Tessera stops (both sources simply stop sending), and
  how many frames per second it takes (Tessera at most one every 30 ms);
* the HP ids other than `03f0:028c`, which come from OpenRGB and quadcastrgb, and `03f0:0294`:
  OpenRGB lists it as an LED controller, but on the QuadCast S checked for Tessera it is the audio
  device next to the LED controller `03f0:028c` (if `tesserac fx usb-devices` lists a collection
  with usage page `ff90` on interface 0 of `0294`, report it);
* whether the DuoCast's two zones are where the QuadCast S has them;
* the QuadCast 2 S altogether: the reports, the answers (report id `ff`, the first two bytes of
  the report repeated at offset 14), the LED order and the keepalive of one second;
* that recording is not disturbed while Tessera streams colours (the LED controller is a USB
  device of its own, so it should not be).

If the microphone is not found or does not react, send the output of `tesserac fx usb-devices`
and the log (`TESSERA_LOG=tessera_rgb=debug,info`).

### A Gigabyte mainboard (RGB Fusion 2)

Most Gigabyte mainboards from the X570 and Z390 generation on have their lighting controller on
the board's internal USB: an ITE chip that Windows lists as a HID device with the vendor id
`048d`. Tessera drives it directly – no RGB Fusion, Gigabyte Control Center or OpenRGB:

| controller | id | zones |
|------------|----|-------|
| ITE 8297 (X570, Z390, B450 and TRX40 boards; Windows may show another chip name, e.g. "ITE Device(8595)") | `048d:8297` | D_LED1, D_LED2 and the board's fixed zones; the boards in the table below are known |
| ITE 5702 (later boards) | `048d:5702` | D_LED1, D_LED2, the fixed zones LED1–LED5 and LED8 |
| ITE 5711 (later boards with four ARGB headers) | `048d:5711` | D_LED1–D_LED4, the fixed zones LED1–LED5 |
| ITE 8950 | `048d:8950` | D_LED1, D_LED2 |

`tesserac fx usb-devices` shows which one the board has (`048d:8297 Gigabyte RGB Fusion 2
controller (ITE 8297): backend = "gigabyte-fusion2" …`). Each configured device drives one zone,
so every zone can be placed on the canvas on its own:

* **D_LED headers** (`zone = "D_LED1"`, `"D_LED2"`; `"D_LED3"` and `"D_LED4"` on the 5711): the
  5 V headers for addressable strips and fans. Every LED is driven individually; set `led_count`
  to the number of LEDs on the strip (at most 1024 on the 8297, 256 on the 5702, 5711 and 8950,
  as OpenRGB limits them). The LEDs form a
  row (`layout = "auto"` is horizontal; `vertical`, `ring`, `circle` or `custom` follow the way
  the strip runs in the case).
* **Fixed zones** (`zone = "LED1"` … `"LED8"`): the lights on the board (I/O cover, chipset and
  PCIe accents, logos) and the 12 V RGB headers (`LED_C1`/`LED_C2`, `LED_CPU`), one colour each.
  A device without `zone` takes every fixed zone of the board that no other device names, as a
  row with one LED per zone, in zone order.

The controller does not tell which zones the board has. Tessera reads the board's name from the
firmware tables (as Windows keeps them in the registry; it only reads them) and knows these
boards, from OpenRGB's table of Gigabyte boards:

| boards (8297 controller) | D_LED1 | D_LED2 | fixed zones |
|--------------------------|--------|--------|-------------|
| X570 AORUS ELITE, ELITE WIFI, PRO, PRO WIFI, ULTRA | header | header | LED1 I/O cover, LED2 LED_CPU header, LED4 PCIe accent, LED5 LED_C1/LED_C2 headers |
| X570 AORUS MASTER | D_LED1 and D_LED2 headers | I/O cover (6 LEDs) | LED4 PCIe accent, LED5 LED_C1/LED_C2 headers |
| X570 AORUS XTREME | D_LED1 and D_LED2 headers | I/O cover (6 LEDs) | LED3 PCIe accent, LED4 chipset accent, LED5 LED_C1/LED_C2 headers |
| X570 GAMING X | header | header | LED3 LED_CPU header, LED5 LED_C1/LED_C2 headers |
| X570 I AORUS PRO WIFI | header | – | LED1–LED4 board accent (right side, top to bottom), LED5 LED_C header |
| Z390 AORUS ELITE, PRO, PRO WIFI | D_LED1 and D_LED2 headers | – | LED1 I/O cover, LED2 RAM accent, LED3 chipset accent, LED4 PCIe accent, LED5 LED_C1/LED_C2 headers |
| Z390 AORUS ULTRA | D_LED1 and D_LED2 headers | – | LED1 I/O cover, LED2 XMP logo, LED3 chipset accent, LED4 AMP-UP logo, LED5 LED_C1/LED_C2 headers |
| Z390 AORUS MASTER, MASTER G2 EDITION | D_LED1 and D_LED2 headers | I/O cover (6 LEDs) | LED3 chipset accent, LED4 PCIe accent, LED5 LED_C1/LED_C2 headers |
| Z390 AORUS XTREME, XTREME WATERFORCE, XTREME WATERFORCE 5G | D_LED1 and D_LED2 headers | – | LED2 XMP logo, LED3 XTREME logo, LED4 ESS logo, LED5 LED_C1/LED_C2 headers, LED7 chipset accent, LED8 board accent (right side) |
| Z390 I AORUS PRO WIFI | header | header | LED3 board accent (right side), LED5 LED_C header |
| B450 GAMING X, B450M DS3H WIFI | D_LED1 and D_LED2 headers | – | LED2 LED_CPU header, LED5 LED_C header |
| TRX40 AORUS MASTER, TRX40 DESIGNARE | header | header | LED1 I/O cover, LED2 LED_C1 header, LED5 LED_C2 header |
| TRX40 AORUS PRO WIFI | header | header | LED1 I/O cover, LED2 LED_C1 header, LED4 PCIe accent, LED5 LED_C2 header |
| TRX40 AORUS XTREME | header | header with two LEDs of the board | LED2 LED_C1 header, LED5 LED_C2 header; its second controller: LED3 AORUS logo, LED4 chipset accent, LED8 board accent |

On other boards Tessera uses the controller's generic layout (the first table); a fixed zone the
board does not have just shows nothing. Where the I/O cover is on D_LED2, `zone = "D_LED2"`
needs no `led_count`. A zone the board does not have is reported in `tesserac fx devices`,
together with the zones it has.

An X570 AORUS ELITE with a strip on D_LED1 along the front of the case and fans on D_LED2 at the
top; the I/O cover gets a device of its own, the other fixed zones form the "Mainboard" row:

```toml
[[rgb.devices]]
name = "I/O cover"
backend = "gigabyte-fusion2"
zone = "LED1"
x = 0.3
y = 0.2
width = 0.05
height = 0.05

[[rgb.devices]]
name = "Mainboard"          # LED2, LED4, LED5: LED_CPU header, PCIe accent, LED_C1/LED_C2
backend = "gigabyte-fusion2"
x = 0.35
y = 0.3
width = 0.3
height = 0.4
layout = "vertical"

[[rgb.devices]]
name = "Front strip"
backend = "gigabyte-fusion2"
zone = "D_LED1"
led_count = 30
x = 0.0
y = 0.0
width = 0.05
height = 1.0
layout = "vertical"

[[rgb.devices]]
name = "Top fans"
backend = "gigabyte-fusion2"
zone = "D_LED2"
led_count = 24              # two fans with 12 LEDs each
x = 0.2
y = 0.0
width = 0.6
height = 0.1
```

When it connects, Tessera reads the controller's info report – firmware version, chip name, the
LED count class and the colour order of each D_LED header (debug log) – and nothing else. With
the first frame it switches the D_LED headers it drives to its colours and raises a header's LED
count class (32, 64, 256, 512 or 1024 LEDs) that is smaller than `led_count`, so that the
controller drives every LED of the strip. After that it sends only what changed – the D_LED
reports (19 LEDs each) whose colours changed, the static colour of each changed fixed zone and one
report that applies them –, at most 30 updates per second. The controller keeps the colours, so
there is no keepalive. A report that fails is sent again with the next update; three failures in a
row end the connection, which is then reopened.

The controller cannot be asked what it shows, and it forgets Tessera's setup when it is reset:
liquidctl reports that it resets when the PC wakes from standby (all zones back to a fixed blue),
and OpenRGB resets it whenever it starts or rescans. So Tessera opens the controller anew when the
PC wakes up (see [Connections and status](#connections-and-status)), and while frames come it
sends everything – the D_LED switch, a raised LED count class, every header and every fixed zone –
again every two seconds, about ten reports for the X570 AORUS ELITE example above. Without frames
(the LEDs off, the service paused) nothing is sent.

When Tessera stops (or RGB is disabled), the D_LED headers return to their own effect (the one
set in RGB Fusion, kept by the controller), a raised LED count class is written back, and the
fixed zones Tessera drove are turned off: the controller cannot tell which effect they showed
before, so RGB Fusion or Gigabyte Control Center have to set it again. A black report the
controller refuses is sent once more; a zone whose black is refused twice keeps Tessera's last
colour (the debug log names it), since only the zones that took the black are switched. After a
crash of `tessera-fx` the board keeps Tessera's last colours until Tessera runs again and hands
it back on exit.

Tessera only sends lighting commands: no calibration, no firmware or flash commands (the lighting
the board has saved is never overwritten), no "beat" (music) mode, no lamp array or strip scan
commands. Close RGB Fusion 2.0, Gigabyte Control Center and SignalRGB first, and turn off
"Gigabyte RGB Fusion 2 USB" in OpenRGB if it runs for RAM or the graphics card ([Native drivers
next to OpenRGB](#native-drivers-next-to-openrgb-and-signalrgb)): only one program can drive the
controller. With newer firmware, Windows' Dynamic Lighting may hold the
board: if the colours do not show, turn it off for the board in Settings → Personalization →
Dynamic Lighting.

**Older boards.** Boards whose RGB Fusion controller sits on the SMBus instead of USB (most boards
before the X570 and Z390 generation; `tesserac fx usb-devices` then lists no `048d` controller),
and the lighting of Gigabyte RAM and graphics cards, are not supported directly: they need a
kernel driver for raw SMBus access, which Tessera does not install for safety. Use OpenRGB for
them (`backend = "openrgb"`), which brings its own SMBus access.

**Needs hardware verification.** The backend follows the public protocol knowledge of OpenRGB's
Gigabyte RGB Fusion 2 USB controller and liquidctl's `rgb_fusion2` driver and was tested against
simulated controllers only. Not verified yet:

* that the controller answers the info request as described in [Supported protocol
  versions](#supported-protocol-versions) (both projects were developed on 8297 boards, the X570
  AORUS ELITE among them);
* the zones of the boards (OpenRGB's table): which fixed zone lights which part, and that Windows
  keeps the board's name (`BaseBoardProduct`) as the table spells it – `tesserac fx devices`
  names the zones Tessera uses, the debug log the board;
* the colour order of the D_LED headers (read from the controller; GRB if it reports none) – if
  red and green are swapped, report it;
* the fixed zones: the static colour with brightness `FF` (OpenRGB sends `FF`, liquidctl 90 of
  100) and the apply report with the mask of the changed zones;
* the LED count classes: that a strip longer than its class needs the raise, and whether the
  controller keeps a class when it is switched off (Tessera writes the old one back on exit);
* switching the D_LED headers (with a 50 ms pause, as OpenRGB waits), that they keep the colours
  without a keepalive and return to their own effect;
* how many updates per second the controller takes (Tessera sends at most 30) – if the lighting
  stutters, lower `[rgb] fps`;
* what the fixed zones show after Tessera stopped, and after the PC was switched off and on;
* the controller after the PC woke from standby (is it reset, as liquidctl reports for this
  board, and does it come back to Tessera's colours?), and that sending the D_LED switch and the
  static colours again every two seconds causes no visible flicker;
* whether a controller in OpenRGB's "beat" mode or with Windows' lamp array shows Tessera's
  colours (OpenRGB switches both off when it starts; Tessera does not, as they may be stored);
* the 5702, 5711 and 8950 controllers (generic layouts only; the 5711's own ARGB zones of the
  board, LED10 and LED11 in OpenRGB, are not driven).

### Which USB device is it?

`tesserac fx usb-devices` lists the HID interfaces and USB devices of the PC – vendor:product
id, HID usage page and usage, USB interface, report sizes, driver and name – and names the RGB
devices among them that Tessera recognises. It works without a running Tessera (Windows only);
`--json` prints the same as JSON. Use the ids for `match` (the settings app offers the recognised
devices of a device's backend for its `match`: it lists them the same way, only reading, when
the RGB page is opened), and send the text output when a
device is not recognised or not found (the JSON output also contains the device paths and
instance ids, which include serial numbers). For example:

```text
Recognised RGB devices:
  1b1c:0c07 Corsair Hydro H110i GTX: not supported: it is made by Asetek and talks over USB bulk transfers, not HID, which would need a WinUSB/libusb driver
  1e7d:2e27 Roccat Kone Aimo: backend = "roccat"

HID interfaces (if: USB interface; report sizes in bytes):
  vid:pid    page:usage  if  input output feature  name
  1e7d:2e27  0001:0002   0       8      0       0  ROCCAT ROCCAT Kone AIMO
  1e7d:2e27  000b:0000   0       0      0      47  ROCCAT ROCCAT Kone AIMO

USB devices and interfaces (all classes):
  vid:pid    if  driver        name
  1b1c:0c07  -   WinUSB        Corsair Hydro Series 7289 USB Device
  1e7d:2e27  -   usbccgp       USB Composite Device
```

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
| `no answer from … – is the device on and the network working (and the port allowed by the firewall)?` | The host does not answer: check that it is on, the address, the network (Wi-Fi signal) and the firewall of the remote PC. |
| `Tessera sends its frames, but WLED … does not answer: …` | The controller does not answer the reachability check (see [Device status](#device-status)): its Wi-Fi link is weak or it is off. Ping it; in WLED, *WiFi Setup → Disable WiFi sleep* helps controllers with an ESP8266. |
| `WLED … answers, but does not show Tessera's frames …` | Enable *Receive UDP realtime* in WLED's sync settings, check the `port`, end a realtime override in WLED and allow outgoing UDP in the firewall. |
| `no controller on … matches "…" (controllers: …)` | `match` (or `name`) is not part of any controller name; the message lists the names. |
| `controller "…" has no zone "…" (zones: …)` | Use one of the listed zone names. |
| `zone "…" of "…" has no LEDs (resize it in OpenRGB)` | Addressable headers start with size 0 in OpenRGB: set the zone size in OpenRGB first. |
| `every controller matching "…" is already used by another device` | Two devices match the same single controller: make `match` more specific. |
| `cannot read the LED count from WLED: …` | Set `led_count` (then Tessera does not need to ask), or check that the WLED web interface is reachable on port 80. |
| `cannot read the segments from WLED: …` | Zones need WLED's JSON API: check that the WLED web interface is reachable on port 80. |
| `WLED has no segment '…' (segments: …)` | Use one of the listed segment names or numbers, or create the segment in WLED. |
| `segment '…' (LEDs …) overlaps the zone of device '…'` | Two zones name the same segment (by name and by number) or segments that overlap in WLED. |
| `WLED runs its LEDs as a two-dimensional matrix …` | WLED is set up in 2D: drive the controller as a whole, without `zone`. |
| `WLED … is already driven as a whole by device '…': to split the strip, give both devices a zone …` | Two devices drive the same controller without a zone (a copy of the device, say): give each a `zone`, a segment of the controller. |
| `WLED … does not accept realtime UDP packets` | Enable *Receive UDP realtime* in WLED and check the `port`. |
| `connection refused by localhost:54235 – is Razer Synapse with Chroma Connect (the Chroma SDK) running?` | Install/start Synapse with the Chroma Connect module. |
| `Chroma SDK error 1167 (device not connected)` | Synapse knows no device of this `razer_device` type. |
| `Nanoleaf … rejected the token – pair again …` | The token is wrong or was revoked (a factory reset does that): request a new one, see [Nanoleaf panels](#nanoleaf-panels). |
| `connection refused by …:16021 – is the Nanoleaf controller online?` / `no answer from …:16021 …` | Check the address (the Nanoleaf app shows it) and that the PC and the controller are in the same network. |
| `Nanoleaf devices need the token of the local API …` | Add `token` to the device. |
| `no Roccat Kone Aimo found …` / `no Corsair Hydro Platinum, Pro XT or Elite RGB cooler found …` | Check the cable (the cooler's USB cable goes to a motherboard header); `tesserac fx usb-devices` must list the device (see [Which USB device is it?](#which-usb-device-is-it)). |
| `the Roccat Kone Aimo … did not accept host control of its LEDs …` | Close Swarm, SignalRGB and OpenRGB, then unplug the mouse once. |
| `… is recognised, but not supported: …` | The cooler is not in the Hydro Platinum family (see [A Corsair liquid cooler](#a-corsair-liquid-cooler)). |
| `… no reply to the status request …` / `… stopped replying` | Close iCUE, liquidctl and other programs that talk to the cooler. |
| `no HyperX QuadCast S, DuoCast or QuadCast 2 S found …` | `tesserac fx usb-devices` must list the microphone's LED controller (see [A HyperX microphone](#a-hyperx-microphone)); the message names the HyperX devices that were found instead, for example only the audio device. |
| `HyperX QuadCast 2 S (03f0:02b5) stopped replying …` | Close HyperX NGENUITY and SignalRGB; turn the microphone off in OpenRGB. |
| `OpenRGB still drives this device, which '…' drives natively …` (an OpenRGB controller shown as `disabled`) | OpenRGB detects a device that Tessera drives itself: untick it in OpenRGB (*Settings → Supported Devices*) and rescan, see [Native drivers next to OpenRGB](#native-drivers-next-to-openrgb-and-signalrgb). |
| `… is already driven by device '…'` | Two configured devices select the same USB device (also two devices of the same name); give each its own `match`. |
| `no Gigabyte RGB Fusion 2 controller found …` | The board has no Fusion controller on USB (`tesserac fx usb-devices` lists no `048d:8297`, `5702`, `5711` or `8950`): see *Older boards* in [A Gigabyte mainboard](#a-gigabyte-mainboard-rgb-fusion-2). |
| `… to the info request (is RGB Fusion, Gigabyte Control Center, OpenRGB or SignalRGB using it?)` | Close RGB Fusion, Gigabyte Control Center and SignalRGB; turn the controller off in OpenRGB. |
| `the ITE 8297 has no zone … (zones: …)` / `zone D_LED1 needs led_count …` | Use one of the listed zones; give D_LED zones the number of LEDs of the strip. |

More tips:

* **Colours look wrong on one device.** Check `white_point`, `gamma` and that the device is in
  the right place (`layout`, `reverse`). OpenRGB devices without a *Direct* mode cannot show
  per-LED colours (a warning is logged).
* **A WLED device shows `connected` but stays dark.** UDP has no acknowledgements, so a WLED
  device counts as connected once packets are being sent; the reachability check then reports
  "Not answering" or "Not receiving" (see [Device status](#device-status)). Check the address,
  that the controller is on and that *Receive UDP realtime* is enabled.
* **A Govee light shows `connected` but does not react.** The same applies: the LAN API never
  answers Tessera (its answers go to a fixed port that other Govee software may hold). Check
  that *LAN Control* is enabled for the light in the Govee Home app, the address, and that the
  light is a model with LAN API support.
* **A WLED strip stays black after Tessera was terminated while the LEDs were off** (for
  example killed in the Task Manager while the session was locked), or after the hand-back was
  lost on a weak Wi-Fi link (it is sent three times). While off, WLED is told to stay in
  realtime mode until the next packet (timeout 255); WLED's `/json/info` then shows
  `"live": true` with this PC's address as `lip`. Start Tessera again, which takes the strip
  over and hands it back properly on exit, end the realtime mode in WLED's web interface, or
  power-cycle the controller.
* **Another program fights over the LEDs.** Close SignalRGB, iCUE, Armoury Crate, Aura Sync or
  other lighting software that controls the same devices, or make sure OpenRGB is the only
  program accessing them. For devices Tessera drives natively, turn off their detection in
  OpenRGB ([Native drivers next to OpenRGB](#native-drivers-next-to-openrgb-and-signalrgb)).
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
  from the JSON API (`GET /json/info`, port 80), with zones the count and the segments
  (`state.seg`: `id`, `n`, `start`, `stop`) from `GET /json/si`. Strips longer than 490 LEDs
  need a WLED release that supports DNRGB. The `/json/si` answer was checked against WLED 0.15
  and 16.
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
* **Roccat Kone Aimo** (USB HID, vendor collection on interface 0, usage page `0x0B`): feature
  report `0E 06 01 01 00 FF` takes the LEDs over, `0E 06 01 00 00 FF` hands them back, and
  `0D 2E` followed by `r g b 00` for each of the eleven LEDs sets the colours (46 bytes); the
  frame is repeated once a second while nothing changes. Feature report `04` (3 bytes) is read
  before taking control and after every colour report, as Roccat's software does; its status
  only goes to the debug log.
* **Corsair Hydro Platinum** (USB HID, 64-byte input and output reports without report id):
  every request starts with `3F` and a byte holding a sequence number (1–31, changing with every
  request) and the command; the last byte is a CRC-8 (polynomial `0x07`, the SMBus PEC) of the
  bytes after `3F`. Every request is answered; a reply counts if the CRC-8 of all its bytes but
  the first is zero. Used: the status request (command 0, sub-command `FF`), the three LED setup
  tables (commands 1–3) and the colours, 20 LEDs (`b g r`) per command (4–6). A missing status
  reply is retried twice; three missing replies in a row end the connection, which is then
  reopened.
* **Corsair Link (CoolIT-made coolers, `1b1c:0c04`)** (USB HID, 64-byte input and output reports
  without report id): a request is a length byte (the bytes that follow) and one or more
  commands `id op register data…`; the reply holds per command its id, its operation and the
  data read. Operations used: write one byte (`06`), read one byte (`07`), read two bytes (`09`),
  write a block (`0A`, with its length) and read a block (`0B`). Registers read: device id
  (`00`), firmware version (`01`), LED count (`05`), LED mode (`06`) and the four cycle colours
  (`0B`); registers written: the selected LED (`04`), the LED mode (`06`, `00` = static colour)
  and the cycle colours (`0B`, 12 bytes). The device id request is tried three times; three
  missing replies in a row end the connection, which is then reopened.
* **HyperX QuadCast S and DuoCast** (USB HID, the LED controller's vendor collection on
  interface 0, usage page `0xFF90` preferred, 64-byte feature reports with report id 0): a frame
  is the display
  header `04 F2 00 00 00 00 00 00 01` (one colour report follows) and the colour report
  `81 R G B 81 R G B` (upper zone, lower zone), the rest of each report zeros. Frames are sent
  at most every 30 ms and repeated every 40 ms while nothing changes. Nothing else is sent (in
  particular not the save sequence that starts with `04 53`).
* **HyperX QuadCast 2 S** (USB HID, the LED controller's collection `0xFF13:0xFF00` on interface
  1, 64-byte output reports with report id `0x44`): a frame is the direct header `44 01 06` and
  six colour reports `44 02 n 00` with 20 LEDs each (`R G B`; report 5 holds the last 8). Every
  report is answered by an input report that repeats its first two bytes at offset 14; the next
  report is sent after the answer (at most 0.3 s later). Frames are repeated once a second while
  nothing changes; a frame with a missing answer is repeated after 30 ms, and three missing
  answers in a row end the connection, which is then reopened. Nothing else is sent (in
  particular not the save sequence `44 03 …`, `42 …`, `40 …`).
* **Sources of the HyperX protocols and ids:** OpenRGB's `HyperXMicrophoneController` and
  `HyperXMicrophoneV2Controller` (GPL-2.0-or-later), quadcastrgb by Ors1mer (`devio.c`,
  `rgbmodes.c`, GPL-2.0-only) and the USB id list `usb.ids` (`0951:16df`), all read on
  15.10.2026. Tessera's implementation is independent; no code was taken over. The two sources
  agree on the reports; they differ in the order of the two reports of a QuadCast S frame (see
  [A HyperX microphone](#a-hyperx-microphone)) and in `03f0:0294`, which only OpenRGB lists.
* **Gigabyte RGB Fusion 2** (USB HID, the vendor collection with usage page `0xFF89` and usage
  `0xCC`; 64-byte feature reports that start with the report id `CC` and a command). Read: `60`
  (info; the reply, whose first byte is `CC` or `00`, holds the product at byte 1, the controller
  number at 2, the firmware version at 4–7, the LED count classes of the D_LED headers at 8–10
  as nibbles, D_LED1 in the low nibble of byte 8, the chip name at 12–39, the colour orders of
  D_LED1 and D_LED2 at 44–47 and 48–51 as `u32` holding the positions of blue, green and red, and
  the chip id at 56–59) and, on the 5711, `61` (the colour orders of D_LED3 and D_LED4 at 4–11).
  Written: `20`–`27` (the effect of fixed zone 0–7, always a static colour: zone mask `u32` at
  2–5, effect `01` at 11, brightness `FF` and `00` at 12–13, colour `b g r 00` at 14–17), `28`
  (apply the effects of a zone mask `u32`), `32` (which D_LED headers show the host's colours:
  `01`, `02`, `08`, `10` for D_LED1–D_LED4), `34` (the LED count classes, 0–4 for 32, 64, 256,
  512 and 1024 LEDs: only raised for a longer `led_count`, written back on exit) and `58`, `59`,
  `62`, `63` (the colours of D_LED1–D_LED4: byte offset `u16`, byte count, at most 19 LEDs in the
  header's colour order). While frames come, everything is sent again every two seconds.
* **Sources of the Gigabyte RGB Fusion 2 protocol:** OpenRGB's Gigabyte RGB Fusion 2 USB
  controller (`Controllers/GigabyteRGBFusion2USBController`: the controller, its report layouts,
  the limit of 256 LEDs per header on IT57xx chips and the boards in
  `GigabyteFusion2USB_Devices.cpp`; GPL-2.0-or-later) and liquidctl's `rgb_fusion2` driver and
  its guide (the info and effect reports, captured from Gigabyte's software, and the reset on
  wake from sleep; GPL-3.0-or-later), all read on 15.10.2026. Tessera's implementation is
  independent; no code was taken over.

The Nanoleaf, Govee, Roccat, Corsair, HyperX and Gigabyte Fusion 2 backends were developed
against published API documentation or public protocol knowledge and tested against simulated
devices; real hardware has not been tested yet (the points that need verification are listed in
[A Roccat Kone Aimo mouse](#a-roccat-kone-aimo-mouse), [A Corsair liquid
cooler](#a-corsair-liquid-cooler), [A HyperX microphone](#a-hyperx-microphone) and [A Gigabyte
mainboard](#a-gigabyte-mainboard-rgb-fusion-2)).
Please report problems with the output of `tesserac fx devices`, `tesserac fx usb-devices`
and the log (`TESSERA_LOG=tessera_rgb=debug,info`).
