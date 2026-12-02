# Animated wallpapers

Tessera draws animated wallpapers with small HLSL pixel shaders. A wallpaper is a *package*: a
folder with a manifest and a shader. You edit the files, save, and the desktop updates a moment
later. This page is the reference for package authors and for configuring wallpapers; RGB
effects use the same format and are described in [effects.md](effects.md).

* [Five-minute quick start](#five-minute-quick-start)
* [Package layout](#package-layout) · [Manifest reference](#manifest-reference)
* [The shader and its inputs](#the-shader-and-its-inputs) (the exact generated preamble)
* [Parameters and configuration overrides](#parameters-and-configuration-overrides)
* [Textures](#textures) · [Audio](#audio) · [Mouse](#mouse)
* [Performance tips](#performance-tips) · [Debugging shader errors](#debugging-shader-errors)
* [Protection against hanging shaders](#protection-against-hanging-shaders)
* [Built-in wallpapers](#built-in-wallpapers) · [When wallpapers pause](#when-wallpapers-pause)
* [Multiple monitors and span mode](#multiple-monitors-and-span-mode)
* [Schedules and playlists](#schedules-and-playlists)
* [Scenes: image layers with parallax](#scenes-image-layers-with-parallax) and the scene editor ·
  [Image and video backgrounds](#image-and-video-backgrounds)
* [Commands and configuration](#commands-and-configuration)

## Five-minute quick start

1. Enable wallpapers in `%USERPROFILE%\.config\tessera\tessera.toml` (the service picks the
   change up immediately, no restart needed):

   ```toml
   [wallpaper]
   enabled = true
   default = "hello"
   ```

   Until the package exists, the desktop shows a dark grey fallback and
   `tesserac fx status` says `there is no wallpaper named 'hello'`.

2. Create the folder `%USERPROFILE%\.config\tessera\wallpapers\hello\` with a
   `wallpaper.toml`:

   ```toml
   description = "My first wallpaper"
   author = "me"

   [params.speed]
   type = "float"
   default = 1.0
   min = 0.0
   max = 4.0

   [params.tint]
   type = "color"
   default = "#3a7ca5"
   ```

3. Add `shader.hlsl` next to it:

   ```hlsl
   float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
   {
       float wave = 0.5 + 0.5 * sin(uv.x * 10.0 + time * speed);
       return float4(tint.rgb * wave, 1.0);
   }
   ```

   Save it: the wallpaper appears within about half a second. `time`, `uv` and the
   parameters `speed` and `tint` are provided by the generated preamble (below).

4. Keep editing. Every save of a `.toml`, `.hlsl`, `.png` or `.jpg` file in the package folder
   recompiles the shader and updates the desktop (hot reload). A mistake shows the fallback
   colour, and the compiler message (with your file's line numbers) appears in
   `tesserac fx status` and as a `shader-error` notification (`tesserac subscribe --fx`).

5. Tune parameters without touching the package:

   ```toml
   [wallpaper.params.hello]
   speed = 2.5
   tint = "#ff8800"
   ```

## Package layout

```text
wallpapers\
  hello\                 the folder name is the package name
    wallpaper.toml       manifest (effect.toml for RGB effects)
    shader.hlsl          pixel shader (name configurable with `entry`)
    noise.png            optional textures (PNG or JPEG), any sub folder
```

Packages are searched in these directories, highest priority first. The first package with a
given name wins, so a user package named `aurora` replaces the built-in one:

| Priority | Directory | Origin |
|---|---|---|
| 1 | every directory in `[wallpaper] directories` (wallpapers only) | user |
| 2 | `%USERPROFILE%\.config\tessera\wallpapers` (or `$TESSERA_CONFIG_HOME\wallpapers`) | user |
| 3 | `%ProgramData%\Tessera\wallpapers` (or `$TESSERA_MACHINE_HOME\wallpapers`) | machine |
| 4 | `wallpapers` next to `tessera-fx.exe` | machine |
| 5 | built into `tessera-fx.exe` | built-in |

A broken package never stops the others from loading: `tesserac fx wallpapers` lists it with
its error, and an invalid override still wins over the built-in of the same name (so you see
your own error instead of silently getting the original).

Rules for names and paths:

* Package names (folder names) have 1–64 characters from `a-z`, `0-9`, `_` and `-` and start
  with a letter or digit.
* Paths in the manifest (`entry`, texture paths) are relative to the package folder, use `/` or
  `\`, and may not contain `..`, `.`, empty components, drive letters, `:` or wildcard
  characters, or components ending in a dot or space. Symbolic links that point outside the
  package are rejected.
* `#include` is not supported: a package is a single shader file.

## Manifest reference

Unknown keys are errors (a typo is reported, not ignored), and every problem of a manifest is
reported at once.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `name` | string | folder name | Must equal the folder name if given. |
| `description` | string | `""` | One line, at most 1024 characters. Shown by `tesserac fx wallpapers`. |
| `author` | string | `""` | At most 256 characters. |
| `version` | string | `""` | Free form, e.g. `"1.0.0"`, at most 64 characters. |
| `entry` | path | `"shader.hlsl"` | The shader file. |
| `audio` | bool | `false` | The shader reads the `audio_*` inputs; enables system audio capture while the wallpaper is visible. |
| `mouse` | bool | `false` | The shader reads `mouse`. |
| `fps` | integer 1–240 | none | Frame rate cap. The wallpaper renders at `min([wallpaper] fps, fps)`. |
| `[params.<id>]` | table | | Up to 16 parameters, see below. Their order in the file is their packing order. |
| `[textures.t0]` … `[textures.t3]` | table with `path` | | Up to four PNG or JPEG textures bound to `t0`…`t3`. |

### Parameters

```toml
[params.speed]
type = "float"          # float | int | bool | color | vec2 | vec3 | vec4
default = 1.0           # required
min = 0.0               # optional; not for bool and color
max = 4.0               # optional; not for bool and color
step = 0.05             # optional, positive; a hint for user interfaces
label = "Speed"         # optional, at most 64 characters
description = "How fast the curtains drift"   # optional, at most 1024 characters
```

* The id (`speed`) becomes an HLSL `#define`, so it must be a lower case identifier
  (`[a-z][a-z0-9_]*`, at most 32 characters) that is not a preamble name (`time`, `params`,
  `samp`, `t0`, …), an HLSL keyword or type (`float3`, `sample`, …) or a common intrinsic
  (`sin`, `lerp`, …).
* `default` must lie within `min`..`max`. Numbers must be finite and at most `1e9` in
  magnitude; `int` values at most 2²⁴ (exactly representable as `float`).

| Type | `default` / override value | HLSL expression | HLSL type |
|---|---|---|---|
| `float` | number | `params[i].x` | `float` |
| `int` | integer | `((int)params[i].x)` | `int` |
| `bool` | `true` / `false` | `(params[i].x > 0.5)` | `bool` |
| `color` | `"#rgb"`, `"#rrggbb"`, `"#rrggbbaa"` or `[r, g, b(, a)]` in 0..1 | `params[i]` | `float4` (alpha in `.a`, 1 by default) |
| `vec2` | `[x, y]` | `params[i].xy` | `float2` |
| `vec3` | `[x, y, z]` | `params[i].xyz` | `float3` |
| `vec4` | `[x, y, z, w]` | `params[i]` | `float4` |

For vector types `min` and `max` are a single number (applied to every component) or one value
per component. `int` values are rounded, `bool` values snap to 0 or 1, colours are clamped to
0..1.

## The shader and its inputs

The entry point is fixed:

```hlsl
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
```

* `uv` runs from (0, 0) in the top-left to (1, 1) in the bottom-right corner of the wallpaper.
* `pos.xy` is the pixel position (pixel centres at `.5`) in the render target, whose size is
  `resolution`.
* The returned colour is written as is into an 8-bit swap chain and shown as sRGB (like
  ShaderToy): colours from the manifest (`"#ff8800"`) come out exactly as written; alpha is
  ignored.

The vertex shader is built in (a fullscreen triangle); a package only provides the pixel
shader. Shaders are compiled with `D3DCompile` for `ps_5_0` with
`D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_ENABLE_STRICTNESS`. Shaders of installed packages
(everything except the built-ins) are compiled in a separate process
(`tessera-fx --compile-shader`) limited to 30 seconds and 1 GiB of memory, so a pathological
shader (an `[unroll]` over tens of thousands of iterations) fails with an error instead of
stalling the service. The result is cached (compiled shaders on disk, errors in memory until
the service restarts), so this happens once per version of the file.

### The generated preamble

This is put in front of every shader, byte for byte (the `#define` lines depend on the
package; shown here for one `color` parameter named `color`):

```hlsl
// ---- tessera-fx preamble (generated; do not edit) ----
cbuffer Frame : register(b0)
{
    float time;                 // seconds since start (wraps every 4 h)
    float delta;                // seconds since the previous frame
    uint frame;                 // frame counter
    float2 resolution;          // render target size in pixels
    float2 mouse;               // cursor, 0..1 from the top-left (needs mouse = true)
    float audio_level;          // loudness 0..1 (needs audio = true)
    float audio_bass;           // 40-260 Hz, 0..1
    float audio_mid;            // 260-3600 Hz, 0..1
    float audio_treble;         // 3.6-16 kHz, 0..1
    float4 audio_bands[4];      // 16 log-spaced bands, see audio_band(i)
    uint monitor_index;         // monitor index (window manager order)
    float aspect;               // resolution.x / resolution.y
    uint workspace_index;       // workspace shown on this monitor
    uint workspace_count;       // workspaces of this monitor (0 = unknown)
    float workspace_changed;    // seconds since the last switch (86400 = never)
    float local_time;           // seconds since local midnight
    uint4 date;                 // year, month, day, weekday (0 = Monday)
    float4 params[16];          // package parameters (use the #defines below)
    float4 tessera_canvas_rect; // this surface in the canvas: offset xy, size zw
    float2 tessera_canvas_size; // canvas size in pixels (span = "desktop": all monitors)
};
Texture2D t0 : register(t0);
Texture2D t1 : register(t1);
Texture2D t2 : register(t2);
Texture2D t3 : register(t3);
SamplerState samp : register(s0);  // linear filtering, wrap addressing
float audio_band(uint i) { return audio_bands[min(i, 15u) >> 2][min(i, 15u) & 3u]; }
float2 tessera_canvas_pos(float2 uv) { return tessera_canvas_rect.xy + uv * tessera_canvas_rect.zw; }
float2 tessera_canvas_uv(float2 uv) { return tessera_canvas_pos(uv) / max(tessera_canvas_size, 1.0); }
#define canvas_rect tessera_canvas_rect
#define canvas_size tessera_canvas_size
#define canvas_pos tessera_canvas_pos  // canvas pixels of uv
#define canvas_uv tessera_canvas_uv  // 0..1 over the canvas
#define color params[0]  // float4
#line 1 "shader.hlsl"
```

The `#line` directive makes compiler messages refer to lines of *your* file. The four
`#define`s of the canvas names are short names for the `tessera_` names (see
[Canvas coordinates](#canvas-coordinates-seamless-across-monitors)); a short name your shader
declares itself is left out.

### Uniform reference

| Name | Type | Byte offset | Meaning |
|---|---|---|---|
| `time` | `float` | 0 | Seconds the wallpaper has been rendering, at any frame rate. Stops while it is paused and continues afterwards; wraps to 0 every 4 hours (14400 s, divisible by most loop lengths) to keep `float` precision. |
| `delta` | `float` | 4 | Seconds since the previous frame (0 after a pause). A gap much longer than the frame interval (a stall of the renderer) counts as at most `max(0.1 s, 2 frame intervals)`. |
| `frame` | `uint` | 8 | Frame counter (wraps at 2³²). |
| `resolution` | `float2` | 16 | Render target size in pixels (after `render_scale` and `max_render_height`). |
| `mouse` | `float2` | 24 | Cursor position relative to the wallpaper, 0..1 from the top-left; outside 0..1 while the cursor is on another monitor. 0 unless `mouse = true`. |
| `audio_level` | `float` | 32 | Overall loudness 0..1. 0 unless `audio = true`. |
| `audio_bass`, `audio_mid`, `audio_treble` | `float` | 36, 40, 44 | Averages of bands 0–4 (40–260 Hz), 5–11 (260 Hz–3.6 kHz) and 12–15 (3.6–16 kHz). |
| `audio_bands[4]` | `float4[4]` | 48 | 16 logarithmically spaced bands from 40 Hz to 16 kHz, four per element; read them with `audio_band(i)` (`i` = 0…15, clamped). |
| `monitor_index` | `uint` | 112 | Index of the monitor (window manager order; 0 with `span = true`). Useful to vary a wallpaper per monitor. |
| `aspect` | `float` | 116 | `resolution.x / resolution.y`. Multiply `uv.x` by it for round shapes. |
| `workspace_index` | `uint` | 120 | The workspace shown on this monitor (0-based, window manager order). With `span = true` and for RGB effects: the focused monitor's. 0 while the window manager is not running. |
| `workspace_count` | `uint` | 124 | The number of workspaces of that monitor; 0 while the window manager is not running (use it to tell "workspace 0" from "unknown"). |
| `workspace_changed` | `float` | 128 | Seconds since the shown workspace of that monitor last changed, counted in real time also while the wallpaper is paused; 86400 (one day, "long ago") before the first switch. `saturate(workspace_changed / 0.5)` is a half-second transition. |
| `local_time` | `float` | 132 | Seconds since local midnight (0–86399.999; follows daylight saving changes). `local_time / 3600` is the hour of the day. |
| `date` | `uint4` | 144 | The local date: `.x` year, `.y` month (1–12), `.z` day (1–31), `.w` weekday (0 = Monday … 6 = Sunday). |
| `params[16]` | `float4[16]` | 160 | Parameters in declaration order; use the generated `#define`s. |
| `canvas_rect` (`tessera_canvas_rect`) | `float4` | 416 | This surface in the canvas, in canvas pixels: offset (`.xy`) and size (`.zw`). See [Canvas coordinates](#canvas-coordinates-seamless-across-monitors). |
| `canvas_size` (`tessera_canvas_size`) | `float2` | 432 | The size of the canvas in canvas pixels. |

The constant buffer is 448 bytes; the offsets follow the HLSL packing rules and are verified by
the test suite (and were checked against the DXC reflection output). The canvas inputs were
added after `params`, so the offsets of the older members did not change.

### Canvas coordinates (seamless across monitors)

With `span = "desktop"` (see [Multiple monitors](#multiple-monitors-and-span-mode)) all monitors
share one *canvas*, and every monitor renders its own part of it. A shader that computes its
picture from canvas coordinates instead of `uv` continues seamlessly from one monitor to the
next: the pixels on both sides of the edge between two monitors are neighbouring canvas pixels,
and every monitor shows the same `time`. Two helpers of the preamble do the conversion:

* `canvas_pos(uv)`: the canvas pixel of the surface position `uv`.
* `canvas_uv(uv)`: the same as 0..1 over the whole canvas. `canvas_size.x / canvas_size.y` is
  the canvas' aspect ratio.

```hlsl
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float2 c = canvas_uv(uv);                                    // 0..1 over the canvas
    float2 p = (c - 0.5) * float2(canvas_size.x / canvas_size.y, 1.0);
    float wave = 0.5 + 0.5 * sin(p.x * 12.0 + time * speed);    // continues across monitors
    return float4(tint.rgb * wave, 1.0);
}
```

* Canvas pixels are physical pixels of the desktop (the definition is in
  [Multiple monitors](#the-desktop-canvas)). One render pixel is `canvas_rect.w / resolution.y`
  canvas pixels: more than one when `render_scale` or `max_render_height` lower the internal
  resolution. Anti-aliasing widths should use that instead of `1.0 / resolution.y`, as the
  built-ins do.
* Without the desktop canvas (`span = false` or `true`, every RGB effect, and a monitor that keeps
  its own picture) the surface is its own canvas: `canvas_rect` is `(0, 0, resolution)` and
  `canvas_size` is `resolution`, so `canvas_uv(uv)` is `uv` and `canvas_pos(uv)` is `pos.xy`. A
  canvas-aware shader therefore looks exactly as before in these modes.
* Shaders that use only `uv`, `pos`, `aspect` and `resolution` keep working everywhere; on the
  desktop canvas they draw a complete picture on every monitor, as with `span = false`.
* `mouse` stays relative to the surface; in canvas pixels the cursor is
  `canvas_rect.xy + mouse * canvas_rect.zw`.
* Keep per-pixel noise such as dithering on `pos.xy`: it needs no continuity, and the pixel grid
  is the render target's.
* Place patterns that should continue, such as stars in cells, on a grid of canvas pixels
  (`floor(canvas_pos(uv) / 3.0)`), not of render pixels: neighbouring monitors may render at
  different internal resolutions, and grids of render pixels would not line up at the edge.
* The canvas inputs and helpers are declared as `tessera_canvas_rect`, `tessera_canvas_size`,
  `tessera_canvas_pos` and `tessera_canvas_uv`; `canvas_rect`, `canvas_size`, `canvas_pos` and
  `canvas_uv` are `#define`s for them. Shaders written before these inputs existed may declare
  the short names themselves (a helper `float2 canvas_uv(float2)`, a global `canvas_size`, a
  parameter id): Tessera then leaves out that short name, so they compile as before, and the
  long name still reaches the input. A declaration in a list after a comma
  (`float2 a, canvas_size;`) is not recognised; write it on its own line. Parameter ids must not
  start with `tessera_`.

A wallpaper that reacts to workspace switches, for example a short brightening sweep:

```hlsl
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float3 base = lerp(float3(0.05, 0.06, 0.10), float3(0.10, 0.20, 0.35), uv.y);
    // A different hue per workspace, and a flash that fades out in 0.6 s after a switch.
    float hue = workspace_count > 0 ? (float)workspace_index / (float)workspace_count : 0.0;
    float3 accent = 0.5 + 0.5 * cos(6.2832 * (hue + float3(0.0, 0.33, 0.67)));
    float flash = 1.0 - saturate(workspace_changed / 0.6);
    float sweep = flash * smoothstep(0.15, 0.0, abs(uv.x - (1.0 - flash)));
    // Darker at night: local_time / 3600 is the hour.
    float daylight = 0.6 + 0.4 * sin(3.1416 * saturate((local_time / 3600.0 - 6.0) / 12.0));
    return float4((base + 0.15 * accent + sweep * accent) * daylight, 1.0);
}
```

## Parameters and configuration overrides

A parameter's value is resolved in three layers, each overriding the previous one:

1. the manifest `default`,
2. `[wallpaper.params.<package>]` — for every monitor showing that package,
3. `params` of the `[[wallpaper.monitors]]` entry of a monitor — only while that monitor shows
   the package the entry names.

```toml
[wallpaper]
enabled = true
default = "aurora"

[wallpaper.params.aurora]      # all monitors showing aurora
speed = 0.5
color_low = "#00ffaa"

[[wallpaper.monitors]]
monitor = 1                    # the second monitor (window manager order)
wallpaper = "aurora"
params = { intensity = 1.6 }   # only here
```

Every value is converted to the declared type and clamped to `min`/`max`. A value that cannot
be used (unknown id, wrong type, non-finite number) is ignored; the reason is listed under
`param_warnings` in `tesserac fx status`. Changing parameter values in `tessera.toml` updates
the running wallpaper without recompiling it. RGB effects take their overrides from
`[rgb] effect_params` (see [effects.md](effects.md)).

## Textures

```toml
[textures.t0]
path = "noise.png"

[textures.t2]
path = "img/stars.jpg"
```

* Up to four textures, PNG or JPEG (decoded with the Windows Imaging Component), at most 4096
  pixels per side and 32 MiB per file. Unused slots are bound to nothing (sampling returns 0).
* Textures are uploaded as RGBA8 with a full mip chain and sampled as stored (sRGB encoded, like
  the output), so a photo looks the same as in an image viewer when returned unchanged.
* Sample with the preamble's sampler (linear filtering, wrap addressing):
  `t0.Sample(samp, uv)`. For an exact texel use `t0.Load(int3(x, y, 0))`.
* Replacing a texture file reloads it (hot reload works for textures too).

## Audio

Set `audio = true` in the manifest and read `audio_level`, `audio_bass`, `audio_mid`,
`audio_treble` or `audio_band(i)`:

```hlsl
float bar = audio_band((uint)(uv.x * 16.0));
return float4(lerp(float3(0, 0.2, 0.4), float3(1, 0.3, 0.6), step(1.0 - uv.y, bar)), 1.0);
```

* The service captures what your speakers play (WASAPI loopback of the default output device,
  or of the one `[wallpaper] audio_device` names, see
  [Choosing the output device](#choosing-the-output-device)) and follows device changes.
  Nothing is recorded or stored.
* Capture only runs while a visible, unpaused package has `audio = true` (or a monitor shows an
  [audio widget](#widgets-an-audio-trace-like-a-heart-monitor)) and `[wallpaper] audio = true`
  (the default). Otherwise all audio inputs are 0.
* The values are normalized (automatic gain with a slow release, so quiet and loud music both
  use the full range), rise quickly and fall smoothly, and decay to exactly 0 in silence.

### Choosing the output device

By default the sound of the default output device is captured, and the capture follows when
Windows switches to another default device. To capture another device (say the music plays on
the headset while the speakers are the default), name it:

```toml
[wallpaper]
audio_device = "QuadCast"     # a part of the device name, not case sensitive; "" = default device
```

* The value is a part of the device's name as Windows shows it (Settings → System → Sound →
  Output, or the Sound control panel, e.g. `"Speakers (USB Audio)"`), or its full endpoint id
  (`{0.0.0.00000000}.{…}`). A full name or id wins over a part of a name: `"Speakers"` picks
  "Speakers" over "Speakers (USB Audio)"; otherwise the first active device whose name contains
  the text. Spaces around it are ignored.
* `tesserac fx status` shows the device that is captured (`audio.capture.device`) and the
  names of all active output devices (`audio.capture.devices`, while the capture runs); the log
  lists them as well whenever the capture starts. Copy a name, or a part of it, from there.
* It is **one setting for everything**: one capture feeds every audio reactive wallpaper, RGB
  effect and widget, so they all react to the same device.
* If no active output device matches (unplugged, misspelled), the default output device is
  captured instead: the status says so (`audio.capture.warning`) and the log has a warning, once
  until the device is found again. The device is checked every two seconds, so plugging it in
  switches back to it. A check that cannot list the devices, or cannot read a name for a
  moment, changes nothing: the capture only leaves the chosen device when it is no longer
  active.
* Changing `audio_device` restarts the capture at once.

## Mouse

Set `mouse = true` and read `mouse` (0..1 within the wallpaper). The wallpaper only renders
while it is visible, so the cursor is mostly seen over empty desktop areas. Without
`mouse = true` the value stays 0.

## Performance tips

**Measure, do not guess.** `tesserac fx status` reports per monitor `gpu_ms`, the GPU time of a
frame measured with Direct3D timestamp queries (averaged over about a second; it includes time
the GPU spent on other applications in between, so it is an upper bound), next to `fps`,
`target_fps`, `frame_ms` (CPU time of the render thread) and the internal `resolution`. The GPU
load of a wallpaper is about `gpu_ms × fps / 10` percent. The Windows Task Manager shows the
same as the "GPU" column of `tessera-fx.exe`.

Measured offscreen on a desktop GPU (GeForce RTX 2070 SUPER, one 1920 × 1080 frame; `cargo test
-p tessera-fx --release --lib bench_ -- --ignored --nocapture --test-threads 1` repeats this on
any machine): `gradient` and `plasma` 0.05 ms, `spectrum` 0.07 ms, `waves` 0.16 ms, `starfield`
0.18 ms, `aurora` 0.29 ms and `nebula` 0.40 ms, the same with the desktop canvas
(`span = "desktop"`). An image background costs 0.02 ms per drawn frame (a 4K picture covering
1080p) and nothing while it stands still. A 1080p H.264 video at 30 fps decoded on the GPU takes
0.1–1.4 ms of the render device's time per frame (it varies between runs) and 1–6 % of one CPU
core. Copying the frame and drawing it are about 0.1 ms of that (0.08–0.3 ms between runs);
the rest is work Media Foundation does on the same device, most likely converting the decoded
frames to RGB (the decoding itself runs on the GPU's video engine). Software decoding (no
Direct3D video support) costs far more CPU, so prefer H.264 or a codec your GPU decodes.

For other GPUs the following are estimates from the compiled shaders, not measurements.
`aurora`, the default, compiles to about
730 DXIL instructions per pixel (330 multiplications, 171 additions, 98 `frac`), roughly 600
operations after fused multiply-adds. At 1080p and its 20 fps that is about 25·10⁹ operations
per second: in the order of 10–15 % of an older integrated GPU (Intel UHD 620/630) and a few
percent of a current one (Iris Xe, Radeon 680M). Per pixel, `gradient` and `plasma` need about
a sixth of that, `nebula` about a fifth more (at 24 fps). Monitors above 1080p do not cost more
by default, because the render height is limited to 1080 pixels (`max_render_height`, below).
Please report measured `gpu_ms` values of your hardware; this section will list them.

* Keep loops short and constant (`[unroll]` small loops); built-ins stay below 64 iterations and
  use a few octaves of value noise. A pixel shader runs two million times per 1080p frame.
* Prefer `frac`, `sin`, cheap hashes and 1D noise over many octaves of 2D/3D noise.
* Cap the frame rate in the manifest (`fps = 15` for slow gradients) — fewer frames is the
  single biggest saving. Users can lower `[wallpaper] fps` further.
* `[wallpaper] render_scale = 0.5` renders at a quarter of the pixels and upscales with
  bilinear filtering; soft, blurry wallpapers (clouds, gradients) hide this well.
* `[wallpaper] max_render_height` (default 1080) caps the internal render height: a 4K monitor
  renders at 1920 × 1080 and is upscaled, which keeps the cost independent of the monitor
  resolution. Set it to `0` for native resolution (four times the cost at 4K) or lower it
  (`720`) on weak GPUs. It combines with `render_scale` (the smaller scale wins).
* Add a little dither noise (`(hash(pos.xy) - 0.5) / 255.0`) to dark gradients to avoid 8-bit
  banding; the built-ins show how.
* Use `audio = true` / `mouse = true` only when needed.

## Debugging shader errors

* `tesserac fx status` shows the current error per monitor (`error`) and the most recent one
  (`shader_error`), for example:

  ```text
  shader.hlsl(12,19): error X3004: undeclared identifier 'colour'
  ```

  Line and column refer to your file. Errors located in the generated preamble are labelled
  `generated preamble (line N…)` — usually a parameter id that clashes with something you
  defined yourself.
* `tesserac subscribe --fx` prints a `shader-error` notification for every new error, which is
  handy in a terminal next to the editor.
* While a package is broken the monitor shows a dark grey fallback colour; the service keeps
  running. Fix the file and save.
* Manifest errors (unknown keys, bad values, missing files) are listed by
  `tesserac fx wallpapers` under `error` and in the log
  (`%LOCALAPPDATA%\Tessera\logs\tessera-fx*.log`; `tesserac log` prints it).
* Compiled shaders are cached in `%LOCALAPPDATA%\Tessera\cache\shaders` (keyed by the exact
  source, so edits never hit a stale entry). The cache can be deleted at any time.
* To check a shader outside Tessera, prepend the preamble above (with your `#define`s) and
  compile with `fxc /T ps_5_0 /E main` or `dxc -T ps_6_0 -E main`.

## Protection against hanging shaders

A pixel shader that never finishes (a loop whose end depends on a parameter, `time` or audio)
keeps the GPU busy until Windows resets it after about two seconds (TDR): the whole screen
freezes and every application loses its GPU device. Running the same shader again would repeat
that, so the service guards against it:

* **Probe frame.** A new or changed shader first renders one frame into a 16 × 16 target, and
  the service waits for the GPU to finish it (without blocking anything else) before the shader
  is shown at full size. A probe that does not finish within 3 seconds or needs more than 100 ms
  of GPU time fails the shader.
* **Quarantine.** When the GPU device is lost, a shader is suspected if it was on probation, if
  it started within 15 seconds before a hang Windows attributes to Tessera
  (`DXGI_ERROR_DEVICE_HUNG`), or if it was running at two device losses within 10 minutes. The
  built-in wallpapers and effects are never suspected, and neither is anything when Windows
  reports a driver update or a removed adapter (`DXGI_ERROR_DEVICE_REMOVED`, or the adapter the
  device was created on is gone). A single suspect is blamed: it shows the fallback colour with
  the error `GPU timeout: …` in `tesserac fx status` (and a `shader-error` notification) and is
  not run again until its files change or you run `tesserac fx resume`.
* **One at a time.** When several shaders are suspected at once (typically the wallpaper and
  the effect, which start together), none is blamed yet: they start again one after the other,
  the others showing the fallback colour meanwhile. A shader that then runs for 15 seconds
  without a device loss is cleared; one that is suspected again is blamed. So the effect next to
  a hanging wallpaper keeps running. Waiting shaders are listed under `gpu.suspects`.
* **Pause after repeated losses.** Three device losses within 10 minutes that may have been
  caused by Tessera (hangs, resets and unknown causes; not driver updates or removed adapters)
  stop all GPU work for 10 minutes: the wallpaper windows are removed (Windows shows its normal
  wallpaper), the LEDs are switched off (except with `[rgb] source = "screen"`, which runs no
  package shaders), `gpu.disabled` in `tesserac fx status` says why and for how long, and a
  `gpu-disabled` notification is sent. GPU work resumes by itself afterwards (a `gpu-enabled`
  notification), earlier when the GPUs of the PC change (a driver update or a new adapter,
  noticed at the next display change), or right away with `tesserac fx resume` (or a restart
  of the service). If the device is lost again within 10 minutes after GPU work resumed, it
  stops again for twice as long (20 minutes, 40 minutes, … up to 4 hours), so a real hang loop
  costs one more reset per pause, at growing intervals; quarantined shaders stay quarantined.
* **No package shaders without a GPU.** Direct3D's software rasterizer (WARP, used in virtual
  machines or without a working GPU driver) has no timeout, so an endless loop would block the
  service forever. On WARP only the built-in wallpapers and effects run; installed packages show
  the fallback colour with an explanation.
* **Software rendering is throttled.** WARP renders on the CPU, so there wallpapers render at
  most 5 frames per second and at most 540 pixels high (scaled up to the monitor), and the RGB
  canvas at most 15 frames per second. When the hardware device could not be created (during a
  driver installation, for example), the service looks for a GPU again after a minute and at
  every display change, and switches back to it as soon as one is listed (if that ends on WARP
  again, the next look waits twice as long, up to 30 minutes).

`tesserac fx status` lists device losses (`gpu.device_losses`), quarantined shaders
(`gpu.quarantined`), suspects waiting for their turn (`gpu.suspects`) and whether WARP is used
(`gpu.software`).

## Built-in wallpapers

| Name | Description | Parameters |
|---|---|---|
| `aurora` (default) | Flowing aurora curtains over a starry sky and a mountain ridge (20 fps) | `speed`, `intensity`, `color_low`, `color_high` |
| `plasma` | Interfering sine plasma with a cosine palette | `speed`, `scale`, `saturation`, `brightness` |
| `waves` | Layered ocean swells under a dusk sky | `speed`, `amplitude`, `sky`, `color_far`, `color_near` |
| `starfield` | Four parallax layers of twinkling stars | `speed`, `density`, `tint` |
| `gradient` | Slowly rotating four-colour gradient; the cheapest (15 fps) | `speed`, `color_a` … `color_d` |
| `spectrum` | Audio spectrum bars or ring (`audio = true`) | `ring`, `bars`, `height`, `glow`, `color_a`, `color_b` |
| `nebula` | Domain-warped noise clouds that swirl in place at a steady brightness; the heaviest (24 fps) | `speed`, `scale`, `color_a`, `color_b`, `color_c` |

Their sources are in `crates/fx/assets/wallpapers/` and make good starting points: copy one
into your wallpapers folder under a new name and edit it. They all draw in
[canvas coordinates](#canvas-coordinates-seamless-across-monitors): with `span = "desktop"` they
continue seamlessly across the monitors, otherwise they look as they did before the canvas
existed.

## When wallpapers pause

A paused wallpaper keeps showing its last frame and is not rendered (its `time` stops; see the
uniform reference). The exception is a wallpaper that RGB devices follow
(`[rgb] source = "wallpaper"`): it keeps rendering into the small RGB canvas only, so the LEDs
keep animating while the desktop is covered (see [effects.md](effects.md)). While every
wallpaper is paused and the LEDs are off (session locked, displays off), the service renders
nothing and sends nothing; it only wakes up for the next scheduled wallpaper change, the end of
a GPU pause (see [Protection against hanging shaders](#protection-against-hanging-shaders)), a
Razer Chroma session's heartbeat every 5 seconds and, while the window manager is not running,
an attempt to connect to it every 5 seconds (a failed pipe open). A service started while the
session is locked
starts paused. Each rule can be switched off in `[wallpaper]`:

| Setting (default `true`) | Pauses |
|---|---|
| `pause_on_lock` | everything while the session is locked, the displays are off or the PC suspends |
| `pause_on_battery` | everything while running on battery |
| `pause_on_fullscreen` | the monitor of a fullscreen or borderless-maximized application (also exclusive fullscreen games); every monitor in presentation mode |
| `pause_when_covered` | a monitor whose visible workspace has tiled windows (or monocle), according to the window manager; without the window manager running, a monitor whose work area is completely covered by windows (checked once per second) |

`tesserac fx pause` pauses all wallpapers until `tesserac fx resume` or a restart (not saved).
The reason of every pause is shown in `tesserac fx status` (`pause_reason`) and announced as a
`paused` notification.

## Multiple monitors and span mode

Each monitor gets its own wallpaper window, rendered at that monitor's resolution and DPI.
Monitors are numbered like in the window manager (the `index` of each monitor in
`tesserac state`); without the window manager, by position (left to right, then top to
bottom). `tesserac fx status` lists the index, id and name of every monitor.

```toml
[wallpaper]
enabled = true
default = "aurora"             # monitors without an entry

[[wallpaper.monitors]]
monitor = 0
wallpaper = "starfield"
```

`[wallpaper] span` decides how wallpapers are laid out over several monitors:

| `span` | Windows | What the shader sees |
|---|---|---|
| `false` or `"monitor"` (default) | one per monitor | its monitor: every monitor shows a complete picture |
| `"desktop"` | one per monitor | its part of one canvas over all monitors (the [desktop canvas](#the-desktop-canvas)) |
| `true` | one over the bounding box of all monitors | the whole bounding box (`monitor_index` is 0, `resolution` the whole area) |

```toml
[wallpaper]
enabled = true
default = "aurora"
span = "desktop"               # one seamless picture over all monitors

[[wallpaper.monitors]]
monitor = 2                    # the vertical monitor on the side keeps a picture of its own
span = "monitor"
wallpaper = "starfield"        # optional: an entry may also set span alone
```

**`span = "desktop"`** is the way to let wallpapers flow from one monitor to the next. Every
monitor still renders only its own pixels, at its own resolution, `render_scale` and
`max_render_height`, and pauses on its own (fullscreen, covered); what changes is what it
renders:

* Shaders get the monitor's part of the canvas (`canvas_rect`, `canvas_size`, see
  [Canvas coordinates](#canvas-coordinates-seamless-across-monitors)). All built-in wallpapers use
  them, so aurora curtains, waves and nebulae continue across the edges. A shader that ignores
  them shows a complete picture on every monitor, as before.
* The monitors that show the same wallpaper share its `time`. It runs while any of them renders;
  a monitor that was paused (covered, fullscreen) continues at the others' time when it resumes,
  so the edges stay continuous. Their frames are rendered on a common grid (at the same moments),
  so both sides of an edge show the same instant.
* The layers of a [scene](#scenes-image-layers-with-parallax) lie on the whole canvas and follow
  the cursor over all of its monitors, so a layer that crosses an edge moves as one piece.
* `monitor_index`, `workspace_*`, the pause rules, schedules and per-monitor entries work per
  monitor as with `span = false`. Different monitors can show different wallpapers; only
  monitors that show the same one look continuous.
* [Widgets](#widgets-an-audio-trace-like-a-heart-monitor) stay on their monitor, as with
  `span = false`: their position is relative to it and the trace leaves it at its edge.
* The canvas follows the monitors: connecting or removing a monitor and changing a resolution,
  the scaling or the arrangement updates it within a moment.
* Cost: the same as `span = false` (each monitor renders its own pixels, gaps between monitors
  are not rendered). See [Performance tips](#performance-tips).

A `[[wallpaper.monitors]]` entry overrides `span` for its monitor: `span = "monitor"` keeps a
picture of its own (for example a portrait monitor on the side), `span = "desktop"` lets single
monitors share a canvas while `[wallpaper] span` stays `false`. The canvas is the bounding box of
the monitors that take part. An entry may set `span` alone, without `wallpaper`.

**`span = true`** is the original span mode, kept unchanged for existing configurations: one
window covers the bounding box of all monitors, including the gaps between them, and the shader
renders that whole area as one surface (at one DPI; it pauses only when every monitor is
paused). In this mode `--monitor` and per-monitor entries other than `monitor = 0` do not apply.
`"desktop"` gives the same seamless picture with less work and per-monitor pausing.

### The desktop canvas

The canvas uses *virtual desktop coordinates*: the coordinates of the Windows virtual screen in
physical pixels, as Windows arranges the monitors in its display settings.

* The origin is the top-left corner of the primary monitor; `x` grows to the right, `y`
  downwards. Monitors left of or above the primary monitor have negative coordinates.
* Every monitor is the rectangle Windows reports for it, one unit per physical pixel of that
  monitor whatever its scaling: a 4K monitor at 150 % is 3840 units wide. A rotated monitor is
  its rotated rectangle (a portrait monitor is taller than wide), addressed upright.
* The canvas is the bounding box of its monitors. Canvas pixels are physical pixels counted from
  its top-left corner; `canvas_uv` runs 0..1 over it.
* Gaps between monitors and monitors offset against each other are part of the canvas: the
  picture continues behind a gap, like behind the bezels, and a monitor that is lower than its
  neighbour shows the part of the canvas that lies there.

**Why physical pixels:** they are the coordinates in which Windows arranges the monitors, so
monitors that touch in the display settings share an edge exactly and the picture needs no
correction there (in scaled pixels, monitors with different scaling can overlap or leave gaps
that do not exist on the desk). A pixel of the canvas is also a pixel of the screen, so images
shown at their size stay sharp. The cost: on a monitor with a higher pixel density a pattern of a
fixed size in canvas pixels looks physically smaller than on its neighbour. The built-in
wallpapers place their stars on one grid of canvas pixels (`aurora` and `nebula`: cells of 3
canvas pixels; `starfield`: cells in fractions of the canvas height), so the stars continue
across an edge also when the neighbours render at different internal resolutions (a 1440p, 4K
or portrait monitor limited by `max_render_height` next to a 1080p one): the density stays the
same, and a star that falls on a render pixel larger than a canvas pixel is drawn that large. A
render pixel larger than a cell (more than 3 canvas pixels: a 4K monitor in software rendering,
a very low `render_scale`) shows a star when one of the cells starting in it has one, so none is
left out (it looks at up to 4 × 4 cells, enough up to 12 canvas pixels per render pixel).
Smoothed edges (the mountain ridge, wave and bar outlines) are sized in render pixels
(`canvas_rect.w / resolution.y` canvas pixels each), so they are equally sharp on every
monitor.

`tesserac fx status` shows the canvas of every monitor (`canvas.rect`: the canvas in virtual
desktop coordinates; `canvas.view`: the monitor's part in canvas pixels). These are the same
desktop pixels in which RGB devices are placed around the monitors
([rgb.md](rgb.md#placing-devices-on-the-desktop)); both use one definition,
`tessera_config::desktop_space`.

## Schedules and playlists

`[[wallpaper.schedule]]` entries change the wallpaper by the time of day, or rotate through a
playlist:

```toml
[wallpaper]
enabled = true
default = "aurora"

# Evenings and nights on every monitor: the calm starfield.
[[wallpaper.schedule]]
from = "20:00"
to = "07:00"                  # earlier than `from`: the range runs across midnight
wallpaper = "starfield"

# Daytime on the second monitor: a new wallpaper every 30 minutes, shuffled.
[[wallpaper.schedule]]
monitor = 1
from = "07:00"
to = "20:00"
playlist = ["plasma", "waves", "nebula", "gradient"]
interval_minutes = 30
shuffle = true
```

| Key | Type | Meaning |
|---|---|---|
| `monitor` | integer | Only this monitor (window manager order). Omitted: every monitor. With `span = true` the entries for monitor 0 (and those without `monitor`) apply. |
| `from`, `to` | `"HH:MM"` | Daily local time range, `from` inclusive, `to` exclusive, `"00:00"` to `"24:00"`. Set both or neither (neither = all day). |
| `wallpaper` | string | The wallpaper to show. |
| `playlist` | list of strings | Wallpapers shown in turn (instead of `wallpaper`). |
| `interval_minutes` | integer 1–10080 | How long each playlist entry is shown; required for a playlist with two or more wallpapers. |
| `shuffle` | bool | A new random order in every round (never the same wallpaper twice in a row at the boundary between rounds). Two wallpapers simply alternate, the only order without a repeat. |

How the wallpaper of a monitor is chosen, highest priority first:

1. a runtime choice (`tesserac fx wallpaper`),
2. the first `[[wallpaper.schedule]]` entry that applies to the monitor and whose time range
   contains the current local time,
3. the monitor's `[[wallpaper.monitors]]` entry,
4. `default`.

Playlists follow the wall clock, not the start of the service: with `interval_minutes = 60`
the wallpaper changes on the full hour, with 30 on the full and half hour, and every monitor
and every restart agrees on the current entry (the shuffled order is the same everywhere too).
Times are local and follow daylight saving changes and manual clock changes. A time the
clock skips when daylight saving time starts (02:30 when the clock jumps from 02:00 to 03:00)
takes effect at the jump. In the hour that repeats when daylight saving time ends, a change
is due the next time the clock shows its time, so changes happen in the first pass, and the
one after the last of them comes after the repeated hour. The service
sleeps until the next change instead of polling; `tesserac fx status` shows the entry that
chose each monitor's wallpaper (`schedule`, its index) and the seconds until the next change
(`next_schedule_change_s`). Parameters work as usual: `[wallpaper.params.<name>]` applies to
every scheduled wallpaper, and a `[[wallpaper.monitors]]` entry's `params` only while that
monitor shows the wallpaper the entry names.

## Scenes: image layers with parallax

A *scene* puts up to four images over a background (a wallpaper package, an image or a video,
see [below](#image-and-video-backgrounds)), for example a foreground with
transparency (a mountain ridge, branches, a skyline) over an animated sky. The images move a
little with the mouse, and layers that move by different amounts look three-dimensional
(parallax). A scene has a name and is used wherever a wallpaper name is: as `default`, in
`[[wallpaper.monitors]]`, in schedules and playlists, and with `tesserac fx wallpaper`.

```toml
[wallpaper]
enabled = true
default = "lake"                  # the scene below

[wallpaper.scenes.lake]
background = "aurora"             # a wallpaper package
params = { speed = 0.5 }          # parameters of the background (optional)

[wallpaper.scenes.lake.parallax]
strength = 0.03                   # a layer at depth 1 moves up to 3 % of the screen size
smoothing = 0.3                   # seconds to catch up with the mouse (0 = immediately)
invert = false                    # true: towards the cursor instead of away from it
x = true                          # follow horizontal mouse movement
y = true                          # follow vertical mouse movement

[[wallpaper.scenes.lake.layers]]  # drawn first: the back
image = "pictures/mountains.png"  # relative to the folder of tessera.toml
depth = 0.4                       # moves less: looks further away

[[wallpaper.scenes.lake.layers]]
image = 'C:\Users\me\Pictures\branch.png'
depth = 1.2
opacity = 0.9
scale = 0.6                       # 60 % of the size that covers the screen
offset = [0.3, 0.25]              # right of and below the screen centre
```

The easiest way to build a scene is the scene editor of the settings application (Wallpaper page,
**Scenes (parallax)** tab, see [settings.md](settings.md#scene-editor)): it shows a preview in
which the layers follow the mouse exactly like on the desktop, and image files can be dropped
onto it.

**Placement.** With `scale = 1` an image covers the whole screen like the Windows *Fill* mode
(aspect ratio kept, centred, cropped where it does not fit), and it is enlarged by
`2 × strength × |depth|` so that its edges never show, however far it moves. An overlay made for
the monitor's resolution (or, with `span = true` or `"desktop"`, for the size of all monitors
together) fits best. `scale` below 1 and `offset` place a smaller image anywhere; then the
background shows around it. With `span = "desktop"` the layers lie on the whole canvas and every
monitor shows its part of them.

**Movement.** The cursor position relative to the centre of the monitor (with `span = true` or
`"desktop"`: of all monitors) decides where the layers are: at the right edge, a layer at depth 1 is
`strength × width` to the left of its resting place (to the right with `invert = true`). While
the cursor is on another monitor, the layers there stay at the edge closest to it. `depth`
scales the movement per layer: 0 keeps a layer still, values above 1 move it more, negative
values move it the other way. The layers follow the cursor with exponential smoothing: after
`smoothing` seconds they have covered about two thirds of the way. Once less than 0.05 pixels
are left (or, with the longest smoothing on very wide spans, the last sub-pixel steps fall below
the precision of the position), the layers snap onto their place and stop.

A scene hides a wallpaper package of the same name everywhere that name is used (`default`,
`[[wallpaper.monitors]]`, schedules and playlists): the configuration check warns about scenes
named like a built-in wallpaper, and `tessera-fx` logs a warning for installed packages.

**Resource use.** The background renders at its own frame rate (and internal resolution, see
`render_scale` and `max_render_height`) into a texture, and the layers are drawn over it at the
monitor's resolution, so a 4K monitor gets sharp layers over a 1080p shader. While the mouse
moves, frames are drawn at `[wallpaper] fps`; once the cursor rests and the smoothing has
settled, only the background's own frames are drawn, and over a background that does not
change (an image, or a package showing the fallback colour) nothing is drawn at all: the surface
then only looks 15 times a second whether the cursor moved (reading the cursor position, no
GPU work). Layers that cannot move (`strength = 0`, both axes off or every `depth = 0`) do not
need the cursor: it is not read, and such a surface wakes once a second. The cursor is only read
while the wallpaper renders, i.e. while it is visible and not paused; the pause rules above
apply to scenes unchanged. The images are decoded once (PNG or JPEG, at most 8192 pixels
per side and 128 MiB), kept on the GPU with mipmaps, and loaded again when the file changes
(noticed the next time the service re-evaluates the wallpapers, e.g. when `tessera.toml` is
saved or the workspace changes).

**Problems.** A layer whose image is missing or cannot be decoded is left out: the configuration
check warns about missing files, and `tesserac fx status` names the scene of each monitor
(`scene`) and lists layers that cannot be shown (`layer_errors`). `[rgb] source = "wallpaper"`
samples the picture with its layers; while the wallpaper is paused, the LEDs follow the
background alone.

### Image and video backgrounds

The background of a scene can be an image or a video instead of a package. Layers, parallax and
widgets work over it as over a package:

```toml
[wallpaper]
enabled = true
default = "lake"
span = "desktop"                  # optional: one picture across all monitors

[wallpaper.scenes.lake]
background = { image = "pictures/lake.jpg", fit = "cover" }

[wallpaper.scenes.sea]
background = { video = 'D:\Videos\waves.mp4', fallback = "waves" }

[[wallpaper.scenes.sea.layers]]
image = "pictures/palm.png"
depth = 1.2
```

| Key | Default | Meaning |
|---|---|---|
| `image` | | An image file: PNG, JPEG, BMP, GIF (its first frame), TIFF or ICO, and WebP, HEIF, AVIF or JPEG XL where Windows has the codec (images are decoded by the Windows Imaging Component). At most 8192 pixels per side and 128 MiB. |
| `video` | | A video file Windows can play: MP4 with H.264 everywhere; HEVC, VP9 or AV1 with their codec extensions from the Microsoft Store. |
| `fit` | `"cover"` | `"cover"` (alias `"fill"`): fills the area, keeping the aspect ratio, cut off where it does not fit. `"contain"` (alias `"fit"`): the whole picture, `color` around it. `"stretch"`: fills the area exactly; the aspect ratio is not kept. `"center"`: at its own size (one picture pixel on one screen pixel), centred, `color` around it. `"tile"`: repeated at its own size from the top-left corner. |
| `color` | `"#000000"` | Around the picture (`contain`, `center`), behind transparent images, and while the picture cannot be shown and there is no `fallback`. |
| `fallback` | none | A wallpaper package shown while the picture cannot be shown (not while it loads). The scene's `params` are its parameters. |

Set exactly one of `image` and `video`. Paths are absolute or relative to the folder of
`tessera.toml`.

* **The area** a picture fills is its monitor, or with `span = "desktop"` the whole
  [desktop canvas](#the-desktop-canvas): the picture is placed once over all monitors, in
  physical pixels, and every monitor shows its part of it, so a panorama runs across the
  monitors and a rotated monitor shows the upright part that lies in its rectangle. With
  `"center"` and `"tile"` one picture pixel is one screen pixel on every monitor; tiles continue
  across the edges. `[[wallpaper.monitors]]` entries choose the monitors as usual.
* **Resolution.** Pictures are drawn at the monitor's full resolution; `render_scale` and
  `max_render_height` only apply to shader packages.
* **Images** are decoded once on a background thread, kept on the GPU with mipmaps, and drawn only
  when something changes: an image without moving layers or animating widgets costs nothing at
  all after its first frame (no timer, no GPU work). Replacing the file loads it again (noticed
  like the files of layers).
* **Videos** play in a loop without sound:
  * One decoder per video file, however many monitors show it: every monitor samples its part of
    the same frame.
  * Decoding runs on the GPU where possible (Media Foundation with the render device: frames
    stay on the GPU and are copied there, never through the CPU); otherwise in software (a driver
    without Direct3D video support, the software rasterizer), and the frames are uploaded.
    `tesserac fx status` says which (`decoder`).
  * Frames are drawn at the video's own rate at most (and at most `[wallpaper] fps`), and only
    when the decoder delivered a new one.
  * The video pauses with its monitors (see [When wallpapers pause](#when-wallpapers-pause)): it
    plays while any monitor that shows it renders. A paused video is not decoded (the decoder
    sleeps with three frames ready) and continues where it stopped.
  * Non-square pixels (anamorphic videos) and the padding decoders add (1080 rows decoded as
    1088) are corrected.
* **Loading.** While a picture is decoded or a video opened for the first time, the monitor keeps
  what it shows (the previous wallpaper, standing still), or shows `color` when it shows nothing
  yet; the `fallback` package is not shown meanwhile. If the monitor must be redrawn before the
  picture is ready (a new size, new layers), it shows `color` from then on. Files are only read
  on helper threads, never by the renderer or by the thread that decides what is shown, so a
  slow or unreachable network drive never stalls the other monitors, the widgets, the LEDs, the
  pausing or `tesserac fx` (only the cache of the built-in shaders under `%LOCALAPPDATA%` is
  read by the renderer, when it creates its GPU device). This includes the start: only the
  configuration file itself is read before the service runs (the configuration check of the
  start does not look for image and video files), and the wallpapers appear once the package
  directories are scanned (with a directory on a drive that is away, about 20 seconds later;
  the LEDs do not wait with a built-in effect or `source = "screen"`, an effect of your own or
  `source = "wallpaper"` does; switching the LEDs off or to such a source meanwhile turns them
  off at once). `tesserac fx wallpapers`, `fx effects`, `fx wallpaper <name>`
  and `fx effect <name>` wait up to 2 seconds for a scan, so a package installed just before
  is found. A replaced file is noticed by a helper thread the next time the plan
  is decided (a workspace switch, a pause) and then loaded again.
* **Problems.** For a missing file, a missing codec or a damaged file the `fallback` package (or
  `color`) is shown instead. The configuration check warns about missing files and unknown file
  types; `tesserac fx status` shows the background of each monitor (`background`: `kind`, `path`,
  `fit`, `state` = `loading`, `shown`, `playing`, `paused` or `failed`, `size`, `fps`, `decoder`,
  `error`) and the reason under `error`; a `media-error` notification names the file
  (`tesserac subscribe --fx`). A video that breaks while it plays (a damaged part of the file, a
  decoder reset, a network drive that went away) keeps its last frame and stands still (it costs
  nothing meanwhile), is reported the same way, and is opened again after 2 seconds, then after
  growing intervals up to 5 minutes, counted from each failure; a video that cannot be opened is
  retried the same way, and so is one that opens but breaks again after a short while (a damaged
  part of the file). It is reported (and logged as a warning) once per series; only once it has
  played for a minute does a later break start a new series, reported again.
* `[rgb] source = "wallpaper"` samples the picture. While the monitor is paused the LEDs keep its
  last frame (a paused shader package is rendered for the LEDs instead; a picture is not).

In the settings application the scene editor chooses the kind of background, the file
(**Browse…**), the fit, the colour and the fallback, and its preview shows an image with its fit
(see [settings.md](settings.md#scene-editor)).

## Widgets: an audio trace like a heart monitor

*Widgets* are drawn over the wallpaper (over the layers of a scene as well) on the monitors you
choose, at the monitor's full resolution. The first kind is the **audio trace**: a dot that
draws a line while music plays, like a heart monitor: the line jumps with the beat, travels
away from the dot and out over the edge of the screen, goes flat in silence and stops a few
seconds later. The second kind shows the **lyrics** of the playing song, word by word as they
are sung ([below](#widgets-lyrics)); seven more are **status tiles** of homelab systems
([below](#widgets-homelab-status-tiles)). Every `[[wallpaper.widgets]]` entry names its `kind`.

```toml
[wallpaper]
enabled = true

[[wallpaper.widgets]]
kind = "audio-trace"
name = "Pulse"                    # for the status and the settings app (optional)
monitors = [0]                    # indices, "primary" or names, like bar.monitors; omitted = all
position = [0.75, 0.5]            # the dot, as fractions of the monitor (right of the centre)
direction = "left"                # where the line travels: left, right, up, down or an angle
speed = 0.2                       # monitor widths per second: crosses the screen in 5 s
amplitude = 0.12                  # the tallest spike: 12 % of the monitor height
mode = "beat"                     # "beat": a heart beat per beat; "level": the loudness
band = "all"                      # what drives it: "all", "bass" (kicks), "mid" or "treble" (hi-hats)
sensitivity = 0.5                 # 0-1: higher reacts to weaker beats and draws taller pulses
jitter = 0.1                      # 0-1: unrest of the line with the loudness between beats
smoothing = 0.0                   # 0-1: calms the loudness of "level" and the jitter (1 = 0.5 s)
silence_threshold = 0.08          # below this loudness it is silence (0.08 ≈ -55 dBFS)
silence_timeout = 4.0             # seconds of silence until the line stops (1-30; 3-5 look best)
color = "#3dff8b"
thickness = 2.5                   # pixels at 100 % scaling (scaled with the monitor's DPI)
glow = 0.6                        # 0-1, 0 = no glow
dot_size = 8.0                    # diameter in pixels at 100 % scaling, 0 = no dot
dot_after_silence = "keep"        # after the timeout the dot stays ("keep"), "fade"s or "hide"s
opacity = 1.0
```

Apart from `name` and `monitors`, these are the defaults: `[[wallpaper.widgets]]` with
`kind = "audio-trace"` alone is a complete trace on every monitor. `enabled = false` hides a
widget without removing it. The **Widgets** tab of the settings application edits them with a
live preview ([settings.md](settings.md#widgets)).

**How the trace behaves.**

* The dot sits at `position`. While audio plays it records its displacement as points; these
  scroll away from the dot in `direction` at `speed` and are dropped once they are past the edge
  of the monitor. `direction` is `"left"` (the default), `"right"`, `"up"`, `"down"` or an angle
  in degrees, counterclockwise from right (`30` rises to the right).
* The dot records about 1000 points per monitor width, but at least 100 and at most 480 per
  second: at `speed` 0.1 to 0.48 exactly 1000, above that fewer, below that more. A line keeps
  at most 8192 points. A slow line that needs longer to leave the monitor (a low `speed`, a tall
  monitor or a dot far from the edge it runs to) is recorded less often instead, so that it
  always runs out over the edge. At the lowest `speed` of 0.01 that is every 10 to 13 ms on a
  landscape monitor with the dot on it, up to about every 22 ms with the dot outside it, and
  with the dot far outside a monitor turned upright up to about every 40 ms (16:9), 49 ms (21:9)
  and 70 ms (32:9, 1440 × 5120). Every corner of a pulse (dip, spike, overshoot, back on the
  baseline) gets a point of its own in place of the next regular one, so the spikes keep their
  full height at any rate; only the round wave after a spike and the unrest between beats are
  drawn more coarsely. The corners never make the line use more points than the regular rate
  allows: only when they come more often than the points (at 70 ms from about 3.5 beats a
  second on) does a dip, an overshoot or a return to the baseline go without a point of its own
  now and then; the spikes come first.
* The dot moves at a right angle to the direction, towards the top of the screen: up for a line
  that travels left or right, up and to one side for a line at an angle, and to the left for a
  line that travels exactly up or down (90° or 270°). Close to vertical the spikes therefore
  switch sides: at 89.9° they point (almost) left, at 90.1° (almost) right, and likewise around
  270°.
* `mode = "beat"`: every beat starts a heart beat pulse of 0.36 s: a small dip, a tall spike, an
  overshoot below the line, back to the baseline and a low, round wave. The spike reaches
  `amplitude × (0.3 + 0.7 × strength) × (0.5 + sensitivity)`, at most `amplitude`, where the
  strength of a beat compares it with the strongest beats of the last seconds (0–1); beats
  weaker than `(1 − sensitivity) / 2` make no pulse. Between beats the line is flat but for a
  little unrest that grows with the loudness (`jitter`).
* `mode = "level"`: the dot follows the smoothed loudness: `loudness × (0.5 + sensitivity)`
  times `amplitude` above the baseline.
* `band` chooses what part of the sound drives the line. `"all"` (the default) uses the overall
  loudness and the beat detection described below. `"bass"` (40–260 Hz), `"mid"` (260 Hz to
  3.6 kHz) and `"treble"` (3.6–16 kHz) use the level of that band for the level mode and the
  jitter, and pulse on the onsets the analysis finds in that part of the spectrum: every clear
  rise of its bands, without the rules for the beat described below. A band onset compares the
  levels of the analysis bands in it (about half an octave each) before the smoothing with the
  two analyses before (every 21 ms), so the slow decay of the band levels does not hide a
  hi-hat right after a snare drum. Each analysis band must rise beyond its own jitter in a
  steady noise (narrow bass bands by about 12 dB, treble bands by about 1.2 dB), bands more
  than 30 dB below the loudest one do not count (what rises there is the spill of a loud hit
  elsewhere), and the mean rise must exceed the running mean of the rises plus three
  deviations; at most one onset every 85 ms. The strength of an onset compares it with the
  strongest of that band in the last seconds, and as with `"all"` onsets weaker than
  `(1 − sensitivity) / 2` make no pulse.
  * `"bass"` pulses on kick drums, also on a kick drum under a held bass note; hi-hats do not
    reach it. A bass line of its own pulses only in part: the narrow bass bands need a large
    rise (with a plucked bass line on the off-beats, in synthetic tests 83 % of the kicks and
    37 % of the bass notes at the default sensitivity, 100 % and 63 % at 0.8), so the line then
    pulses unevenly on the kicks and some of the bass notes.
  * `"mid"` pulses on snare drums, claps and syllables, but also on whatever else rises in the
    mids: the click of a kick drum (in synthetic tests 73 % of the kicks without a snare at the
    default sensitivity, 27 % at 0.3, none at 0) and broadband hi-hats now and then (10 %).
    These pulses are lower than those of the snare; a lower `sensitivity` leaves them out.
  * `"treble"` pulses on the hi-hats (and on the noise of a snare drum). The strength of an
    onset is relative to the strongest of the band, and a snare drum with a hi-hat often sets
    it, so soft hi-hats come out weak: with hi-hats of varying velocity 62 to 81 % pulse at the
    default sensitivity (the off-beat ones alone 68 %), 41 to 78 % in music 20 dB quieter, but
    95 to 96 % at sensitivity 0.8. **For `band = "treble"` a `sensitivity` of 0.7 to 0.8 is
    recommended.** Very fast hi-hats are partly missed as well: sixteenths at 120 to 150 BPM
    74 to 93 % (85 to 88 % at 0.8), above about 175 BPM at most every second one. Very quiet
    music (26 dB below full scale) loses most hi-hats.
  * Measured with synthetic tracks at the default sensitivity (kick, snare on 2 and 4, eighth
    hi-hats of equal velocity, 120 BPM): `"bass"` 100 % of the kicks (also under a held bass,
    and 20 dB quieter), `"mid"` 100 % of the snares (also 20 dB quieter), `"treble"` 98 % of the
    eighth hi-hats (93 % 20 dB quieter); with a humanized kit (varying velocity, ±10 ms timing,
    128 BPM) `"bass"` and `"mid"` 100 %, `"treble"` 78 % (96 % at 0.8). No pulses between the
    hits, and none in steady noise, pink noise, a held bass, a chord, a crescendo, a gliding
    bass or a pure tone with vibrato at a band edge, at 30, 60 and 144 frames per second. The analysis is shared: one auto gain for all
    bands, and the onsets are found on the levels before it, so a band whose instrument is much
    quieter than the rest of the music still pulses as long as it rises clearly.
* `smoothing` (0–1, default 0) calms the loudness that `mode = "level"` and the jitter follow:
  an exponential smoothing with a time constant of `smoothing × 0.5` s (0.2 s at 0.4: two thirds
  of a jump after 0.2 s, 95 % after 0.6 s), the same at every frame rate. The beats of
  `mode = "beat"` are not delayed by it.
* **Silence**: as soon as the momentary loudness falls below `silence_threshold`, the dot glides
  back to the baseline and stays there; the line it draws is flat. The glide is exponential with
  a time constant of 0.12 s: two thirds of the way after 0.12 s, 95 % after about 0.36 s (when
  audio returns, the dot follows it again with 0.03 s).
* **Stopping**: after `silence_timeout` seconds of silence (4 s by default) no new line is drawn.
  The rest that is still visible travels out in its direction: with the defaults it is gone
  about 4 seconds later (0.75 monitor widths at 0.2 widths per second). The dot stays, fades out
  within a second or disappears at once (`dot_after_silence`).
* Only audio starts a line: when audio returns, a new line starts at the dot (it is not joined
  to the old rest). Raising `silence_timeout` does not bring a stopped line back.
* The line keeps real time at every `[wallpaper] fps` (1–240): long frames are simulated in
  steps of 50 ms.

With `band = "all"`, beats are found in the system audio by an onset detector, cheap and without
a tempo tracker:

* An onset is a moment in which the frequency bands get louder at once, compared with how much
  they rise otherwise; the low bands (40–260 Hz) count twice.
* The low bands must rise as well (by about 3 dB beyond the jitter of a steady sound): a kick
  drum or a bass note makes a beat, a hi-hat, a clap or a hiss alone does not. Off-beat hi-hats
  therefore do not double the pulses (except on a wrong beat grid, see below).
* The beat grid: the interval between the last two beats counts as the beat period if it is at
  least 0.27 s (at most about 220 beats per minute; above about 110 BPM this leaves out the
  eighth notes). Once an onset has come a whole number of periods (one to four) after a beat,
  the grid is confirmed, and from then on an onset on the grid makes a beat even if the low
  bands hardly rise (a kick drum under a held bass); without a bass part it must come within
  75 ms of the grid, so that a hi-hat a sixteenth before the beat does not count. A missed beat
  keeps the period.
* After a beat, the next onset within 0.32 s (and within 0.15 s in any case) only counts if it
  is clearly stronger (1.5 times), or if it comes one beat period after it. Such a beat is a hit
  between two beats (a kick drum on the "and") and sets no beat period. An onset with a bass
  part that is stronger than the last beat but not 1.5 times makes no pulse, but the beat grid
  moves to it. Steady sounds (noise, a held chord) and slow swells make none.

How well this follows the music, measured with synthetic tracks (share of the kicks or other
main hits that pulse; extra pulses are beats where the music has no main hit):

* **Works well** (one pulse per beat, no extra pulses): house or techno with a sidechained bass
  (93 %), drum and bass (98 %), boom bap (100 %), rock (every quarter note; a kick between two
  quarters is left out), a balanced mix even with loud hi-hats (100 %), soft chords without
  drums (100 %).
* **Kick under a held bass** (no sidechain), house at 128 BPM with claps on 2 and 4: 79 % with
  the kick as loud as the bass, 69 % at 6 dB under it, 59 % at 9 dB or more under it. The
  missing pulses are left out; there are no extra ones. The beat grid helps where a clap, a
  snare or a hi-hat comes with the kick; a kick under a held bass without such a hit pulses
  about half the time or less (a similar track at 120 BPM: with claps 75 % with the kick as
  loud as the bass and 58 % at 6 dB under it, without claps 50 and 31 %).
* **Off-beat bass** (trance, some house): a bass on the off-beats that is about as strong as the
  kick (4 dB under it, with a hi-hat on top) takes the beat: the line pulses in tempo, but on
  the off-beats, half a beat after the kicks. With a quieter bass (9 dB under the kick) 56 % of
  the kicks pulse, and a few off-beats in between.
* **Syncopated hip-hop** (trap in half time): two thirds of the 808s pulse. A hit less than
  0.32 s before the downbeat takes the downbeat's place, and a clap without a bass part only
  pulses when it lands on the beat grid, which in trap it does not. The sixteenth hi-hats of
  the synthetic trap track make no extra pulses (120–160 BPM). A triplet hi-hat roll right
  before the downbeat still does at about 130 BPM: its last hi-hat pulses just before the 808,
  1.7 times in 10 s, a double pulse.
* **Slow pop and hip-hop** with eighth-note hi-hats and a kick on the "and" of 3: from about
  100 BPM on the hi-hats make no extra pulses (pop at 100, 108 and 120 BPM). Below that the kick
  on the "and" and the snare after it are about 0.32 s or more apart and make the eighth note
  the beat period; an off-beat hi-hat on that grid then pulses now and then. In synthetic pop
  at 70–95 BPM that is about 2 to 9 extra beats per 10 s, depending on how loud the hi-hats are
  and on the track (on average 3 to 5); these beats are weak, and at the default `sensitivity`
  on average only about 1 to 4 of them are drawn (up to 8 in single tracks). A bass line in
  eighth notes also pulses between the beats up to about 100 BPM, as a bass note does anywhere
  (up to about 10 extra beats per 10 s).
* **Other syncopated patterns**: reggaeton (dembow, 95 BPM) about 2 extra pulses per 10 s on
  hi-hats on the grid; a breakbeat with a kick a sixteenth before the snare about 1 extra pulse
  per 10 s, and 3 to 5 times in 10 s two pulses close together (the kick and the snare, at
  120–135 BPM).
* **Tempo changes**: after an abrupt change (a DJ cut from 128 to 100 BPM or back, or to
  174 BPM) one extra pulse may come in the first two seconds, possibly right before a beat
  (a double pulse); after that the grid follows the new tempo.
* **Quiet passages**: the minimum rise is absolute, so very quiet music pulses less: with the
  sidechained house track 20 dB quieter 83 % of the kicks pulse, 30 dB quieter 41 %, 35 dB
  quieter hardly any.
* **Speech**: a voice pulses on some syllables, 0.7 to 2.2 times a second (3 to 3.5 without
  the rules above); a voice over quiet music adds about 8 pulses per 10 s. A fast tremolo or a
  rhythmic noise pulses with it.
* **When the pulses do not match the music** (trap, trance with an off-beat bass, slow songs
  with busy hi-hats), `mode = "level"` (with some `smoothing`) lets the line follow the
  loudness instead. `band = "bass"` keeps hi-hats and claps out, but with an off-beat bass line
  it pulses unevenly on the kicks and part of the bass notes (see `band` above), so it is no
  cure for an off-beat bass. For slow songs
  with busy hi-hats a lower `sensitivity` helps as well: their extra beats are weak, and at 0.3
  hardly any of them are drawn (0 to 4 per 10 s), for some missed beats (in synthetic pop at
  70–95 BPM up to 17 percentage points fewer hits than at 0.5, at 98 BPM up to 22). For trap
  and an off-beat bass it does not help: there the extra beats are as strong as the right ones.
* The analysis runs once per 21 ms of audio; a beat appears on the screen about one to two
  frames later.

**Resource use.**

* The line is drawn on the GPU as segments with round ends, anti-aliased, with the glow;
  segments that run straight (within a quarter of a pixel) are merged into one. They go into a
  coverage texture (two bytes per pixel, as large as the largest monitor area with a widget,
  kept while a widget draws anything), which is then coloured and blended over the frame. Only
  the rectangle the line and its glow cover is drawn and blended. It is also the only part
  cleared if the graphics driver supports Direct3D 11.1 (`ClearView`); otherwise the whole
  coverage texture is cleared every frame.
* The glow reaches `(8 + thickness) × scale` pixels beyond the line (`scale` = the monitor's DPI
  scale). The preview of the settings app uses the same formula with the DPI of the monitor it
  stands for, scaled down to the preview's size.
* While the line moves (audio plays, or the rest is still running out), the monitor is
  composited like a scene: the wallpaper package renders into a texture of the monitor's size at
  its own rate, and every frame at `[wallpaper] fps` copies it to the screen and draws the line
  over it (a full screen pass per frame).
* Once the line is gone, the monitor returns to the plain path: the package renders straight to
  the screen at its own rate, with the dot of `dot_after_silence = "keep"` drawn over each frame
  (no texture, no extra pass). Only a monitor whose background is drawn less than 15 times a
  second (a static fallback colour, a slow package) stays composited and looks 15 times a second
  whether audio plays again (no GPU work).
* Widgets pause with their wallpaper (fullscreen, lock screen, battery, covered, `tesserac fx
  pause`) and never keep it from pausing; after a pause the line continues where it was. Audio
  capture runs while an unpaused monitor shows an audio widget and `[wallpaper] audio = true`.
* With `span = true` a widget is drawn in the area of every monitor it applies to; with
  `span = "desktop"` every monitor draws its own widgets, as with `span = false`.
* `[rgb] source = "wallpaper"` samples the wallpaper without its widgets.

**Problems.** Without an audio device the line stays flat, runs out and the widget waits. To
react to another output device than the default one, set `[wallpaper] audio_device` (see
[Choosing the output device](#choosing-the-output-device)). With
`[wallpaper] audio = false` the widget never draws a line and does not look for audio at all;
the status (`audio_problem`) and the Widgets tab of the settings application say so. `tesserac fx status` lists the widgets of every monitor
(`widgets`: `name`, `kind`, `state` = `drawing`, `silent`, `stopped`, `idle` or `paused`, the
number of `points`, and `audio_problem` when there is no sound to react to). After a device loss
or a monitor change the widgets are drawn again like the layers of a scene.

## Widgets: lyrics

A widget of `kind = "lyrics"` shows the current line of the song that plays (any player that
reports to the Windows media session, like Spotify, a browser or foobar2000), built up word by
word as it is sung: a word appears once it is sung. It uses the same synchronized lyrics as the
bar's [lyrics widget](bar.md#lyrics-05-s): a local `.lrc` file from `lyrics_dir`, else the
cache in `%LOCALAPPDATA%\Tessera\lyrics`, else [LRCLIB](https://lrclib.net) when `online` is on.

```toml
[[wallpaper.widgets]]
kind = "lyrics"
monitors = ["primary"]            # omitted = every monitor
position = [0.5, 0.82]            # the anchor of the text, as fractions of the monitor
align = "center"                  # the lines start ("left"), are centred on ("center") or end ("right") there
font_family = "Segoe UI"          # any installed font; empty or omitted = Segoe UI
font_size = 32                    # pixels at 100 % scaling (8-160), grows with the monitor's DPI
max_width = 0.6                   # the widest line, as a fraction of the monitor width (0.1-1.0)
color = "#ffffff"
shadow = true                     # a soft dark shadow, readable on bright wallpapers
last_word = "stay"                # "break-off": once sung, the last word breaks off and falls away
opacity = 1.0
offset_ms = 0                     # positive: every word later; negative: earlier (-10000-10000)
online = true                     # look lyrics up on LRCLIB (sends title, artist, album, length)
lyrics_dir = 'D:\Music\Lyrics'    # .lrc files named "Artist - Title.lrc" or "Title.lrc" (optional)
reveal = "word"                   # "word": word by word; "line": each line whole from its start
fallback = "title"                # without synchronized lyrics: artist and title, dimmed; "hide": nothing
```

Apart from `monitors` and `lyrics_dir`, these are the defaults: `kind = "lyrics"` alone is a
complete widget on every monitor. `position` and `color` are shared with the audio trace but
have defaults of their own for lyrics (the lower centre, white). Keys of the audio trace
(`speed`, `glow`, …) are not read by a lyrics widget and vice versa; the configuration check
warns about them.

**What it shows.**

* The line that is sung; with `reveal = "word"` the whole line is laid out and only its sung
  words are drawn, so every word appears where it stays and the line does not move while it
  builds up. `offset_ms` corrects players whose reported position is ahead of or behind what you
  hear. Without word time stamps in the lyrics the word times are estimated.
* With `last_word = "break-off"`, the last word of every line breaks off once it has been sung
  (when its time is over, for lyrics with word time stamps their end stamp; a line that ends less
  than 0.25 s before the next one, or only where it starts, breaks 0.25 s before it, but not
  before half of its last word's time): it tips over at the corner where it joined the line (on the side the rest of the line
  is, the right one in right-to-left text), sags, comes loose and
  falls away turning, fading out within 1.2 seconds, while the rest of the line stays until the
  next one. A word that is still falling when the next line comes keeps falling. The last word is
  what follows the line's last space, so a line of one word, like `♪` and artist and title, stays
  whole. A line that is already over when the widget starts showing it (after a pause or a
  change of the settings) shows without its last word, nothing falls.
* `♪` in a music break (before the first line, on empty lines, and once a line is sung and the
  next is still far away) and for an instrumental track.
* While a song has no synchronized lyrics, while they are looked up and when they cannot be
  fetched: artist and title, dimmed (`fallback = "title"`), or nothing (`fallback = "hide"`).
* Nothing while nothing plays: without a media session, without a track and while the song is
  paused.

**Layout.** The text is vertically centred on `position`; horizontally the lines start there,
are centred on it or end there (`align`). A line wider than `max_width` wraps onto a second
line; one that does not fit on two lines is drawn smaller, down to half of `font_size` (beyond
that it wraps further). Text near an edge is moved inside the monitor. The font is drawn
semi-bold.

**Privacy.** LRCLIB is asked only when no local file and no cached copy has the lyrics, and only
with `online = true`: the request sends the title, artist, album and length of the playing track
to lrclib.net. Answers (also "no lyrics" and "instrumental") are cached; deleting the cache
folder is always safe. The bar's lyrics widget and this one share the cache but read the media
session on their own: while both are in use, each asks LRCLIB once for a new track (a retry
uses an answer the other one has cached meanwhile).

**Resource use.**

* One lyrics source runs in the wallpaper service while at least one enabled lyrics widget is
  planned on a monitor, shared by all of them (one result per distinct `offset_ms`, `online` and
  `lyrics_dir`). It reads the media session twice a second while a song plays (every 2 s
  otherwise), sleeps until the next word in between, and pauses with the widgets' monitors
  (fullscreen, lock screen, battery, covered, `tesserac fx pause`). Audio capture is not needed.
* The text is laid out with DirectWrite and rasterized into a bitmap in memory, with the shadow
  blurred on the CPU, only when it changes (a word, a line, a setting, the monitor's scale); the
  picture is uploaded as a texture of its own size. Every frame draws it as one textured
  rectangle over the wallpaper; a still wallpaper (an image, the fallback colour) draws one new
  frame per word and nothing in between. Lyrics make a monitor composite like a scene only while
  a word that broke off falls (`last_word = "break-off"`, 1.2 seconds per line, at
  `[wallpaper] fps`): the word is rasterized once, as a picture of its own, and every frame draws
  it turned and moved.
* After a device loss the pictures are rasterized and uploaded again; on the WARP software
  rasterizer they look the same.

**Problems.** The bar's lyrics widget and the wallpaper widget work independently; both may run
at the same time (each program reads the media session itself; they share the cache). Lyrics
that run ahead or behind: set `offset_ms`. `tesserac fx status` lists a lyrics widget with
`kind = "lyrics"` and `state` = `drawing` (it shows text), `idle`, `paused` or `unavailable`
(the text cannot be drawn; `problem` says why, for example a missing text shader or a picture
that could not be made).

## Widgets: homelab status tiles

Seven kinds of widget show a system of the homelab as a small tile, the way the info bar of the
homepage does: `kubernetes` (a cluster), `glances` (a host), `crontab-ui` (cron jobs),
`backup-ui` (backups), `gatus` (uptime), `argocd` (Argo CD) and `komodo` (Docker stacks). Every
tile is a widget of its own: each has its own `position`, `monitors`, size and colour, so the
tiles can sit anywhere on any monitor, in any order. A click on a tile opens the system in the
browser.

**Look.** A tile looks like a group of the info bar, straight on the wallpaper with no card
behind it: the icon of the system on the left, the figures in columns of two to four rows (a
value, a grey tag at the right such as the mount or *synced*, and a thin bar under figures with
a share), and the name centred below. Columns are 104 pixels wide; between two columns of a tile
runs a short thin line (24 pixels at 1.0, centred), so that it reads as a part of the tile and
not as the border between two tiles. As on the homepage, the tiles of a monitor (of all monitors
when one wallpaper spans them) are all as tall as the tallest one (a host with three disks:
three rows) and centre their figures in that height, so that the names line up; with two rows a
tile is 78 pixels tall at 1.0. The preview in the settings app lays every tile out with example
figures of two rows. `crontab-ui` lists its jobs in one wider column (time, then name). Without an answer
from Longhorn, `kubernetes` says *no data* in yellow there. Bars and values turn yellow or red
at `warn_at` and `critical_at`; names of what is down or failed are red.

```toml
# The cluster: CPU, memory and Longhorn storage, nodes that are not ready.
[[wallpaper.widgets]]
kind = "kubernetes"
name = "k3s"                                    # the title of the tile (default: see below)
url = "https://k3s.example.internal:6443"       # the API server
# token: empty reads apps/server/k3s/api-tessera/TOKEN (from the name; without one from the
# host of url), a service account that may read nodes and metrics
monitors = ["primary"]
position = [0.02, 0.05]                         # fractions of the monitor
anchor = "top-left"                             # which point of the tile sits at position

# A Docker host with Glances (API v4): CPU, memory and its disks.
[[wallpaper.widgets]]
kind = "glances"
name = "vm-docker-01"
url = "http://vm-docker-01.example.internal:61208"
mounts = ["/", "/data"]                         # omitted: every real disk (at most four)
position = [0.02, 0.17]

[[wallpaper.widgets]]
kind = "backup-ui"
url = "https://backup.example.internal"         # basic authentication from the standard entries, if they exist
position = [0.98, 0.05]
anchor = "top-right"

[[wallpaper.widgets]]
kind = "argocd"
url = "https://argocd.example.internal"         # token: apps/server/argocd/api-tessera/TOKEN

[[wallpaper.widgets]]
kind = "komodo"
url = "https://komodo.example.internal"
api_key = "vault:apps/server/komodo/api-reader#API_KEY"   # another Vault field than the standard one
api_secret = "vault:apps/server/komodo/api-reader#API_SECRET"
```

The other keys and their defaults:

| Key | Default | Meaning |
|---|---|---|
| `name` | Crontab, Backups, Gatus, Argo CD, Komodo; `kubernetes`, `glances`: the first part of the host of `url` (`vm-docker-01`) | The title of the tile. |
| `link` | the `url` (`kubernetes`, `glances`: none) | The page a click opens; `""` opens nothing. |
| `refresh` | `15` | Seconds between two requests (5–3600). |
| `warn_at`, `critical_at` | `85`, `95` | From this load in percent on, bars and values turn yellow or red (`kubernetes`, `glances`, `backup-ui`). |
| `scale` | `1.0` | The size on top of the monitor's scaling (0.5–3.0); at 1.0 and 100 % a tile with one column is 136 pixels wide, with two 252 (`crontab-ui` 214). |
| `color`, `opacity` | `#e2e8f0`, `1.0` | The colour of text, icons and bars (bars at half, their tracks at a fifth of it), light like the info bar on a dark wallpaper; a dark one such as `#1e293b` suits a light wallpaper. Yellow and red stay as they are. `opacity` is that of the whole tile. |
| `language` | `"auto"` | The labels: German when Windows shows German, else English; `"de"` or `"en"`. |
| `username`, `password` | none (`backup-ui`, `crontab-ui`: the standard entries) | HTTP basic authentication, for a tile behind a proxy that asks for it. |
| `longhorn` | `true` | `kubernetes`: the free space of Longhorn on the right. |

**Credentials.** The configuration never holds a secret. A credential field is left empty (the
usual case: the tile reads its *standard entry*) or names where the secret is kept:

| Reference | Read from |
|---|---|
| empty | the standard entry of the kind (table below) |
| `"vault:<mount>/<path>#<FIELD>"` | the Credential Manager entry `<mount>/<path>/<FIELD>`: the field of Vault that Castellan copies there (`vault:apps/server/argocd/api-tessera#TOKEN` reads `apps/server/argocd/api-tessera/TOKEN`) |
| `"credman:<name>"` | any generic credential of the Windows Credential Manager, by its name; a name under the naming rule, `apps/<path>/<FIELD>` (first segment exactly `apps`, at least three segments, the parts valid as for `vault:`), counts as `"vault:apps/<path>#<FIELD>"` (below) |
| `"env:<NAME>"` | an environment variable |

Tessera never asks Vault itself: every reference is read from the Windows Credential Manager of
the user (or the environment), at every request. The names follow the rule all Latinum
applications share: the Vault field `<mount>/<path>#<FIELD>` is the generic credential
`<mount>/<path>/<FIELD>` with the user `latinum` and the value as the password (UTF-16LE, read
as UTF-16LE or UTF-8; a line ending at the end is dropped). Mount, path segments and field are
letters, digits, `_`, `.` and `-` (path: 1–8 segments; field: at most 64 characters).

The standard entries (Vault mount `apps`):

| Kind | Field → entry | Without the entry |
|---|---|---|
| `argocd` | `token` → `apps/server/argocd/api-tessera/TOKEN` | the tile shows *entry "…" missing* |
| `kubernetes` | `token` → `apps/server/<name>/api-tessera/TOKEN` (`<name>`: the `name` written for the tile, else the name it shows from its address, the first part of the host of `url`; with an IP address and no name, or a name that is not a single path segment, there is no standard entry: the tile asks without a token, the configuration check warns and the empty field says *give the tile a name*) | the tile shows *entry "…" missing* |
| `komodo` | `api_key` → `apps/server/komodo/api-tessera/API_KEY`, `api_secret` → `…/API_SECRET` | the tile shows *entry "…" missing* |
| `gatus` | `token` → `apps/server/gatus/api-tessera/TOKEN` | asked without authentication |
| `backup-ui`, `crontab-ui` | `username` → `apps/server/<kind>/api-tessera/USERNAME`, `password` → `…/PASSWORD` (a user written in the file as plain text is used as it is) | asked without authentication while both fields are empty; with one of them written, the tile shows *entry "…" missing* for the other |
| `glances` | none | — |

A written field always wins: a `token`, or a `username` with a `password`, replaces the
standard authentication of the kind. A `username` or a `password` written alone takes the other
half from its standard entry, and then that entry is needed: without it the tile names it
instead of dropping the written field and asking without authentication. Empty fields are never
filled in the file; the settings show the Vault field of the standard entry as the placeholder of
the empty field (*Default: apps/server/argocd/api-tessera#TOKEN*; the entry's name with `/`
appears only under **System › Credentials**). An entry whose value is empty (or only white space or a line ending) counts as
missing, on the tiles as in the settings.

When an entry is missing that a tile needs, the tile says *entry "…" missing* with its name (in
the tile's language), and `tesserac fx status` gives the uniform text of the Latinum
applications, in English like the rest of the status: *The entry
"apps/server/argocd/api-tessera/TOKEN" is missing from the Windows Credential Manager. Castellan
creates it from Vault (apps/server/argocd/api-tessera#TOKEN); without Castellan, store it by hand
under Settings › Credentials.* Tessera has this long text in English only: the status, the log
and the settings are English throughout, and a tile has room only for the short form, which
follows its `language`.

**The app list for Castellan.** So that Castellan knows which entries to create, Tessera keeps
its app list in `%LOCALAPPDATA%\Latinum\credentials\tessera.json` (format 1, app `tessera`,
UTF-8 without byte order mark): one entry for each credential that the enabled tiles read from a
standard entry, a `vault:` reference or a `credman:` name under the naming rule (on a wallpaper
that is switched on), and always the token of the automatic updates (`latinum/github/releases`
from `apps/extern/github/latinum-releases-read#TOKEN`). A `credman:` name under the rule
(`credman:apps/server/k3s/api-reader/TOKEN`) counts like the `vault:` reference it stands for
(`vault:apps/server/k3s/api-reader#TOKEN`): it is read from that entry, listed with that Vault
field, a missing entry gets the same text, and it conflicts like a `vault:` reference; one that
is exactly the field's standard entry counts as the empty field. Another name under `apps/`
(another case, too few segments, or the Vault field as the empty field shows it,
`apps/<path>#<FIELD>`) is refused with a message that names both forms that work: it would name
an entry Castellan never fills. Other `credman:` names and `env:` references are not listed: Tessera cannot know where their values come from. The daemon writes the list at its start
and after every configuration it applies (a refused configuration leaves it as it is), only when
its content changes, atomically (a temporary file in the same folder, then a rename; one more
attempt after a failure); errors are only logged. A list that still could not be written is
tried once more after 5 seconds and again after the next configuration the daemon applies, even
when its content is the same; there is no loop of attempts. The entries are sorted by name (ordinal), at
most 128 entries and 64 KB (the entries at the end are left out and logged, never the update
token). Two fields whose entries differ only in upper and lower case are refused by the
configuration check (the Credential Manager does not tell them apart), and so is a field that
names the update token's entry. Castellan creates the entries from Vault when its automatic sync
is switched on there; without Castellan, store a value under **System › Credentials** in the
settings (see [settings.md](settings.md#credentials)). The list holds names and Vault paths,
never values; it needs no protection of its own, because whoever can change it runs as the same
user and could read the Credential Manager directly, and what Castellan copies stays limited by
the Vault policy of its role ([SECURITY.md](../SECURITY.md#credentials)). The Stream Deck plugin,
which also shows tiles that are not enabled, keeps a list of its own,
`tessera-streamdeck.json` beside it ([streamdeck.md](streamdeck.md#credentials)).

Configurations that use `credman:` or `env:` keep working unchanged. An address with a user and
password in it (`https://user:pw@…`) is refused, for `url` and for `link`. Tessera never logs a
secret and never shows it in an error or in `tesserac fx status`; a request never follows a
redirect, so a token cannot reach another server.

**What each tile asks.** All requests only read:

| Kind | Requests | What it shows |
|---|---|---|
| `kubernetes` | `/api/v1/nodes`, `/apis/metrics.k8s.io/v1beta1/nodes`, the Longhorn nodes | CPU of all nodes and free memory (bars: CPU and memory in use); right: free Longhorn space and nodes not ready (red) |
| `glances` | `/api/4/cpu`, `/api/4/mem`, `/api/4/fs` | CPU and free memory; right: the free space of each disk with its mount (*no data* in yellow without disks) |
| `crontab-ui` | `/api/upcoming?limit=50` | three jobs with their time: those that failed or were missed first (in red, however late they run next), then the next ones, sorted by time |
| `backup-ui` | `/api/summary` | jobs on schedule of all (like backup-ui: red with an overdue job, yellow with a warning or a job without data) and the overdue jobs or the last success; right: the fullest target and the warnings, with the sources without documentation as the tag |
| `gatus` | `/api/v1/endpoints/statuses` | endpoints up; the names of those down in red, else *all ok* with the mean response time |
| `argocd` | `/api/v1/applications` (names, sync and health only) | applications synced and healthy, each with a bar (red when one is degraded or missing) |
| `komodo` | `POST /read` with `GetStacksSummary` | stacks running; the stacks down or unhealthy in red, else *all ok*, with the stopped ones as the tag |

backup-ui names the last success as a relative German text (*vor 1 Stunde*). The tile shows it
as it is with German labels and in English as the same length of time (*1 hour ago*; *vor 7
Tagen* reads *1 week ago*); a time of day only when backup-ui sends a real time, never one worked
out from the rounded text.

For `kubernetes`, the service account needs `get` and `list` on `nodes`, on
`nodes.metrics.k8s.io` and, with `longhorn`, on `nodes.longhorn.io` in `longhorn-system`.

**Certificates.** HTTPS uses the certificates Windows trusts; there is no switch to accept any
certificate. For a cluster with a certificate of its own (k3s), import its authority
(`/var/lib/rancher/k3s/server/tls/server-ca.crt`) into *Trusted Root Certification
Authorities* of your user (`certmgr.msc`, or `certutil -user -addstore Root server-ca.crt`).
Until then the tile says *certificate refused*.

**What a tile shows when it has no figures.** *…* until the first answer; when a request
fails, a red *–* with *Error* and below it the reason (*no answer*, *certificate refused*, *access denied*, *HTTP 503*, *unreadable
answer*, *entry "…" missing* for a standard entry, a `vault:` reference or a `credman:` name under
the naming rule, *credential missing* for other `credman:` names and `env:`) and since when. The last figures are not kept on the tile while
the system does not answer, so a stale figure never looks current. A tile whose `url` cannot be
used (no host, a port outside 1–65535, another scheme) is refused by the configuration check and,
should it reach the service anyway, is neither asked nor drawn.

Colours follow the figure the tile shows: with the default levels a load shown as *85 %* is
yellow and one shown as *95 %* red, even when the exact value is a little lower.

**Clicks.** The wallpaper lies behind the desktop icons and gets no mouse input of its own, so
the wallpaper service watches the mouse buttons (Windows raw input) while a tile with a link is
visible, and only then. A click (pressed and released within 0.6 s, moved at most 4 pixels)
opens the tile's link when the desktop itself is under the pointer both when the button goes
down and when it comes up: a window over the tile, a menu or a close button that disappears with
the click, and a desktop icon over the tile keep the click (the icon check asks Explorer through
UI Automation; nothing runs in Explorer). A double click opens the page once. The page opens in
the default browser. A tile with `opacity = 0` counts as hidden: it is not drawn, takes no
clicks and its system is not asked.

**Resource use.**

* One source runs in the wallpaper service while at least one enabled tile with a usable `url`
  is planned. It asks every distinct system once per `refresh`, even when several tiles on
  several monitors show it, and pauses with the tiles' monitors (fullscreen, lock screen,
  battery, covered, `tesserac fx pause`). Each step of a request (finding the host, connecting,
  sending, receiving) has a timeout of 10 seconds of its own, so one request can take longer than
  10 seconds, and `kubernetes` and `glances` ask three times one after the other. Answers are read
  up to 4 MiB.
* A tile is laid out and rasterized with Direct2D only when what it shows changes (a new
  answer, a setting, the time it names: once a minute at most) and drawn from its texture
  otherwise; a still wallpaper draws one new frame for a change and nothing in between.
* While no tile with a link is visible, the mouse is not watched at all. Only tiles on monitors
  that are not paused count: a fullscreen game on the tile's monitor stops the watching. A
  fullscreen game on another monitor does not; then every mouse movement reaches the service as
  a small message that it reads and drops (no request, no drawing).

**Problems.** `tesserac fx status` lists a tile with its `kind`, `state` = `idle` (no answer
yet), `drawing`, `paused` or `unavailable` (`problem` says why, for example a missing text
shader; `the tile has no usable url` for a tile that is neither asked nor drawn, `opacity is 0`
for a hidden tile), and
`source_error` while its system does not answer: the path that failed and the reason in words,
for example `/api/v1/endpoints/statuses?page=1&pageSize=1: receiving the answer: The operation
timed out`, never the address of the
system or a secret (the full address is in the service log at debug level).

## Commands and configuration

```text
tesserac fx status                       service, monitors, pause reasons, fps, GPU time,
                                         errors, schedule, audio, GPU state
tesserac fx wallpapers                   installed packages with origin, parameters and errors
tesserac fx wallpaper <name> [--monitor N]
tesserac fx pause | resume               resume also retries shaders stopped for a GPU timeout
                                         and re-enables the GPU after repeated device losses
tesserac subscribe --fx                  notifications: wallpaper-changed, effect-changed,
                                         paused, shader-error, media-error, gpu-disabled,
                                         gpu-enabled
```

`tesserac fx wallpaper`, `tesserac fx effect` and `tesserac fx pause` are **runtime only**: they
are not written to `tessera.toml` and last until the service restarts (or, for wallpapers and
effects, until you edit the corresponding assignment in `tessera.toml`). The replies say so.
Put permanent choices into the configuration:

```toml
[wallpaper]
enabled = false              # the service stays idle (no GPU device) while everything is off
fps = 30                     # 1-240; a package's own `fps` can only lower it
render_scale = 1.0           # 0.1-1.0
max_render_height = 1080     # 240-4320, or 0 for no limit (see Performance tips)
span = false                 # or "desktop" (one seamless canvas) or true, see Multiple monitors
default = "aurora"
directories = []             # extra package folders (highest priority)
# [[wallpaper.monitors]], [[wallpaper.schedule]], [wallpaper.scenes.<name>] and
# [[wallpaper.widgets]]: see above
pause_on_fullscreen = true
pause_on_battery = true
pause_when_covered = true
pause_on_lock = true
audio = true                 # allow audio capture for audio reactive packages and widgets
audio_device = ""            # the output device to capture (a part of its name); "" = default
```

Configuration changes are applied live; an invalid configuration is reported and the previous
one stays in effect.

### How it works (for the curious)

The wallpaper windows live inside the desktop: Tessera asks Explorer to split the desktop into
an icon layer and a wallpaper layer and places one child window per monitor between them (on
Windows 11 24H2 and later, directly below the icon layer). Explorer builds that structure
asynchronously, so the choice is checked
again a few times during the first seconds and after the Windows wallpaper changes. When
Explorer restarts, Tessera re-attaches automatically; when the service exits (also when the
window manager's tray menu restarts it), the windows are removed and the normal wallpaper is
repainted. Rendering uses Direct3D 11 (a software rasterizer if no GPU is available, see
[Protection against hanging shaders](#protection-against-hanging-shaders)) with flip-model swap
chains and at most one queued frame. Where a driver refuses flip-model swap chains for child
windows, a bitblt swap chain is used instead (on 24H2 the window is then made a layered window,
which that desktop structure needs to show it).
