# RGB effects

RGB effects light your peripherals (keyboards, LED strips, fans, …) through `tessera-fx`. An
effect is a package exactly like a wallpaper — a folder with a manifest and an HLSL pixel
shader — but it is drawn onto a small *canvas* instead of the desktop, and every LED takes the
colour of the canvas at its position. Read [wallpapers.md](wallpapers.md) first: the package
format, the shader inputs, parameters, hot reload and debugging are the same. Placing devices on
the canvas and connecting them (OpenRGB, WLED, Razer Chroma, Nanoleaf, Govee) is described in
[rgb.md](rgb.md). Instead of an effect, the LEDs can also follow the wallpaper or the picture
on a monitor (see the end of this page).

## The canvas

* The canvas is 128 × 64 pixels and covers the whole device layout: device positions in
  `[[rgb.devices]]` are normalized (0..1) canvas coordinates, origin top-left. In the shader,
  `uv` is the same coordinate system, so `uv.x` runs from the left edge of your layout to the
  right edge. Once devices are placed on the desktop (`position`, see
  [rgb.md](rgb.md#placing-devices-on-the-desktop)), the canvas covers the bounding box of all
  monitors and devices instead: `uv` `[0, 0]` is its top-left corner, so an effect continues
  from the monitors to the devices beside and below them.
* `resolution` is `(128, 64)`, `aspect` is 2, `monitor_index` is 0 and `mouse` is always 0.
  Once devices are placed on the desktop, the 128 × 64 pixels are stretched over the bounding
  box of the monitors and devices, and `aspect` is the aspect ratio of that box (for example
  3.6 for three 1920 × 1080 monitors side by side with a keyboard below them, between 0.1 and
  10). Multiply `uv.x` by `aspect` (not by `resolution.x / resolution.y`) and round shapes stay
  round on the desktop. The effect is then the whole of a desktop canvas of that box: `canvas_size`
  is its size in desktop pixels and `canvas_uv(uv)` is `uv` (see
  [wallpapers.md](wallpapers.md#canvas-coordinates-seamless-across-monitors)). Without desktop placement nothing changes (`canvas_size` is
  `(128, 64)`).
  `workspace_index`, `workspace_count` and `workspace_changed` describe the focused monitor's
  workspace; `local_time` and `date` work like for wallpapers.
* LEDs sample the canvas with bilinear filtering, so neighbouring LEDs blend smoothly; thin
  details below one canvas pixel are lost — design effects with broad shapes.
* Colours are sRGB values like on the desktop; `[rgb] brightness`, per-device brightness, gamma
  and white point are applied afterwards by the device layer.

## Quick start

1. Configure RGB and pick your effect (applied live):

   ```toml
   [rgb]
   enabled = true
   source = "effect"
   effect = "pulse"
   ```

2. Create `%USERPROFILE%\.config\tessera\effects\pulse\effect.toml`:

   ```toml
   description = "A pulse running from left to right"

   [params.color]
   type = "color"
   default = "#00a8ff"

   [params.speed]
   type = "float"
   default = 0.5
   min = 0.05
   max = 5.0
   ```

3. And `shader.hlsl` in the same folder:

   ```hlsl
   float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
   {
       float head = frac(time * speed);
       float d = frac(uv.x - head + 1.0);              // distance behind the pulse head
       float glow = exp(-d * 8.0);
       return float4(color.rgb * glow, 1.0);
   }
   ```

Every save recompiles the effect; `tesserac fx status` shows errors under `rgb.effect_error`,
and a broken effect turns the LEDs dark until it is fixed.

Effects are searched in `%USERPROFILE%\.config\tessera\effects`, `%ProgramData%\Tessera\effects`,
`effects` next to `tessera-fx.exe`, then the built-ins (the first package with a name wins;
`[wallpaper] directories` does not apply to effects).

## Parameters

Manifest defaults can be overridden in `[rgb] effect_params`:

```toml
[rgb]
effect = "wave"
effect_params = { color_a = "#ff2a6d", speed = 1.5 }
```

`effect_params` apply to the configured `[rgb] effect`. An effect chosen at runtime with
`tesserac fx effect <name>` uses its own defaults (and the choice is not saved; it lasts until
the service restarts or `[rgb] effect` is changed).

## Frame rates

The canvas is rendered at `min([rgb] fps, manifest fps)`; devices are updated at `[rgb] fps`.
An effect that rarely changes can therefore cap its own rendering (`fps = 5` in `static`) while
the workspace flash below still animates smoothly, because the flash is blended on the CPU at
the device rate. While nothing on the canvas can change (for example the screen capture is
interrupted by a UAC prompt), the canvas is read only twice per second; colours that did not
change are not sent to the devices again (see [rgb.md](rgb.md) for the keepalives some devices
need).

## Audio reactive effects

`audio = true` works like for wallpapers: the `audio_*` inputs follow the system audio while the
effect runs. Capture is controlled by the same `[wallpaper] audio` switch (default `true`).

## Sampling the wallpaper instead

```toml
[rgb]
source = "wallpaper"     # effect | wallpaper | screen | off
sample_monitor = 0       # which monitor's wallpaper
```

The wallpaper of `sample_monitor` is downsampled on the GPU (a 4 × 4 box filter per canvas
pixel) into the canvas, so devices show the colours of your desktop like a SignalRGB-style
ambient light. In span mode the canvas covers the part of the spanned wallpaper on that monitor.

While the wallpaper is paused (covered by windows, a fullscreen application, on battery,
`tesserac fx pause`), the LEDs keep following it: the service renders the same wallpaper with
the same parameters and clock into a small offscreen target (a few thousand pixels instead of
millions) and samples that. `tesserac fx status` then shows `effective_source =
"wallpaper-offscreen"`. When the wallpaper resumes, it continues seamlessly from there.

If the monitor does not exist, monitor 0 is used (with a note in `tesserac fx status`); if no
wallpaper is shown at all (`[wallpaper] enabled = false`), the configured effect is rendered
instead.

## Sampling the screen

```toml
[rgb]
source = "screen"
sample_monitor = 0       # which monitor's picture
```

The devices follow whatever the monitor shows: windows, videos and games, like an ambient light
behind a TV. The picture is captured with DXGI desktop duplication on the GPU that drives the
monitor, reduced on that GPU (an 8 × 8 tap filter into a 512 × 256 image, then a 4 × 4 box
filter into the 128 × 64 canvas) and read back without waiting for the GPU. Capture runs at
most at `[rgb] fps`, only when the picture changed, and not at all while the session is locked
or the displays are off. It works without wallpapers (`[wallpaper] enabled = false`) and needs no
package shaders, so it also works while GPU work is paused after repeated device losses.

* Rotated monitors are handled (the canvas is the picture as you see it).
* HDR desktops are converted to 8-bit sRGB by Windows (`DuplicateOutput1`; on versions without
  it the plain duplication is used).
* Protected content (DRM video) is blacked out by Windows; the status reports
  `protected_content: true`.
* UAC prompts, the lock screen, display mode changes and exclusive fullscreen games interrupt
  the duplication; the capture shows `waiting` in `tesserac fx status` (`rgb.capture`) and
  retries, first after 0.1 s and then with growing delays (up to a few seconds; the delays only
  start short again after the capture ran for 10 seconds, so a duplication that is lost right
  after every start is not recreated ten times a second). The same happens while too many
  programs capture the monitor at once (screen recorders, other ambient light software). While
  interrupted, the devices keep the last picture.

`rgb.capture` in `tesserac fx status` shows the state (`capturing`, `paused`, `waiting`,
`failed`), the captured output, the captured frames per second and the last error.

## Workspace flash

```toml
[rgb]
workspace_colors = ["#ff0040", "#00ff80", "#2060ff"]
```

When you switch workspaces, the devices flash the colour of the new workspace
(`workspace_colors[index % len]`, index of the focused workspace on the focused monitor) and
fade back to the effect within 0.6 s (ease-out). Renaming a workspace or moving windows does not
flash. Requires the window manager to be running; an empty list disables the flash.

## When the LEDs turn off

* `source = "off"` or `[rgb] enabled = false` (disabling RGB hands the devices back like an
  exit, below).
* `off_when_idle = true` (default): while the session is locked, the displays are off or the PC
  suspends, the LEDs are set to black and nothing is rendered until the session is active
  again. Before the PC suspends, the service waits up to 0.4 s for the black to be sent, so
  the LEDs do not stay lit through the night. A service started while the session is locked
  starts with the LEDs off.
* While GPU work is paused after repeated GPU device losses (10 minutes or more, see
  [wallpapers.md](wallpapers.md#protection-against-hanging-shaders)), unless
  `source = "screen"`.

When `tessera-fx` exits (also when it is restarted from the window manager's tray menu, which
asks it to exit cleanly first), every device is handed back rather than switched off: OpenRGB
devices are set to black, WLED strips get a final black frame and return to their own effect
after a second, the Razer session ends (Synapse takes over again), Nanoleaf panels get their
previous effect back and Govee lights are switched off. [rgb.md](rgb.md) has the details per
backend.

`tesserac fx pause` pauses wallpapers only; RGB lighting keeps running.

## Built-in effects

| Name | Description | Parameters |
|---|---|---|
| `rainbow` (default) | A rainbow scrolling across all devices | `speed`, `scale`, `saturation` |
| `breathing` | One colour fading in and out | `color`, `period`, `min_brightness` |
| `static` | A single solid colour (renders at 5 fps) | `color` |
| `wave` | Bands of one colour sweeping over another | `color_a`, `color_b`, `speed`, `scale`, `sharpness` |
| `spectrum` | System audio spectrum, bass left, treble right (`audio = true`) | `color_a`, `color_b`, `idle` |
| `aurora` | The colours of the aurora wallpaper flowing along the canvas | `speed`, `intensity`, `color_low`, `color_high` |

Sources: `crates/fx/assets/effects/`.

## Without a GPU

Effects always render with Direct3D 11. On a machine without a usable GPU (a VM, a broken
driver) Direct3D's WARP software rasterizer is used instead; a 128 × 64 canvas costs it
little, so there is no separate CPU implementation. On WARP the canvas renders at most
15 frames per second (a covered wallpaper rendered for the LEDs at most 256 pixels on its
longer side), and
the service switches back to the GPU as soon as one is available again. The status reports the
adapter and `software: true` in that case. WARP has no GPU timeout, so only the built-in effects
run on it; an installed effect package shows the reason under `rgb.effect_error` (see
[wallpapers.md](wallpapers.md#protection-against-hanging-shaders)). When neither wallpapers nor
RGB need it, no Direct3D device exists at all (`source = "screen"` uses its own device on the
monitor's GPU).

## Commands

```text
tesserac fx effects            installed effects with origin, parameters and errors
tesserac fx effect <name>      switch the effect (runtime only, not saved)
tesserac fx devices            devices with connection state and LED count
tesserac fx devices --leds     a text drawing of where every LED sits on the canvas
tesserac fx devices --positions   the device list with the canvas position of every LED
tesserac fx status             includes rgb: source, effective source, effect, errors, fps,
                               canvas GPU time, screen capture state, devices
```
