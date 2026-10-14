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
* [Built-in wallpapers](#built-in-wallpapers) · [When wallpapers pause](#when-wallpapers-pause)
* [Multiple monitors and span mode](#multiple-monitors-and-span-mode)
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
`D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_ENABLE_STRICTNESS`.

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
};
Texture2D t0 : register(t0);
Texture2D t1 : register(t1);
Texture2D t2 : register(t2);
Texture2D t3 : register(t3);
SamplerState samp : register(s0);  // linear filtering, wrap addressing
float audio_band(uint i) { return audio_bands[min(i, 15u) >> 2][min(i, 15u) & 3u]; }
#define color params[0]  // float4
#line 1 "shader.hlsl"
```

The `#line` directive makes compiler messages refer to lines of *your* file.

### Uniform reference

| Name | Type | Byte offset | Meaning |
|---|---|---|---|
| `time` | `float` | 0 | Seconds the wallpaper has been rendering, at any frame rate. Stops while it is paused and continues afterwards; wraps to 0 every 4 hours (14400 s, divisible by most loop lengths) to keep `float` precision. |
| `delta` | `float` | 4 | Seconds since the previous frame (0 after a pause). A gap much longer than the frame interval (a stall of the renderer) counts as at most `max(0.1 s, 2 frame intervals)`. |
| `frame` | `uint` | 8 | Frame counter (wraps at 2³²). |
| `resolution` | `float2` | 16 | Render target size in pixels (after `render_scale`). |
| `mouse` | `float2` | 24 | Cursor position relative to the wallpaper, 0..1 from the top-left; outside 0..1 while the cursor is on another monitor. 0 unless `mouse = true`. |
| `audio_level` | `float` | 32 | Overall loudness 0..1. 0 unless `audio = true`. |
| `audio_bass`, `audio_mid`, `audio_treble` | `float` | 36, 40, 44 | Averages of bands 0–4 (40–260 Hz), 5–11 (260 Hz–3.6 kHz) and 12–15 (3.6–16 kHz). |
| `audio_bands[4]` | `float4[4]` | 48 | 16 logarithmically spaced bands from 40 Hz to 16 kHz, four per element; read them with `audio_band(i)` (`i` = 0…15, clamped). |
| `monitor_index` | `uint` | 112 | Index of the monitor (window manager order; 0 in span mode). Useful to vary a wallpaper per monitor. |
| `aspect` | `float` | 116 | `resolution.x / resolution.y`. Multiply `uv.x` by it for round shapes. |
| `workspace_index` | `uint` | 120 | The workspace shown on this monitor (0-based, window manager order). In span mode and for RGB effects: the focused monitor's. 0 while the window manager is not running. |
| `workspace_count` | `uint` | 124 | The number of workspaces of that monitor; 0 while the window manager is not running (use it to tell "workspace 0" from "unknown"). |
| `workspace_changed` | `float` | 128 | Seconds since the shown workspace of that monitor last changed, counted in real time also while the wallpaper is paused; 86400 (one day, "long ago") before the first switch. `saturate(workspace_changed / 0.5)` is a half-second transition. |
| `local_time` | `float` | 132 | Seconds since local midnight (0–86399.999; follows daylight saving changes). `local_time / 3600` is the hour of the day. |
| `date` | `uint4` | 144 | The local date: `.x` year, `.y` month (1–12), `.z` day (1–31), `.w` weekday (0 = Monday … 6 = Sunday). |
| `params[16]` | `float4[16]` | 160 | Parameters in declaration order; use the generated `#define`s. |

The constant buffer is 416 bytes; the offsets follow the HLSL packing rules and are verified by
the test suite (and were checked against the DXC reflection output).

A wallpaper that reacts to workspace switches, for example a short brightening sweep:

```hlsl
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float3 base = lerp(float3(0.05, 0.06, 0.10), float3(0.10, 0.20, 0.35), uv.y);
    // A different hue per workspace, and a flash that fades out in 0.6 s after a switch.
    float hue = workspace_count > 0 ? (float)workspace_index / (float)workspace_count : 0.0;
    float3 tint = 0.5 + 0.5 * cos(6.2832 * (hue + float3(0.0, 0.33, 0.67)));
    float flash = 1.0 - saturate(workspace_changed / 0.6);
    float sweep = flash * smoothstep(0.15, 0.0, abs(uv.x - (1.0 - flash)));
    // Darker at night: local_time / 3600 is the hour.
    float daylight = 0.6 + 0.4 * sin(3.1416 * saturate((local_time / 3600.0 - 6.0) / 12.0));
    return float4((base + 0.15 * tint + sweep * tint) * daylight, 1.0);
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

* The service captures what your speakers play (WASAPI loopback of the default output device)
  and follows device changes. Nothing is recorded or stored.
* Capture only runs while a visible, unpaused package has `audio = true` and
  `[wallpaper] audio = true` (the default). Otherwise all audio inputs are 0.
* The values are normalized (automatic gain with a slow release, so quiet and loud music both
  use the full range), rise quickly and fall smoothly, and decay to exactly 0 in silence.

## Mouse

Set `mouse = true` and read `mouse` (0..1 within the wallpaper). The wallpaper only renders
while it is visible, so the cursor is mostly seen over empty desktop areas. Without
`mouse = true` the value stays 0.

## Performance tips

The built-ins are designed for integrated GPUs; the budget for a wallpaper like `aurora` at 1080p
and 30 fps is under 3 % of an iGPU, under 1 % CPU and under 60 MB of memory for the whole
service. Paused and idle wallpapers cost nothing.

* Keep loops short and constant (`[unroll]` small loops); built-ins stay below 64 iterations and
  use a few octaves of value noise. A pixel shader runs two million times per 1080p frame.
* Prefer `frac`, `sin`, cheap hashes and 1D noise over many octaves of 2D/3D noise.
* Cap the frame rate in the manifest (`fps = 15` for slow gradients) — fewer frames is the
  single biggest saving. Users can lower `[wallpaper] fps` further.
* `[wallpaper] render_scale = 0.5` renders at a quarter of the pixels and upscales with
  bilinear filtering; soft, blurry wallpapers (clouds, gradients) hide this well.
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

## Built-in wallpapers

| Name | Description | Parameters |
|---|---|---|
| `aurora` (default) | Flowing aurora curtains over a starry sky and a mountain ridge | `speed`, `intensity`, `color_low`, `color_high` |
| `plasma` | Interfering sine plasma with a cosine palette | `speed`, `scale`, `saturation`, `brightness` |
| `waves` | Layered ocean swells under a dusk sky | `speed`, `amplitude`, `sky`, `color_far`, `color_near` |
| `starfield` | Four parallax layers of twinkling stars | `speed`, `density`, `tint` |
| `gradient` | Slowly rotating four-colour gradient; the cheapest (15 fps) | `speed`, `color_a` … `color_d` |
| `spectrum` | Audio spectrum bars or ring (`audio = true`) | `ring`, `bars`, `height`, `glow`, `color_a`, `color_b` |
| `nebula` | Domain-warped noise clouds; the heaviest (24 fps) | `speed`, `scale`, `color_a`, `color_b`, `color_c` |

Their sources are in `crates/fx/assets/wallpapers/` and make good starting points: copy one
into your wallpapers folder under a new name and edit it.

## When wallpapers pause

A paused wallpaper keeps showing its last frame and costs nothing; when every wallpaper (and
RGB) is paused the service does not wake up at all. Each rule can be switched off in
`[wallpaper]`:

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

`span = true` renders one wallpaper across the bounding box of all monitors (`monitor_index` is
0, `resolution` is the whole area), for designs that flow from one screen to the next. In span
mode `--monitor` and per-monitor entries other than `monitor = 0` do not apply.

## Commands and configuration

```text
tesserac fx status                       service, monitors, pause reasons, fps, errors, audio, GPU
tesserac fx wallpapers                   installed packages with origin, parameters and errors
tesserac fx wallpaper <name> [--monitor N]
tesserac fx pause | resume
tesserac subscribe --fx                  notifications: wallpaper-changed, effect-changed,
                                         paused, shader-error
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
span = false
default = "aurora"
directories = []             # extra package folders (highest priority)
pause_on_fullscreen = true
pause_on_battery = true
pause_when_covered = true
pause_on_lock = true
audio = true                 # allow audio capture for audio reactive packages
```

Configuration changes are applied live; an invalid configuration is reported and the previous
one stays in effect.

### How it works (for the curious)

The wallpaper windows live inside the desktop: Tessera asks Explorer to split the desktop into
an icon layer and a wallpaper layer and places one child window per monitor between them (on
Windows 11 24H2 and later, directly below the icon layer). When Explorer restarts, Tessera
re-attaches automatically; when the service exits, the windows are removed and the normal
wallpaper is repainted. Rendering uses Direct3D 11 (a software rasterizer if no GPU is
available) with flip-model swap chains and at most one queued frame.
