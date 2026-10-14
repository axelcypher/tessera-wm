# RGB effects

RGB effects light your peripherals (keyboards, LED strips, fans, …) through `tessera-fx`. An
effect is a package exactly like a wallpaper — a folder with a manifest and an HLSL pixel
shader — but it is drawn onto a small *canvas* instead of the desktop, and every LED takes the
colour of the canvas at its position. Read [wallpapers.md](wallpapers.md) first: the package
format, the shader inputs, parameters, hot reload and debugging are the same. Placing devices on
the canvas and connecting them (OpenRGB, WLED, Razer Chroma) is described in [rgb.md](rgb.md).

## The canvas

* The canvas is 128 × 64 pixels and covers the whole device layout: device positions in
  `[[rgb.devices]]` are normalized (0..1) canvas coordinates, origin top-left. In the shader,
  `uv` is the same coordinate system, so `uv.x` runs from the left edge of your layout to the
  right edge.
* `resolution` is `(128, 64)`, `aspect` is 2, `monitor_index` is 0 and `mouse` is always 0.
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
the device rate. While nothing on the canvas can change (for example the sampled wallpaper is
paused), devices are refreshed only twice per second, which keeps devices with a realtime
timeout (WLED) on Tessera's colours.

## Audio reactive effects

`audio = true` works like for wallpapers: the `audio_*` inputs follow the system audio while the
effect runs. Capture is controlled by the same `[wallpaper] audio` switch (default `true`).

## Sampling the wallpaper instead

```toml
[rgb]
source = "wallpaper"     # effect | wallpaper | off
sample_monitor = 0       # which monitor's wallpaper
```

The wallpaper of `sample_monitor` is downsampled on the GPU (a 4 × 4 box filter per canvas
pixel) into the canvas, so devices show the colours of your desktop like a SignalRGB-style
ambient light. In span mode the canvas covers the part of the spanned wallpaper on that monitor.
While the wallpaper is paused (covered, fullscreen, …) the devices keep its last frame. If the
monitor does not exist, monitor 0 is used (with a note in `tesserac fx status`); if no wallpaper
is shown at all, the configured effect is rendered instead.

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

* `source = "off"` or `[rgb] enabled = false`.
* `off_when_idle = true` (default): while the session is locked, the displays are off or the PC
  suspends. Rendering stops completely until the session is active again.
* When `tessera-fx` exits.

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
practically nothing, so there is no separate CPU implementation. The status reports the adapter
and `software: true` in that case. When neither wallpapers nor RGB need it, no Direct3D device
exists at all.

## Commands

```text
tesserac fx effects            installed effects with origin, parameters and errors
tesserac fx effect <name>      switch the effect (runtime only, not saved)
tesserac fx devices            devices with connection state and LED count
tesserac fx status             includes rgb: source, effect, errors, fps, devices
```
