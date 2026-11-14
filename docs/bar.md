# The Tessera bar

`tessera-bar` is the built-in status bar of Tessera, in the spirit of
[yasb](https://github.com/amnweb/yasb) and komorebi-bar. It shows one bar per selected monitor
with the workspaces of that monitor, the layout, the focused window title, the open windows as
program icons (a taskbar), a clock and system information (CPU, memory, disk, network, battery,
volume, media, keyboard layout, uptime and the output of your own commands).

The daemon starts and supervises the bar when `[bar] enabled = true` and
`[daemon] start_bar = true` (both are the default). The bar reads the same `tessera.toml` as the
daemon and applies changes to the `[bar]` section live, without a restart.

- [Quick start](#quick-start)
- [The `[bar]` section](#the-bar-section)
- [Widgets](#widgets)
- [Format strings](#format-strings)
- [Widget reference](#widget-reference)
- [Mouse actions](#mouse-actions)
- [Multiple monitors](#multiple-monitors)
- [Examples](#examples)
- [Migrating from komorebi-bar](#migrating-from-komorebi-bar)
- [Command line and exit codes](#command-line-and-exit-codes)
- [Performance](#performance)
- [Troubleshooting](#troubleshooting)

## Quick start

Without any `[bar]` section you get a bar at the top of every monitor with workspaces, layout and
window title on the left, a clock in the centre and media, CPU, memory, network, volume, battery
and a power menu on the right. A small change:

```toml
[bar]
position = "bottom"
height = 28
left = ["workspaces", "title"]
center = ["clock"]
right = ["cpu", "memory", "volume", "battery"]

[bar.widgets.clock]
format = "%a %d %b  %H:%M"
```

## The `[bar]` section

Lengths are logical pixels (scaled with the monitor's DPI setting, so `height = 32` is 48 physical
pixels at 150 %). Colours are written as `"#rrggbb"`, `"#rrggbbaa"` or `"#rgb"`; the alpha channel
makes the bar translucent.

| Option | Default | Description |
|--------|---------|-------------|
| `enabled` | `true` | Run the bar. When it is set to `false` while the bar runs, the bar exits. |
| `position` | `"top"` | `"top"` or `"bottom"` edge of the monitor. |
| `height` | `32` | Height of the bar (16–200). |
| `monitors` | `"all"` | `"all"`, `"primary"` or a list of monitor indices, names and `"primary"`, see [Multiple monitors](#multiple-monitors). |
| `margin` | all `0` | Space around the bar, `{ top = 4, left = 8, right = 8, bottom = 0 }`. A margin gives a floating look; the reserved space includes the top and bottom margin. |
| `padding` | `8` | Space between the bar's edges and the first and last widget (0–200). |
| `corner_radius` | `0` | Corner radius of the bar background (0–100). |
| `border_width` | `0` | Width of the bar border (0–20). |
| `border_color` | `"#45475a"` | Colour of the border. |
| `background` | `"#1e1e2eee"` | Bar background. Use `"#00000000"` for a fully transparent bar (only the widgets are visible). |
| `foreground` | `"#cdd6f4"` | Default text colour. |
| `accent` | `"#89b4fa"` | Focused workspace (text and a translucent highlight behind it). |
| `muted` | `"#6c7086"` | De-emphasised content: empty workspaces, muted volume, paused media, separators. |
| `warning_color` | `"#f9e2af"` | Text of widgets above their `warning` threshold. |
| `critical_color` | `"#f38ba8"` | Text of widgets above their `critical` threshold. |
| `backdrop` | `"none"` | Material behind a translucent `background`: `"blur"` (Windows 10 and 11), `"acrylic"` (blur with noise, Windows 10 1803 or newer; blur on older systems) or `"mica"` (Windows 11 22H2 or newer). See [Backdrops](#backdrops). |
| `font_family` | `"Segoe UI Variable Text"` | Text font. Falls back to Segoe UI when it is not installed (Windows 10). |
| `font_size` | `13` | Text size in logical pixels like all lengths (4–72; 13 is about 10 pt). |
| `icon_font_family` | `"Segoe Fluent Icons"` | Font of the widget icons. Falls back to Segoe MDL2 Assets (Windows 10), then to the text font. Any icon font works, e.g. a Nerd Font, together with your own `icon` glyphs. |
| `reserve_space` | `true` | Reserve the bar's band at the monitor edge (as a shell "AppBar"), so that maximised and tiled windows never overlap it. With `false` the bar floats on top of the work area and stays above other windows; give the window manager a work area offset of at least the bar's height (and margins) at its edge to keep tiled windows clear of it (`tesserac check` warns when there is none). |
| `hide_on_fullscreen` | `true` | Hide the bar while a fullscreen application (video, game, presentation) covers its monitor. |
| `widget_spacing` | `6` | Space between widgets and between the cells of a widget (0–100). |
| `widget_padding` | `8` | Horizontal padding inside each widget cell (0–100). |
| `widget_background` | none | Background "pill" behind every widget, e.g. `"#313244"`. |
| `widget_corner_radius` | `6` | Corner radius of the pills and of the focused-workspace highlight. |
| `widget_hover_background` | none | Background of a widget while the mouse is over it, e.g. `"#45475a"`. |
| `left`, `center`, `right` | see above | The widgets of the three sections, by name. |
| `widgets` | empty | Per-widget settings, `[bar.widgets.<name>]`. |
| `overrides` | none | Settings for some monitors, `[[bar.overrides]]`, see [Different bars per monitor](#different-bars-per-monitor). |

### Backdrops

`blur` and `acrylic` blur what is behind the bar, also while other windows are active; the
bar's `background` colour is drawn on top, so give it an alpha below `ff` (e.g.
`"#1e1e2e99"`). `mica` is the Windows 11 system material. Windows shows mica's *inactive*
appearance (a plain, wallpaper-tinted colour without transparency) for windows that are not
active, and the bar is never activated (it must not take the focus from your windows), so
mica always looks like that; use `blur` or `acrylic` for a see-through bar. On Windows 11 the
corners of a bar with `corner_radius > 0` are rounded by Windows (with its own radius), so that
the blur does not show outside the rounded background.

### How the sections are arranged

Left widgets start at the left edge, right widgets end at the right edge. The centre section is
centred on the bar; when it would overlap the left or right section it is moved towards the free
side instead. When the bar is too narrow for everything, widgets whose text can be shortened
(title, media, custom, text) are truncated with an ellipsis, the widest first. If that is not
enough, widgets are left out: centre widgets first, then right widgets from the inside, then
left widgets from the end.

## Widgets

A widget is referenced by name in `left`, `center` or `right`. The name of a built-in kind (for
example `clock`) can be used directly; other names need a `[bar.widgets.<name>]` table with a
`type`. The same kind can be used several times under different names, e.g. two disks:

```toml
[bar]
right = ["disk", "data-disk"]

[bar.widgets.data-disk]
type = "disk"
path = "D:\\"
format = "{icon} D: {free} free"
```

Options of every widget (`[bar.widgets.<name>]`):

| Option | Description |
|--------|-------------|
| `type` | The kind (`workspaces`, `layout`, `title`, `clock`, `cpu`, `memory`, `disk`, `network`, `gpu`, `battery`, `volume`, `microphone`, `brightness`, `wifi`, `bluetooth`, `media`, `lyrics`, `keyboard-layout`, `uptime`, `weather`, `custom`, `text`, `separator`, `power`, `tray`, `taskbar`). Optional when the name is a kind. |
| `format` | What the widget shows, see [Format strings](#format-strings). |
| `alt_format` | Shown instead of `format` after a left click (click again to switch back). |
| `interval_ms` | Refresh interval of polled widgets (at least 100 ms; 1000 ms for `custom`, `wifi`, `bluetooth` and `brightness`; 600000 ms = 10 minutes for `weather`). |
| `icon` | Icon glyph, drawn with `icon_font_family`. `icon = ""` removes the default icon. |
| `label` | Text of `text` and `separator` widgets. |
| `command` | Command line of a `custom` widget. |
| `max_length` | Truncate the text to this many characters (an ellipsis is added). Characters are user-perceived characters: an emoji, a flag or a letter with accents counts as one. `lyrics` keeps the end of a long line instead (default 60). |
| `foreground` | Text colour of this widget. Warning, critical and muted states still use the bar's colours. |
| `background` | Pill colour of this widget (overrides `widget_background`). |
| `tooltip` | Tooltip format (same placeholders as `format`; a strftime format for clocks). |
| `on_click`, `on_right_click`, `on_middle_click`, `on_scroll_up`, `on_scroll_down` | Action(s) instead of the built-in behaviour: a [bar action](#bar-actions) such as `"popup"` or any `tesserac` command, e.g. `"cycle-layout next"`, `"exec calc.exe"` or `["toggle-alt", "retile"]`. `[]` disables the button. |
| `step` | `volume`, `microphone`, `brightness`: percentage points per scroll step (default 2, brightness 5). |
| `menu` | `power`: the entries of the menu, see [`power`](#power). |
| `week_start`, `week_numbers` | `clock`: first day of the week in the calendar popup (`"monday"`, `"sunday"` or `"saturday"`) and whether it shows ISO week numbers. |
| `warning`, `critical` | Thresholds in percent for `cpu`, `memory`, `disk`, `gpu` (reached when the value is at or above) and `battery` (reached at or below). |
| `hide_empty` | `workspaces`: hide empty workspaces (the focused one stays visible). |
| `path` | `disk`: the drive or folder to report (default `C:\`). |
| `interface` | `network`: the interface alias or description (e.g. `"Wi-Fi"`, `"Ethernet"`); default: all physical interfaces that are connected. |
| `active_format`, `populated_format`, `empty_format` | `workspaces`: the format of the focused workspace, of workspaces with windows and of empty workspaces (default: `format`). |
| `icons` | A table of icons for `{icon}` by state: by layout name for `layout`, by workspace name for `workspaces`, e.g. `icons = { bsp = "\uE80A", monocle = "\uE740" }`. |
| `offline_label` | `workspaces`, `layout`, `title`: text shown while the window manager is not running (default `"Tessera offline"` for `workspaces`, nothing for the others; `""` hides the widget). |
| `location` | `weather`: a place name, looked up once with Open-Meteo's geocoding (e.g. `"Berlin"`, `"Springfield, US"` finds the first match). |
| `latitude`, `longitude` | `weather`: the place in degrees instead of `location` (e.g. `52.52` and `13.41`). |
| `units` | `weather`: `"metric"` (°C, km/h, the default) or `"imperial"` (°F, mph). |
| `scope` | `taskbar`: which windows it shows, `"all"` (the default), `"monitor"` or `"workspace"`, see [`taskbar`](#taskbar). |
| `icon_size` | `taskbar`: size of the program icons in logical pixels (8–64, default 16). |
| `offset_ms` | `lyrics`: shifts the lyrics in time, in milliseconds (-10000 to 10000, default 0): positive values show the words later, negative ones earlier. |
| `online` | `lyrics`: look lyrics up on LRCLIB (default `true`); `false` uses only local files and the cache. |
| `lyrics_dir` | `lyrics`: a folder with `.lrc` files named `Artist - Title.lrc` or `Title.lrc` (they win over the cache and LRCLIB). |
| `reveal` | `lyrics`: `"word"` builds the line up word by word as it is sung (default), `"line"` shows each line whole. |
| `fallback` | `lyrics`: what it shows while a track has no synchronized lyrics, while they are looked up and when they cannot be fetched: `"title"` (artist and title, muted; default) or `"hide"` (nothing). |

`type`, `format`, `alt_format`, `icon`, `max_length`, the colours, the styling options below
and the `on_*` actions apply to every widget. The other options are read only by some types,
as listed here; `tesserac check` warns about an option that the widget's type does not read,
and the settings application shows only the options of the selected widget's type:

| Type | Options of this type |
|------|----------------------|
| `workspaces` | `hide_empty`, `active_format`, `populated_format`, `empty_format`, `icons`, `offline_label` |
| `layout` | `tooltip`, `icons`, `offline_label` |
| `title` | `tooltip`, `offline_label` |
| `clock` | `tooltip`, `week_start`, `week_numbers` |
| `cpu` | `interval_ms`, `tooltip`, `warning`, `critical` |
| `memory` | `interval_ms`, `tooltip`, `warning`, `critical` |
| `disk` | `interval_ms`, `tooltip`, `warning`, `critical`, `path` |
| `network` | `interval_ms`, `tooltip`, `interface` |
| `battery` | `interval_ms`, `tooltip`, `warning`, `critical` |
| `volume` | `tooltip`, `step` |
| `media` | `interval_ms`, `tooltip` |
| `lyrics` | `interval_ms`, `tooltip`, `offset_ms`, `online`, `lyrics_dir`, `reveal`, `fallback` |
| `keyboard-layout` | `interval_ms`, `tooltip` |
| `uptime` | `interval_ms`, `tooltip` |
| `custom` | `interval_ms`, `tooltip`, `command` |
| `text` | `tooltip`, `label` |
| `separator` | `tooltip`, `label` |
| `power` | `tooltip`, `menu` |
| `microphone` | `tooltip`, `step` |
| `wifi` | `interval_ms`, `tooltip` |
| `bluetooth` | `interval_ms`, `tooltip` |
| `brightness` | `interval_ms`, `tooltip`, `step` |
| `gpu` | `interval_ms`, `tooltip`, `warning`, `critical` |
| `weather` | `interval_ms`, `tooltip`, `location`, `latitude`, `longitude`, `units` |
| `tray` | `tooltip` |
| `taskbar` | `scope`, `icon_size` |

The workspace buttons have no tooltip; `clock`, `volume` and `microphone` are not polled
(`interval_ms` has no effect on them).

Styling options of every widget (each one falls back to the bar's setting):

| Option | Description |
|--------|-------------|
| `font_family` | Text font of the widget (icons keep `icon_font_family`). A font that is not installed falls back to the bar's font. |
| `font_size` | Size of the widget's text and icons (4–72). |
| `font_weight` | `100`–`900` (`400` normal, `700` bold) or `"light"`, `"normal"`, `"medium"`, `"semi-bold"`, `"bold"`, ... |
| `padding` | Horizontal space inside each cell (default `widget_padding`, 0–100). |
| `margin` | Extra space on both sides of the widget, outside its background (0–100). |
| `corner_radius` | Corner radius of the widget's background, border and highlight (default `widget_corner_radius`). |
| `border_width`, `border_color` | A border around the widget's background (default: none; colour `border_color`). |
| `hover_background` | Background while the mouse is over the widget (default `widget_hover_background`). |

```toml
[bar]
widget_hover_background = "#313244"

[bar.widgets.clock]
font_family = "JetBrainsMono Nerd Font"
font_weight = "bold"
font_size = 14
background = "#1e1e2e"
border_width = 1
border_color = "#cba6f7"
corner_radius = 12
padding = 12
margin = 4
```

A widget that has nothing to show is hidden: the battery on a desktop, media when nothing plays,
the workspaces before the window manager is connected, a custom widget whose command failed.

## Format strings

Formats mix text with placeholders in braces:

| Syntax | Meaning |
|--------|---------|
| `{name}` | the value of a placeholder |
| `{name:.1}` | numbers with one decimal place (`.0` – `.6`) |
| `{name:GB}`, `{name:.2MB}` | sizes and rates in a fixed unit (`B`, `KB`, `MB`, `GB`, `TB`, `PB`, powers of 1024); without a unit the unit is chosen automatically (`512 B`, `1.5 KB`, `7.8 GB`) |
| `{icon}` | the widget's icon |
| `{{`, `}}` | literal braces |

A placeholder the widget does not know is shown as written, so typos are easy to spot. Clock
formats are [chrono strftime](https://docs.rs/chrono/latest/chrono/format/strftime/) strings
(`%H:%M`, `%a %d.%m.`, `%I:%M %p`, …) that may contain `{icon}`; a day or hour without a
leading zero is `%-d` or `%-H` (Windows' `%#d` is not understood). An invalid clock format is
reported by `tesserac check` and in the log, and the default (`%H:%M`) is used instead.

## Widget reference

Default intervals are in parentheses. Icons are Segoe Fluent Icons glyphs (most exist in Segoe
MDL2 Assets on Windows 10).

### `workspaces`

One button per workspace of the bar's monitor. The focused workspace uses the accent colour,
occupied workspaces the foreground colour and empty ones the muted colour.

- Placeholders: `{name}` (the workspace name, or its number when it has none), `{index}`
  (1-based), `{windows}` (number of windows), `{icon}` (from `icons` by workspace name, else
  `icon`).
- Default format: `{name}`. Options: `hide_empty`, `active_format`, `populated_format`,
  `empty_format`, `icons`, `offline_label`.
- Left click: `focus-monitor-workspace <monitor> <workspace>`. Scrolling: the previous / next
  workspace of the monitor (`cycle-workspace previous|next` on the focused monitor).
- While the window manager is not running, the widget shows `offline_label` in the muted colour.

Dots for empty workspaces, the name for occupied ones and a marked focused one:

```toml
[bar.widgets.workspaces]
format = "{name}"
active_format = "[{name}]"
empty_format = "·"
icons = { web = "\uE774", chat = "\uE8BD" }
```

### `layout`

The layout of the visible workspace: `bsp`, `columns`, `rows`, `vertical-stack`,
`right-main-vertical-stack`, `horizontal-stack`, `ultrawide-vertical-stack`, `grid`,
`scrolling`, `custom:<name>`; `monocle` in monocle mode, `floating` when tiling is off and
`paused` while Tessera is paused.

- Placeholders: `{layout}`, `{workspace}` (workspace name), `{icon}`. Default format: `{layout}`.
- `icons` maps layout names (the values of `{layout}` above; `custom` stands for every custom
  layout) to the icon shown by `{icon}`, e.g. a layout that shows only an icon:

  ```toml
  [bar.widgets.layout]
  format = "{icon}"
  icons = { bsp = "\uF0E2", columns = "\uE8C0", rows = "\uE8BF", grid = "\uF0E2", monocle = "\uE740", floating = "\uE8A7", paused = "\uE769" }
  ```

  A layout without an entry shows the widget's `icon` (none by default).
- Left click and scroll down: `cycle-layout next`; right click and scroll up: the previous
  layout. On a monitor that is not focused, the next layout of the `[layout] cycle` list is set
  on that monitor's workspace with `workspace-layout`.

### `title`

The title of the focused window: on the focused monitor the foreground window (also dialogs and
windows Tessera does not manage), on other monitors the focused window of their visible
workspace. The desktop and the taskbar have no title.

- Placeholders: `{title}`, `{exe}`, `{class}`, `{icon}`. Default format: `{title}`; the
  tooltip shows the full title. The text is truncated first when space runs out; set
  `max_length` to limit it in general.
- Like `layout`, it is hidden while the window manager is not running unless `offline_label`
  is set.

### `clock` (every second or minute)

- `format`: strftime, default `%H:%M`. `alt_format`, default `%A, %d %B %Y  %H:%M`.
- Left click toggles between `format` and `alt_format`; right click opens the calendar popup
  (options `week_start`, `week_numbers`). The `tooltip` is a strftime format too.
- The clock ticks exactly on the full minute, or on the full second while the visible format
  shows seconds (`%S`, `%T`, `%c`, …).

### `cpu` (2 s)

- Placeholders: `{percent}`, `{icon}`. Default format: `{icon} {percent}%`.
- Supports `warning` / `critical`.

### `memory` (2 s)

- Placeholders: `{percent}`, `{used}`, `{total}`, `{free}`, `{available}`, `{icon}`.
- Default format `{icon} {percent}%`, alternative format `{icon} {used} / {total}`.
- Supports `warning` / `critical`.

### `disk` (30 s)

- Placeholders: `{percent}`, `{used}`, `{total}`, `{free}`, `{path}`, `{icon}`. Option `path`.
- Default format `{icon} {percent}%`, alternative format `{icon} {free} free`.
- Supports `warning` / `critical`. Hidden while the path cannot be queried (e.g. a disconnected
  network drive); slow drives never delay other widgets.

### `network` (2 s)

- Placeholders: `{up}`, `{down}` (rates, e.g. `1.2 MB/s`), `{interface}`, `{icon}`.
- Default format `{icon} ↓{down} ↑{up}`; the tooltip shows both rates. Option `interface`.
- Counters that wrap around or are reset (adapter restart) never produce spikes; interfaces
  appearing or disappearing are handled individually.

### `battery` (30 s)

- Placeholders: `{percent}`, `{status}` (`charging`, `discharging`, `full`, `plugged in`,
  `unknown`), `{time}` (remaining time on battery, e.g. `2h 05m`), `{icon}` (changes with the
  charge and while charging).
- Default format `{icon} {percent}%`. Default thresholds: `warning = 20`, `critical = 10`
  (applied only on battery power).
- Hidden on systems without a battery.

### `volume` (event driven)

- Placeholders: `{volume}` / `{percent}`, `{muted}` (`muted` or empty), `{icon}` (changes with
  the level and when muted). Default format `{icon} {volume}%`; muted volume uses the muted
  colour.
- Left click toggles mute, right click opens the volume slider, scrolling changes the volume by
  `step` (2 %). Follows changes from every application and the default output device.

### `microphone` (event driven)

The input level of the default recording device (the one set in *Sound settings → Input*).

- Placeholders: `{volume}` / `{percent}`, `{muted}`, `{icon}` (microphone, crossed out when
  muted). Default format `{icon} {volume}%`; a muted microphone uses the muted colour.
- Left click toggles mute, right click opens the slider, scrolling changes the level by `step`
  (2 %). Hidden without a recording device; follows changes of the default device.

### `brightness` (5 s)

The brightness of the built-in display of a laptop or tablet (read and set with WMI, the
interface laptop panels implement). External monitors are not supported (they would need
DDC/CI); on a computer without a built-in display the widget stays hidden.

- Placeholders: `{percent}` / `{brightness}`, `{icon}`. Default format `{icon} {percent}%`.
- Scrolling changes the brightness by `step` (5 %), right click opens the slider. Changes made
  elsewhere (the keyboard's brightness keys, Quick Settings) appear at the next reading.

### `wifi` (10 s)

The connection of the wireless adapter (the connected one, if there are several).

- Placeholders: `{ssid}` (network name), `{signal}` (signal quality in percent, `?` when
  unknown), `{state}` (`connected`, `disconnected`, `off`), `{icon}` (one to four bars by
  signal). Default format `{icon}`; the tooltip names the network and the signal; a
  disconnected or switched off adapter uses the muted colour.
- Left click toggles the alternative format `{icon} {ssid} {signal}%`.
- **Windows 11 24H2 and newer** tell the network name only to apps with location access
  (*Settings → Privacy & security → Location → Let desktop apps access your location*).
  Without it the widget shows the connection without a name and signal.
- Hidden on computers without a wireless adapter.

### `bluetooth` (10 s)

The Bluetooth radio and the connected devices (Classic and Low Energy; a device connected over
both is listed once).

- Placeholders: `{state}` (`on`, `off`), `{connected}` (number of connected devices),
  `{devices}` (their names, comma separated), `{icon}`. Default format `{icon}`; the tooltip
  lists the devices; a switched off radio uses the muted colour.
- Left click toggles the alternative format `{icon} {devices}`.
- Hidden on computers without Bluetooth.

### `gpu` (5 s)

The utilisation of the GPU the way Task Manager shows it: the load of the busiest engine (3D,
video decode, copy, …) summed over all processes, read from the performance counters
`GPU Engine` and `GPU Adapter Memory`.

- Placeholders: `{percent}`, `{memory}` (dedicated video memory in use; with a unit like
  `{memory:GB}`), `{icon}`. Default format `{icon} {percent}%`; left click toggles the
  alternative format `{icon} {memory}`. `warning` / `critical` thresholds as for `cpu`.
- With several GPUs the busiest engine of all of them counts; the memory is that of the
  adapter with the most memory in use.
- Collecting the engine counters costs noticeably more than the other readings (there is one
  counter per process and engine), hence the 5 s default. `--stats` shows what it costs on
  your computer. Hidden when the driver provides no GPU counters.

### `weather` (30 min)

The current weather from [Open-Meteo](https://open-meteo.com) (free, no API key, no account).
**Opt-in:** nothing is requested unless a `weather` widget is placed on a bar, and it needs a
place (`tesserac check` reports a placed weather widget without one):

```toml
[bar]
right = ["weather", "clock"]

[bar.widgets.weather]
location = "Berlin"          # or: latitude = 52.52 and longitude = 13.41
units = "metric"             # or "imperial"
```

- Placeholders: `{temp}`, `{min}`, `{max}` (today's range), `{unit}` (`°C` / `°F`),
  `{condition}` (`clear`, `partly cloudy`, `rain`, `snow`, `thunderstorm`, …), `{humidity}`
  (percent), `{wind}`, `{wind_unit}` (`km/h` / `mph`), `{place}`, `{icon}` (a weather symbol,
  drawn with the system's symbol font). Numbers take decimals like `{temp:.1}`. Default format
  `{icon} {temp}{unit}`; left click toggles `{icon} {condition} {min}–{max}{unit}`; the tooltip
  has everything.
- Requests go to `api.open-meteo.com` (and once to `geocoding-api.open-meteo.com` for a
  `location`) over HTTPS with the system's proxy settings. The place is sent to Open-Meteo;
  nothing else is.
- `interval_ms` is at least 10 minutes (default 30). Requests run on a thread of their own with
  timeouts, so a slow network never delays the bar. After a failure the widget keeps the last
  forecast and retries after 2, 4, 8, … minutes; when nothing succeeded for two hours it hides.
  Refreshes (waking the display, the `refresh` action) request again only when the last forecast
  is older than five minutes, and after a failure not before the next retry is due (at most five
  minutes after the failed request). A refresh that does not request again shows the last
  forecast. After a forecast it leaves the next regular request where it was; after a failure it
  makes the request when a refresh may (five minutes after the failed request), so during a
  longer backoff (8 minutes and more) the next attempt comes earlier.

### `tray`

A button that opens the overflow of the taskbar's notification area ("show hidden icons"), so
that the tray icons stay reachable when the taskbar is hidden behind the bar or auto-hidden.

- Placeholders: `{icon}` (a chevron). Default format `{icon}`; left or right click opens the
  overflow.
- It works like the keyboard does: Win+B moves the focus to the notification area, then Enter
  opens the overflow. Enter is only sent when the taskbar is the foreground window and UI
  Automation reports that its overflow button has the focus (checked right before the key is
  sent), so it can never reach another window or another element of the taskbar. It needs
  Explorer's taskbar (auto-hide is fine), and it does nothing (a warning is logged) when Win+B
  is bound in `[keys]` or when *Hidden icon menu* is turned off in the taskbar settings (there
  is no overflow button then).

Tessera does **not** draw the tray icons itself. Replacing the notification area means taking
over `Shell_TrayWnd` from Explorer: the icons of every running application are lost whenever
the bar restarts, and Windows features that talk to the real taskbar (Quick Settings, the
notification center, icon pinning) stop working or fight with it. The button above keeps
Explorer in charge.

### `taskbar`

The open windows as program icons, like the taskbar of Windows: one button per program
(executable), several windows of a program are stacked on one button. Only the icons are shown;
the tooltip of a button lists the titles of its windows.

```toml
[bar]
center = ["taskbar"]

[bar.widgets.taskbar]
scope = "monitor"   # "all" (default), "monitor" or "workspace"
icon_size = 18      # logical pixels, 8–64 (default 16)
```

- **Which windows**: the windows Windows itself would give a taskbar button (visible, not on
  another virtual desktop, no tool windows and dialogs), plus every window Tessera manages, also
  the ones it hides on inactive workspaces, in stacks and in the scratchpad. Minimized windows
  stay on the taskbar.
- **`scope`**: `"all"` shows every window on every bar. `"monitor"` shows the windows of the
  bar's monitor: managed windows on any workspace of the monitor, other windows (unmanaged,
  minimized, sticky, in the scratchpad) on the monitor they are on (the nearest one when they
  are off screen). `"workspace"` shows only the managed windows of the monitor's focused
  workspace, plus those other windows of the monitor. While Tessera is not running, every
  bar shows every window whatever the scope.
- **Order**: a program's button keeps its place while it has windows; a new window joins the
  button of its program, a new program is added at the end. When the bar starts, the buttons
  follow the order in which the programs were started.
- **Look**: the button of the program in front is highlighted like the focused workspace
  (`accent`). From two windows on, up to two fainter copies of the icon peek out behind it,
  offset up and to the right. A program whose windows are all minimized is drawn dimmed. While
  an icon is loading, or when a program has none, a generic app glyph from `icon_font_family`
  is shown.
- **Clicks**: left click on a program in the background brings its most recently used window
  to the front (restoring it when it is minimized). A left click on the program in front
  minimizes its window, or, with several windows, switches to the next one. Right click opens a
  menu of the program's windows (the one in front is checked). Managed windows are focused
  through the window manager (`focus-window`), so their workspace is switched to and a
  scratchpad window is shown; other windows are restored and activated by the bar.
- **Icons** are the icons of the window class (as the stackbar uses them), else the icon of
  the executable. They are read on a thread of their own, once per program and size. Packaged
  apps (Settings, Calculator) are grouped by the program inside their frame
  (`ApplicationFrameHost.exe` hosts them all), also while they are minimized. An app that is
  already minimized when the bar starts gets a button of its own with the placeholder glyph
  until it is restored once (its program is not visible in its frame meanwhile).
- **Cost**: the bar follows window changes through WinEvents (windows shown, hidden, destroyed,
  renamed, minimized, restored, moved, cloaked, the foreground) and re-reads the window list at
  most every 60 ms. It sends the windows no message and restores or minimizes them
  asynchronously, so a hung program cannot block the bar. Nothing of this runs while no taskbar
  is placed.
- `format`, `alt_format`, `icon` and `max_length` have no effect on the taskbar. `on_click` and
  `on_right_click` replace the built-in clicks (they are the same for every button).

### `media` (event driven)

The session shown by Windows' own media overlay (Spotify, browsers, most players).

- Placeholders: `{title}`, `{artist}`, `{album}`, `{status}` (`playing`, `paused`, `stopped`),
  `{icon}` (play or pause). Default format `{icon} {artist} – {title}`, or `{icon} {title}` when
  the artist is unknown. Paused media uses the muted colour.
- Left click: play/pause; right click: next track; middle click: previous track.
- `interval_ms` is only a safety net (at least 15 s); changes are delivered by events.

### `lyrics` (0.5 s)

The current line of the song's synchronized lyrics, for the same media session as `media`. The
line builds up while it is sung: a word appears when it is sung, and the next line replaces it
when that one starts.

```toml
[bar]
center = ["lyrics"]

[bar.widgets.lyrics]
offset_ms = 0                 # positive: words later, negative: earlier
online = true                 # ask LRCLIB when no local file and no cached copy has the lyrics
lyrics_dir = "D:\\Music\\Lyrics"   # optional: your own .lrc files
reveal = "word"               # or "line": each line whole from its start
fallback = "title"            # artist and title (muted) while there are no lyrics; "hide": nothing
max_length = 60               # long lines keep their end (the newest words)
```

- Placeholders: `{line}` (what is shown: the words sung so far, the whole line with
  `reveal = "line"`, `♪` in a music break), `{full_line}` (the whole current line), `{next}`
  (the next line), `{title}`, `{artist}`, `{album}`, `{status}` (`playing`, `paused`),
  `{source}` (`local file`, `LRCLIB`, `LRCLIB (cached)`), `{icon}` (a note, or pause). Default
  format `{icon} {line}`. The tooltip shows the song, the next line, where the lyrics come from
  and whether the word times are estimated.
- **Where the lyrics come from**, in this order: an `.lrc` file in `lyrics_dir` named
  `Artist - Title.lrc` or `Title.lrc` (case does not matter; characters Windows does not allow in
  file names are written `_`; subfolders are not searched; give an absolute path, since a
  relative one depends on the bar's working folder), then the cache, then [LRCLIB](https://lrclib.net) (free, no
  account, no key) if `online` is not `false`. Only synchronized lyrics count; a track that only
  has plain lyrics counts as having none.
- **What goes over the network:** with `online = true` (the default) the title, artist, album
  and length (whole seconds) of each track that is not in the cache are sent to `lrclib.net`
  over HTTPS (system proxy settings), with the user agent
  `tessera-bar/<version> (https://github.com/axelcypher/windowmanager)`. If that finds nothing,
  a search with the title and artist follows (decorations like "(Official Video)" removed).
  Nothing else is sent, and nothing at all with `online = false`. Requests run on worker threads
  with timeouts; a failed request is repeated after 1 minute, then 2, 4, … up to 30 minutes.
- **Cache:** answers are kept in `%LOCALAPPDATA%\Tessera\lyrics` (one small file per track, at
  most 2000 files; the oldest go first). "LRCLIB has nothing" is remembered for three days.
  Deleting the folder is always safe.
- **Word timing:** enhanced LRC files with word time stamps (`<mm:ss.xx>`) are followed exactly.
  For ordinary LRC (one time stamp per line, the usual case) the word times are estimated: the
  words take shares of the line by their number of syllables, about 0.28 s per syllable, but
  never more than 90 % of the time until the next line. Chinese, Japanese and Korean characters
  count as words of their own. `[offset:…]` tags in a file are applied.
- **States:** while paused the line stays as it is, muted, with a pause icon. Before the first
  line, on empty lines and in long instrumental parts (three seconds after a line was sung, when
  the next line is more than a second away) it shows `♪`, as for a track marked instrumental.
  Seeking or skipping is followed at the next reading. Without a media session the widget is
  hidden; without lyrics (or while they are being looked up) it shows what `fallback` says:
  artist and title, muted (the default), or nothing with `fallback = "hide"`.
- **Timing:** while a track plays the session is read every `interval_ms` (default 500 ms, at
  least 100 ms; every 2 s while it is paused or nothing plays, so resuming shows within 2 s) and
  the position is carried forward between readings at the playback rate, so the words do not jump.
  A reading that differs by less than 0.25 s from the running position is ignored as jitter.
  If the words come too early or too late for your player, correct it with `offset_ms`. Between
  readings the bar wakes only when a word appears. The player must report its playback position
  to Windows (Spotify and most players and browsers do); with one that does not, the lyrics stay
  at the start of the song.

### `keyboard-layout` (1 s)

- Placeholders: `{lang}` (`EN`, `DE`, …), `{name}` (`en-US`), `{icon}`. Default `{icon} {lang}`.
  Reports the input language of the window you type in: the window with the keyboard focus in
  the foreground application, for apps from the Store the app's content window (not its frame,
  which belongs to another process), for classic console windows the console host's language.

### `uptime` (30 s)

- Placeholders: `{uptime}` (`3d 4h 12m`), `{days}`, `{hours}`, `{minutes}`, `{icon}`. Default
  format `{icon} {uptime}`.

### `custom` (10 s)

Runs `command` and shows the first non-blank line of its output.

- Placeholders: `{output}`, `{icon}`. Default format `{icon} {output}`.
- The command line is split like `exec` (Windows quoting rules) and started directly, without a
  shell and without a console window; write `cmd /c …` or `powershell -NoProfile -Command …`
  for shell features. It runs in your home folder.
- A program without a path is searched in Tessera's own folder, the system folder, the Windows
  folder and then `PATH` (not in the current folder); `.exe` is added to a name without an
  extension. Batch files (`.bat`, `.cmd`, also written as `run.bat.` or `run.bat::$DATA`) must
  be started with `cmd /c`.
- Output is decoded as UTF-8, or in the console's OEM code page when it is not valid UTF-8;
  control characters and escape sequences are removed and the line is limited to 256
  characters.
- A command that runs longer than 10 s is terminated together with every process it started.
  At most one run per widget is in flight; a slow command never delays other widgets.
- Hidden while the command fails.

### `text` and `separator`

- `text`: `{label}`, `{icon}`; default `{icon} {label}`.
- `separator`: `{label}` (default `|`) in the muted colour.

### `power`

An icon that opens a menu with **Lock**, **Sleep**, **Sign out**, **Restart…** and
**Shut down…** on left or right click. Restart and shut down ask for confirmation first.

- **Sleep** uses classic sleep where the computer has it. Computers with *Modern Standby*
  (most current laptops) have no classic sleep; on them the bar turns the display off, which is
  how Windows enters Modern Standby. An entry the computer cannot do is shown disabled.
- When an action fails (for example because a policy forbids it), a message box says why.
- `menu` replaces the entries. An entry is a built-in action — `lock`, `sleep`, `hibernate`,
  `sign-out`, `restart`, `shut-down`, `display-off` or `separator` — or a table with a `label`
  and either an `action` or a `command` (any `tesserac` command, e.g. `exec`), and optionally
  `confirm = true/false` to ask first (or not). Labels are shown as written (`&` included):

```toml
[bar.widgets.power]
menu = [
  { action = "lock", label = "Sperren" },
  { action = "sleep", label = "Energie sparen" },
  "hibernate",
  "separator",
  { action = "restart", label = "Neu starten…" },
  { action = "shut-down", label = "Herunterfahren…" },
  { label = "Firmware-Einstellungen", command = "exec shutdown /r /fw /t 0", confirm = true },
]
```

## Mouse actions

| Widget | Left | Right | Middle | Wheel |
|--------|------|-------|--------|-------|
| `workspaces` | focus the workspace | – | – | previous / next workspace |
| `layout` | next layout | previous layout | – | previous / next layout |
| `clock` | toggle `alt_format` | calendar | – | – |
| `memory`, `disk` | toggle `alt_format` | – | – | – |
| `volume`, `microphone` | toggle mute | slider | – | ± `step` |
| `brightness` | – | slider | – | ± `step` |
| `wifi`, `bluetooth`, `gpu`, `weather` | toggle `alt_format` | – | – | – |
| `tray` | hidden icons | hidden icons | – | – |
| `taskbar` | bring the program to the front; minimize or next window when it is in front | menu of its windows | – | – |
| `media` | play / pause | next track | previous track | – |
| `power` | menu | menu | – | – |
| any widget with `alt_format` | toggle `alt_format` | – | – | – |

A configured `on_*` action replaces the built-in behaviour of that button. `exec` commands are
run by the bar itself (with the user's normal rights, also when Tessera runs elevated); all other
commands are sent to the daemon. A click counts
when the button is pressed and released over the same widget (for workspaces: the same button).
The bar never takes the keyboard focus.

### Bar actions

Besides `tesserac` commands, the `on_*` options accept these actions of the bar itself (in a
list they can be mixed with commands and run in order):

| Action | Meaning |
|--------|---------|
| `toggle-alt` | Switch between `format` and `alt_format`. |
| `popup` | Open or close the widget's popup: the calendar of a `clock`, the slider of `volume` (and `microphone`, `brightness`), the menu of `power`. |
| `toggle-mute` | Mute or unmute (`volume`, `microphone`). |
| `increase`, `decrease` | Change the level by `step` (`volume`, `microphone`, `brightness`). |
| `play-pause`, `next-track`, `previous-track` | Control the media session (from any widget). |
| `refresh` | Sample the polled sources now (e.g. run custom commands again; the weather only when its last forecast is older than five minutes and no retry after a failure is pending). |

An action that means nothing for a widget (e.g. `toggle-mute` on a clock) does nothing.

```toml
[bar.widgets.clock]
on_click = "popup"
on_right_click = "toggle-alt"
week_numbers = true

[bar.widgets.volume]
step = 5
on_middle_click = "exec cmd /c start ms-settings:sound"
```

### Popups

Popups open next to their widget (below a top bar, above a bottom bar) in the bar's colours and
font size. They close with Escape, when you click elsewhere, or when their widget's button is
pressed again.

- **Calendar** (`clock`): the month with today highlighted; the arrows (or the mouse wheel)
  change the month, a click on the title returns to today. Month and weekday names are English.
- **Slider** (`volume`, `microphone`, `brightness`): drag or click the track, scroll over it
  (by the widget's `step`), or click the speaker / microphone button to mute. The value follows
  changes made elsewhere. While the brightness is dragged, only the latest value is sent to the
  display.

## Multiple monitors

Every monitor selected by `monitors` gets its own bar, with the workspaces, layout and title of
that monitor:

```toml
[bar]
monitors = [0, 2]
```

- `"all"` – every monitor; `"primary"` – the primary monitor only; a list – the monitors with
  these indices or names, and the primary monitor for `"primary"`, e.g. `[0, "DELL U2720Q"]` or
  `["primary", "DELL U2720Q"]`.
- Indices are the window manager's monitor indices, as shown by `tesserac state` and used in
  commands such as `focus-monitor`. The bar matches its monitors to the window manager's by
  their device id, so the numbering is always the window manager's. While the daemon is not
  running, monitors are numbered from left to right (then top to bottom), which is also the
  window manager's default order.
- A name matches a monitor whose `[[monitors]]` entry has this `name`, whose model name (see
  `tesserac monitor-information`) contains it, or whose device id is it; case does not matter.
  Names keep working when the numbering changes, e.g. when a laptop is docked.
- Bars appear and disappear as monitors are connected, disconnected or rearranged, and follow
  resolution and scaling changes (changes are applied 300 ms after the last display event).

### Different bars per monitor

`[[bar.overrides]]` entries change the bar on some monitors. Every option an entry gives
replaces the `[bar]` option on the monitors its `monitors` selects (same syntax as
`bar.monitors`; default: every monitor); when several entries select a monitor, later entries
win. Everything else (colours, fonts, the widget settings) is shared.

| Option | Description |
|--------|-------------|
| `monitors` | The monitors the entry applies to. |
| `position`, `height`, `margin`, `padding` | As in `[bar]`. |
| `left`, `center`, `right` | The widgets of the sections on these monitors. |

A full bar on the main monitor and a slim bar at the bottom of a portrait monitor:

```toml
[bar]
left = ["workspaces", "layout", "title"]
center = ["clock"]
right = ["media", "cpu", "memory", "volume", "power"]

[[bar.overrides]]
monitors = ["DELL P2419H"]
position = "bottom"
height = 26
left = ["workspaces", "title"]
center = []
right = ["clock"]
```

Only the data sources of widgets that are placed on a bar of a connected monitor run.

## Examples

### Minimal

```toml
[bar]
height = 26
left = ["workspaces"]
center = []
right = ["clock"]
```

### A yasb-like Catppuccin Mocha theme

Floating pills on a transparent bar, with a margin so that the pills float over the wallpaper:

```toml
[bar]
height = 34
margin = { top = 6, left = 10, right = 10 }
padding = 0
background = "#00000000"
foreground = "#cdd6f4"
accent = "#cba6f7"
muted = "#6c7086"
warning_color = "#f9e2af"
critical_color = "#f38ba8"
widget_background = "#1e1e2ef2"
widget_corner_radius = 10
widget_spacing = 8
widget_padding = 10
font_family = "Segoe UI Variable Text"
font_size = 12.5
left = ["workspaces", "layout", "title"]
center = ["clock"]
right = ["media", "cpu", "memory", "network", "volume", "battery", "power"]

[bar.widgets.workspaces]
hide_empty = true

[bar.widgets.layout]
foreground = "#89b4fa"

[bar.widgets.title]
max_length = 50
foreground = "#a6adc8"

[bar.widgets.clock]
format = "%a %d %b  %H:%M"
alt_format = "%A, %d %B %Y  %H:%M:%S"
foreground = "#f5c2e7"
tooltip = "%A, %d %B %Y"

[bar.widgets.cpu]
foreground = "#a6e3a1"
warning = 70
critical = 90

[bar.widgets.memory]
foreground = "#94e2d5"
warning = 80
critical = 95

[bar.widgets.network]
foreground = "#89dceb"

[bar.widgets.volume]
foreground = "#fab387"

[bar.widgets.media]
max_length = 40
foreground = "#b4befe"

[bar.widgets.power]
foreground = "#f38ba8"
```

### A custom command widget

The current temperature from wttr.in every 10 minutes; a click opens the forecast:

```toml
[bar]
right = ["weather", "clock"]

[bar.widgets.weather]
type = "custom"
command = "curl -s wttr.in/?format=%t"
interval_ms = 600000
icon = "\uE706"
max_length = 12
tooltip = "Temperature: {output}"
on_click = "exec cmd /c start https://wttr.in"
```

A PowerShell example (the number of running processes, refreshed every 30 s):

```toml
[bar]
right = ["processes"]

[bar.widgets.processes]
type = "custom"
command = "powershell -NoProfile -NonInteractive -Command (Get-Process).Count"
interval_ms = 30000
format = "{output} processes"
```

## Migrating from komorebi-bar

`tesserac migrate --bar path\to\komorebi.bar.json` converts a komorebi-bar configuration
(together with `komorebi.json` and your hotkeys) into `tessera.toml`:

- The widgets of `left_widgets`, `center_widgets` and `right_widgets` become `left`, `center`
  and `right`. A section the file does not have stays empty (Tessera's default widgets are not
  added), and a kind used more than once gets numbered names (`clock`, `clock-2`).
- `monitor`, `height`, `font_family`, `font_size`, `widget_spacing`, `background`,
  `transparency_alpha` and the widgets' `data_refresh_interval` are converted. Of the colours,
  only `background` and a **Catppuccin** `theme` (accent, background, text, muted, border,
  warning and critical colours) are converted; a Base16 theme is reported, not converted.
- `position` is approximated: Tessera bars are attached to the top or the bottom edge, so a bar
  that starts far below the top edge of its monitor goes to the bottom and a small offset from
  the top left corner becomes a margin. The width is not converted.
- Everything else (graphical clocks, `label_prefix = "Text"`, `frame`, `grouping`, widgets
  without an equivalent, ...) is listed in the migration report, see
  [migration.md](migration.md#komorebibarjson) for the complete mapping.

## Migrating from yasb

`tesserac migrate --yasb path\to\config.yaml` converts a yasb bar: the bars and their screens,
the placed widgets with their labels (placeholders translated, HTML markup removed), callbacks,
intervals and the widget options Tessera has, and from `styles.css` (next to `config.yaml`, or
`--yasb-styles`) the fonts, colours, paddings, margins, corner radii and borders of the bar, the
widgets and the workspace buttons. Everything that is not converted is listed in the report;
see [migration.md](migration.md#yasb) for the complete mapping.

## Command line and exit codes

```text
tessera-bar [--config <path>] [--parent-pid <pid>] [--log-level <level>] [--stats <seconds>]
```

| Option | Meaning |
|--------|---------|
| `--config <path>` | Configuration file instead of the standard `tessera.toml`. |
| `--parent-pid <pid>` | Exit when this process ends (the daemon passes its own id). |
| `--log-level <level>` | `error`, `warn`, `info`, `debug` or `trace` (default: `[daemon] log_level`). `TESSERA_LOG` overrides both. |
| `--stats <seconds>` | Log the bar's own resource use every `<seconds>` seconds (at least 10), see [Performance](#performance). |

Only one bar runs per user session; a second instance exits with "tessera-bar is already
running". Logs are written to `%LOCALAPPDATA%\Tessera\logs\tessera-bar.*.log`. The log level is
read at start; changing `[daemon] log_level` takes effect when the bar is started again. Every
other change of the `[bar]` section (and of `[layout] cycle`) is applied while it runs; a change
that makes the configuration invalid is logged and the previous configuration stays active.

| Exit code | Meaning |
|-----------|---------|
| 0 | Stopped normally: the daemon exited, the bar was disabled, the session ended, or it was asked to close. |
| 1 | Fatal error (no graphics, a crash). The daemon restarts the bar with a growing delay. |
| 2 | Invalid command line. |
| 3 | Another instance is already running. |

## Performance

The bar is designed to stay below 0.5 % CPU while idle and below 40 MB of memory:

- Nothing is polled that is not shown: every data source runs only when a widget of its kind is
  placed, each at its own interval; two widgets of the same kind share one source.
- Volume and media are event driven; the window manager state is pushed by the daemon; the
  taskbar follows window changes through WinEvents.
- The `lyrics` widget reads the media session every 0.5 s while a track plays (every 2 s while
  it is paused or nothing plays) and otherwise wakes only when a word appears; the bar is redrawn only when the
  shown text changes.
- The clock ticks once a minute unless the visible format shows seconds.
- Unchanged readings are not passed on; bursts of updates are coalesced into one refresh.
- Only the widgets affected by an update are refreshed, only bars whose text actually changed
  are redrawn, and only the text of changed widgets is laid out again.
- Rendering uses the GPU through Direct2D and DirectComposition (the WARP software renderer
  when no GPU is available); nothing is drawn while the bar is hidden.
- Slow work (disk queries, custom commands, the daemon connection, media) runs on worker threads
  and never blocks the bar. Wi-Fi, Bluetooth, brightness, GPU and weather each have a thread of
  their own, started only while such a widget is placed, so a slow reading delays only its own
  widget.
- Polling pauses while the session is locked or the display is off (the media session is not
  read either), also for sources that start meanwhile and for a bar that starts in a locked
  session, and everything is sampled again at once when the bar becomes visible.
- Window manager events (focus, windows, workspaces) only update the widgets; the bars and
  their sources are only reconsidered when the monitors' indices or names change.
- Repeated identical problems (for example a daemon connection that keeps failing the same way)
  are logged once, not every few seconds.

Short intervals cost CPU: `interval_ms = 100` on a `cpu` widget wakes the bar ten times per
second. The `gpu` widget's counters are the most expensive built-in reading (one counter per
process and GPU engine); check its cost with `--stats` before shortening its interval. Custom commands start a process every interval, which is far more expensive than any
built-in widget; prefer intervals of a minute or more for them.

To check the targets on your system, set `[daemon] start_bar = false` (so that the daemon does
not start its own bar) and run `tessera-bar --stats 60` from a terminal. Every minute the log
gets a line of this form:

```text
working set <n> MB, private <n> MB, peak working set <n> MB, CPU <p> % (<ms> ms in <s> s), handles <n>, GDI <n>, USER <n>
```

CPU is measured like Task Manager does (a share of all logical processors). When the bar exits,
a summary with the average CPU use and the highest memory use is logged. The working set
includes the graphics driver's mappings, which depend on the GPU and driver; private bytes are
the bar's own memory.

## Troubleshooting

**No bar appears.** Check that `[bar] enabled` and `[daemon] start_bar` are `true`, then look at
the log `%LOCALAPPDATA%\Tessera\logs\tessera-bar.*.log`. Run `tessera-bar --log-level debug`
from a terminal to see the log on the console. `tesserac check` validates the configuration.

**Icons are shown as empty boxes.** The icon font is missing. Windows 11 ships Segoe Fluent
Icons; on Windows 10 the bar falls back to Segoe MDL2 Assets, which lacks a few glyphs. Install
Segoe Fluent Icons, or set `icon_font_family` and the `icon` of the widgets to a font you have.

**The workspaces show "Tessera offline", the layout and title widgets are empty.** They need
the window manager daemon. The
bar connects automatically when the daemon starts and shows them again within a few seconds.

**Windows overlap the bar.** Keep `reserve_space = true`. With `reserve_space = false` the bar
floats above the work area; configure a work area offset in the window manager
(`general.global_work_area_offset` or a `[[monitors]]` `work_area_offset`) of at least the bar's
height and margins, so that tiled windows leave room for it. `tesserac check` warns when no
offset does. With `reserve_space = true` an offset comes on top of the reserved band.

**The bar hides or does not hide over fullscreen applications.** That is `hide_on_fullscreen`.
Windows decides what counts as fullscreen; a maximised window is not fullscreen.

**Scrolling over the bar does nothing.** Windows delivers the mouse wheel to the window under
the cursor only with *Settings → Bluetooth & devices → Mouse → Scroll inactive windows when
hovering over them* enabled (the default).

**The backdrop has no effect.** All backdrops need a translucent `background` (an alpha below
`ff`, e.g. `"#1e1e2e80"`). Mica needs Windows 11 22H2 or newer and always shows its inactive,
non-transparent appearance (see [Backdrops](#backdrops)); use `blur` or `acrylic` instead.

**A custom widget stays empty.** The command failed, printed only blank lines, or took longer
than 10 s; the log shows why. Built-in shell commands need `cmd /c`, e.g.
`command = "cmd /c echo hello"`.

**The media widget is empty.** Only applications that integrate with the Windows media controls
(the overlay shown when pressing a media key) are visible to the bar.

**The battery widget is missing.** Desktops without a battery do not show it.

**The uptime looks too long.** With *Fast Startup* enabled, shutting down hibernates the kernel,
so the uptime only resets on a restart.

**The work area stays reduced after the bar was killed.** The bar releases its reserved space on
every exit, also after a crash (a panic, or an access violation in a driver or system library).
Only when its process is killed forcefully (Task Manager, `taskkill /f`) or aborts can the
space stay reserved until Explorer notices; restarting the bar or Explorer fixes it.

**Running as administrator.** The bar runs with the user's normal rights, also when the daemon
runs elevated (the daemon starts it unelevated). Started elevated by hand, it still receives
Explorer's notifications (Explorer restarts, fullscreen applications), which Windows would
otherwise block between processes of different integrity levels.

**Without Explorer (another shell).** The bar cannot reserve its band without Explorer; it then
stays above other windows instead and becomes a normal reserved bar again once Explorer starts.
