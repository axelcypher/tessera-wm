# Migrating from komorebi

`tesserac migrate` converts a komorebi setup into a `tessera.toml`:

| komorebi file | Converted into |
|---|---|
| `komorebi.json` (static configuration, with its custom layout files) | `[general]`, `[layout]`, `[layouts]`, `[border]`, `[transparency]`, `[animation]`, `[stackbar]`, `[[monitors]]`, `[[rules]]` |
| `applications.json` (application specific configuration) | `[[rules]]` |
| `whkdrc` **or** `komorebi.ahk` | `[hotkeys]` (Tessera has built-in hotkeys) |
| `komorebi.bar.json` | `[bar]` |
| yasb's `config.yaml` and `styles.css` (instead of `komorebi.bar.json`) | `[bar]`, `[[bar.overrides]]`, `[layout] cycle` |

Every decision is written to a report next to the configuration
(`tessera.migration-report.md`) in three groups: **migrated** (converted 1:1), **approximated**
(converted with a behavioural difference) and **skipped** (needs manual attention). Every key of
every JSON object and every hotkey line that is not converted is listed — nothing is dropped
silently.

## Running the migration

```powershell
tesserac migrate --dry-run --report      # preview: TOML on stdout, report on stderr
tesserac migrate                         # write %USERPROFILE%\.config\tessera\tessera.toml
tesserac check                           # validate the result (migrate already did)
```

| Option | Meaning |
|---|---|
| `--komorebi <file>` | `komorebi.json`. Default: `%KOMOREBI_CONFIG_HOME%\komorebi.json`, else `%USERPROFILE%\komorebi.json`. |
| `--applications <file>` | `applications.json`. Default: the file(s) named by `app_specific_configuration_path` (resolved relative to `komorebi.json`), else `applications.json` next to `komorebi.json`. |
| `--whkd <file>` | `whkdrc`. Default: next to `komorebi.json`, else `%WHKD_CONFIG_HOME%\whkdrc` or `%USERPROFILE%\.config\whkdrc`. |
| `--ahk <file>` | `komorebi.ahk` (only used when no whkdrc is migrated). |
| `--bar <file>` | `komorebi.bar.json`. Default: next to `komorebi.json` (not with `--yasb`). |
| `--yasb <config.yaml>` | Migrate a yasb bar (see [yasb](#yasb)). |
| `--yasb-styles <styles.css>` | yasb's stylesheet. Default: `styles.css` next to `config.yaml`. |
| `--output <file>` | Where to write (default: the user configuration). |
| `--dry-run` | Print the TOML to stdout only (`tesserac migrate --dry-run > tessera.toml` works). |
| `--report` | Also print the report (Markdown) to stderr. |
| `--force` | Overwrite an existing file, and write the result even if it is invalid. |

When `--komorebi` is given, `applications.json` and `komorebi.bar.json` are only taken from that
file's references or its directory, never from the home directory. Files may be UTF-8 or UTF-16.

The result is validated together with the machine defaults and policy, exactly as `tesserac
check` would do after writing it. An invalid result — one that is invalid on its own or
conflicts with valid machine files — is **not written** (exit code 1) unless `--force` is given;
the errors are printed. Machine files that are broken on their own (e.g. a policy with a typo)
are not the migration's fault: the result is written and the problem is printed as a warning.
Status messages go to stderr, the TOML (with `--dry-run`) to stdout.

After migrating, stop whkd/AutoHotkey (Tessera's hotkeys replace them) and komorebi, then run
`tesserac start`. If a hotkey file yields no binding at all, Tessera's default bindings are used
and `migrate` prints a warning.

## komorebi.json

### Global options

| komorebi | Tessera | Notes |
|---|---|---|
| `window_hiding_behaviour` | `general.window_hiding` | `Hide`, `Minimize` 1:1; `Cloak` → `"hide"` (approximated: cloaking relies on undocumented APIs). |
| `cross_monitor_move_behaviour` | `general.cross_monitor_move` | `Insert`, `Swap`, `NoOp`. |
| `window_container_behaviour` | `general.new_window` | `Create` → `"create"`, `Append` → `"append"`. |
| `unmanaged_window_operation_behaviour` | `general.unmanaged_window_operation` | `Op`, `NoOp`. |
| `float_override` | `general.float_override` | |
| `resize_delta` | `general.resize_delta` | Clamped to 1–2000. |
| `mouse_follows_focus` | `general.mouse_follows_focus` | |
| `focus_follows_mouse` | `general.focus_follows_mouse` | Any implementation (`Komorebi`, `Windows`) → `true`; `null` → `false`. |
| `global_work_area_offset` | `general.global_work_area_offset` | Converted: komorebi subtracts `right`/`bottom` from the size after moving by `left`/`top`; Tessera uses plain insets (`right − left`, `bottom − top`, saturating). |
| `slow_application_compensation_time` | `general.slow_start_delay_ms` | Capped at 10 s. |
| `default_workspace_padding`, `default_container_padding` | `layout.workspace_padding`, `layout.container_padding` | Missing values get komorebi's default of 10. `layout.scale_with_dpi = false` keeps komorebi's physical pixel gaps. |
| `border` | `border.enabled` | |
| `border_width`, `border_offset` | `border.width`, `border.offset` | Clamped to 0–50 / −50–50. |
| `border_colours.single/stack/monocle/floating/unfocused` | `border.colors.*` | `"#rrggbb"`, `{r,g,b}` and `0x00BBGGRR` numbers. Other keys are skipped. |
| `border_style` | `border.style` | `Rounded`, `Square`, else `system`. |
| `border_implementation` | `border.implementation` | `Windows` → `"system"`, `Komorebi` → `"overlay"`. |
| `border_z_order` | — | Skipped: overlay borders are always directly behind the window. |
| `transparency`, `transparency_alpha` | `transparency.enabled`, `transparency.alpha` | |
| `animation.enabled/duration/fps/style` | `animation.*` | Per-animation-type objects use their first value; unknown styles → `ease-out-cubic` (approximated). Other keys are skipped. |
| `stackbar.mode/height` | `stackbar.mode`, `stackbar.height` | |
| `stackbar.tabs.width/focused_text/unfocused_text/background/font_family/font_size` | `stackbar.tab_width`, `focused_text`, `unfocused_text`, `unfocused_background`, `font_family`, `font_size` | |
| `theme` (Catppuccin) | `border.colors`, `stackbar` colours, `bar` colours | All four flavours (`Latte`, `Frappe`, `Macchiato`, `Mocha`) with komorebi's defaults for colours the theme does not name. `unfocused_locked_border` is skipped. |
| `theme` (Base16 and others) | — | Skipped and reported: the palettes reference external colour schemes. |
| `display_index_preferences` | `monitors[i].match.serial` or `.id` | komorebi compares with the serial number **or** the device id. Values containing `&`, `UID`, `#` or `\` are device ids (`match.id`), everything else serial numbers (`match.serial`). |
| `monitor_index_preferences` | — | Rectangle preferences cannot identify a monitor; skipped (use `[monitors.match]`). |
| `app_specific_configuration_path` | — | The referenced file(s) are migrated as applications.json (see above); reported as skipped when not found. |
| `bar_configurations` | — | Only one bar configuration is migrated (pass it with `--bar`). |
| `invisible_borders`, `active_window_border`, `active_window_border_colours` | — | Deprecated in komorebi; skipped. |
| anything else | — | Reported as skipped ("has no Tessera equivalent"). |

Options that `komorebi.json` does not set use Tessera's defaults, which can differ from
komorebi's (the report says so). Monitors without `display_index_preferences` are assigned from
left to right, komorebi uses the Windows enumeration order (approximated).

### Monitors and workspaces

| komorebi | Tessera | Notes |
|---|---|---|
| `monitors[i]` | `[[monitors]]` entry `i` | |
| `monitors[i].work_area_offset` | `monitors[i].work_area_offset` | Converted like the global offset. |
| `monitors[i].container_padding/workspace_padding` | the paddings of every workspace of the monitor that does not set its own | |
| `monitors[i].window_based_work_area_offset(_limit)`, `wallpaper`, `floating_layer_behaviour` | — | Skipped. |
| `workspaces[j].name` | `workspaces[j].name` | Empty names are replaced by the position (`"1"`, ...); duplicate names on one monitor are made unique (`"dev (2)"`), and rules follow the new name. |
| `workspaces[j].layout` | `workspaces[j].layout` | `BSP`, `Columns`, `Rows`, `VerticalStack`, `RightMainVerticalStack`, `HorizontalStack`, `UltrawideVerticalStack`, `Grid`, `Scrolling`. Unknown names are skipped. |
| `workspaces[j].custom_layout` | `[layouts.<file name>]` + `layout = "custom:<file name>"` | The JSON layout file is converted (YAML is reported). Different files with the same file name get distinct names (`wide`, `wide-2`). |
| `workspaces[j].layout_rules` | `workspaces[j].layout_rules` | `{ "5": "Grid" }` → `{ min_windows = 5, layout = "grid" }`. |
| `workspaces[j].custom_layout_rules` | `workspaces[j].layout_rules` with custom layouts | |
| `workspaces[j].container_padding/workspace_padding` | same keys | |
| `workspaces[j].tile` | `workspaces[j].tiling` | |
| `workspaces[j].layout_flip` | `workspaces[j].flip` | |
| `workspaces[j].layout_options.scrolling.columns` | `layout.scrolling_columns` | Global in Tessera (approximated; the largest value wins if workspaces differ). Other layout options (`grid.rows`, `center_focused_column`) are skipped. |
| `workspaces[j].initial_workspace_rules` | `[[rules]]` with `workspace`, `monitor`, `enforce = "initial"` | |
| `workspaces[j].workspace_rules` | `[[rules]]` with `enforce = "always"` | |
| `workspaces[j].float_override`, `window_container_behaviour(_rules)`, `apply_window_based_work_area_offset`, `floating_layer_behaviour`, `layer`, `work_area_offset`, `wallpaper` | — | Per-workspace overrides are not supported; skipped. |

### Rules

| komorebi | Tessera |
|---|---|
| `ignore_rules` and its old name `float_rules` | `action = "ignore"` |
| `manage_rules` | `action = "manage"` |
| `floating_applications` | `action = "float"` |
| `layered_applications` | `options = ["layered"]` (no action: tooltips, tool windows and popups of the application stay unmanaged) |
| `tray_and_multi_window_applications` | `options = ["tray-and-multi-window"]` |
| `object_name_change_applications` | `options = ["object-name-change"]` |
| `slow_application_identifiers` | `options = ["slow-start"]` |
| `border_overflow_applications` | `options = ["border-overflow"]` (no effect) |
| `transparency_ignore_rules` | `transparency = false` |
| `remove_titlebar_applications` | `titlebar = false` |

An identifier `{ "kind": ..., "id": ..., "matching_strategy": ... }` becomes a condition on
`exe` (`Exe`), `class` (`Class`), `title` (`Title`) or `path` (`Path`). A list of identifiers
becomes one rule whose conditions must all match. The old `["Exe", "x.exe"]` form is accepted.

| `matching_strategy` | Tessera condition |
|---|---|
| `Legacy` or missing | `Exe`/`Path`: equals. `Class`/`Title`: **starts with or ends with** the id (a regex `^(?:id)\|(?:id)$` with the id escaped), as komorebi does. |
| `Equals` / `DoesNotEqual` | `"id"` / `{ equals = "id", negate = true }` |
| `StartsWith` / `DoesNotStartWith` | `{ starts_with = "id" }` (`negate = true`) |
| `EndsWith` / `DoesNotEndWith` | `{ ends_with = "id" }` (`negate = true`) |
| `Contains` / `DoesNotContain` | `{ contains = "id" }` (`negate = true`) |
| `Regex` | `{ regex = "id" }` |

Tessera compares case-insensitively unless `case_sensitive = true`. Rules that cannot work (an
invalid regular expression, an unknown kind or strategy) are skipped and reported.

## applications.json

Each application entry becomes one rule per identifier, named after the application:

| Category | Tessera |
|---|---|
| `ignore` | `action = "ignore"` |
| `float` (komorebi's old name of `ignore`) | `action = "ignore"` — such windows stay unmanaged (approximated note in the report) |
| `manage` | `action = "manage"` |
| `floating` | `action = "float"` |
| `layered` | `options = ["layered"]` (no action) |
| `tray_and_multi_window` | `options = ["tray-and-multi-window"]` |
| `object_name_change` | `options = ["object-name-change"]` |
| `slow_application` | `options = ["slow-start"]` |
| `border_overflow` | `options = ["border-overflow"]` |
| `transparency_ignore` | `transparency = false` |
| anything else | skipped and reported |

Only the JSON format is supported (convert `applications.yaml` with komorebic first).

You do not need to migrate komorebi's community file itself: Tessera downloads it and keeps it
up to date on its own, below your rules (`[community_rules]`, see
[configuration.md](configuration.md#community_rules)). Migrate your own `applications.json` (or
the entries you changed) only.

## whkdrc

| whkd | Tessera | Notes |
|---|---|---|
| `alt + h : komorebic focus left` | `"alt+h" = "focus left"` | Keys are canonicalized (`oem_4` → `bracketleft`, `return` → `enter`, ...). |
| `... : komorebic a; komorebic b` (also `&&`) | a list of commands | |
| `... : wt.exe` (a plain `.exe` call) | `exec wt.exe` | Executed directly, no shell. |
| `... : <other shell command>` | `exec pwsh -NoProfile -WindowStyle Hidden -Command "..."` | Per `.shell` (`pwsh`, `powershell`, `cmd`). Started without a console window. |
| `# comment`, trailing ` # comment` | — | A `#` inside quotes is part of the command. |
| `.shell` | — | Selects the shell for the conversion above. |
| `.pause <keys>` | `"<keys>" = "toggle-pause"` | Approximated: whkd suspended its hotkeys, Tessera pauses window management (its hotkeys stay active). |
| `.pause_hook <command>` | appended to the pause binding: `["toggle-pause", "exec ..."]` | Approximated (reported): runs after toggle-pause with every press of the pause key, as in whkd. A hook that is `komorebic toggle-pause` itself (pausing komorebi together with whkd) is not appended: the pause key toggles the pause already, twice would cancel out. Without `.pause` it is reported and has no effect, as in whkd. |
| commands that use `$wshell` | `exec pwsh ... "$wshell = New-Object -ComObject wscript.shell; ..."` | Approximated (reported): whkd ran all commands in one PowerShell in which it had defined `$wshell`; Tessera starts a new PowerShell per key press, so the command defines it first. `focus-app <exe>` is a faster way to focus an application. |
| other `.` directives | — | Skipped and reported by name. |
| application specific blocks `keys [ Proc : cmd ... ]` | `[hotkeys.bindings."keys"]` with `default` and `apps` | The names are kept: whkd compares them with the *file description* of the focused executable (`Google Chrome`, `Windows Terminal`; the file name without `.exe` when it has none), and Tessera's `apps` entries match the file description too (and the executable name, see [configuration.md](configuration.md#application-specific-bindings)). `Default` becomes `default`. |
| `Proc : Ignore` | `"Proc" = "pass"` | Approximated (reported): whkd swallowed the keys in that application (nothing ran, the application did not receive them either); Tessera passes them to the application. Write `"Proc" = []` to swallow them. |
| `Default : Ignore` | no `default` (the keys are passed on) | Approximated (reported): whkd swallowed the keys in every application without an entry; Tessera passes them on. Write `default = []` to swallow them. |
| lines that restart or reload whkd | — | Not needed (Tessera reloads its hotkeys with the configuration). |
| unknown keys or commands | — | Skipped with the line number. |

A whkdrc replaces Tessera's default bindings completely.

## komorebi.ahk (AutoHotkey v1 and v2)

| AutoHotkey | Tessera |
|---|---|
| `!h::Komorebic("focus left")` | `"alt+h" = "focus left"` |
| `!h::Run, komorebic.exe focus left, , Hide` (v1) / `RunWait("komorebic.exe focus left", , "Hide")` | `"alt+h" = "focus left"` |
| `!h::` + a `{ ... }` block (v2), or lines up to `return` (v1) | all komorebic calls of the block, in order |
| komorebic's AutoHotkey library: `!1::FocusWorkspace(0)`, `!+r::ResizeAxis("horizontal", "increase")` | `"alt+1" = "focus-workspace 0"`, `"alt+shift+r" = "resize-axis horizontal increase"` (CamelCase → kebab-case) |
| Modifiers `!` alt, `^` ctrl, `+` shift, `#` win; `<`, `>`, `*`, `~`, `$` are ignored | |
| A character that needs Shift: `!+_::`, `!?::` | `"alt+shift+minus"`, `"alt+shift+slash"`: the key that produces it on a US keyboard layout, with shift (approximated and reported: check it with another layout) |
| Combinations with `&`, hotstrings, hotkeys without komorebic calls | Skipped and reported with the line number |

## komorebi.bar.json

| komorebi-bar | Tessera | Notes |
|---|---|---|
| (the file exists) | `bar.enabled = true` | |
| `monitor` / `monitor.index` | `bar.monitors = [index]` | Approximated: add more indices to show it elsewhere. `monitor.work_area_offset` is not needed (Tessera's bar reserves its own space). |
| `font_family`, `font_size`, `height`, `widget_spacing` | same keys | |
| `position` (`start` = top left corner in screen coordinates, `end` = size) | `bar.position`, `bar.margin` | Approximated. A bar starting at most twice its height (at least 100 px) below the origin is a top bar with `start.y` as `margin.top`. Further down, it is a top bar when it starts exactly at a common monitor height (720 … 4320 px: the top edge of a monitor below another one) and does not end exactly at the bottom edge of one; `start.y` is then not a margin. Otherwise it is a bottom bar (also a floating one that ends up to 100 px above the bottom edge). Limit: a floating bottom bar whose start happens to be a common height (a 24 px bar at y = 1050 on a 1080p monitor, a 40 px bar at y = 1024) cannot be told from a bar at the top of a monitor below another one and becomes a top bar; the report says so, set `position = "bottom"` by hand. `start.x` → `margin.left`, unless it is negative or more than half the bar's width: then it is the position of a monitor beside the first one and is reported instead. The width is reported, not converted. |
| `background`, `transparency_alpha` | `bar.background` (alpha from `transparency_alpha`, in any order) | |
| `theme` (Catppuccin) | `bar.accent`, `background`, `foreground`, `muted`, `border_color`, `warning_color`, `critical_color` | Base16 is reported. No other colour is converted. |
| `left_widgets`, `center_widgets`, `right_widgets` | `bar.left`, `bar.center`, `bar.right` | All three start empty: a missing section stays empty. Disabled widgets are left out. A kind used more than once gets numbered names (`clock`, `clock-2`, with `type = "clock"`). |
| `Komorebi` widget | `workspaces` (`hide_empty_workspaces` → `hide_empty`), `layout`, `title` (from `focused_container`, or `focused_window` of older versions) | Other parts (`workspace_layer`, `locked_container`, `configuration_switcher`, `workspaces.display`, ...) are reported. |
| `Media`, `Storage`, `Memory`, `Cpu`, `Network`, `Battery`, `Keyboard` | `media`, `disk`, `memory`, `cpu`, `network`, `battery`, `keyboard-layout` | `Storage` is approximated: Tessera's disk widget shows one drive. |
| `Date` | a `date` widget of type `clock` | `MonthDateYear`, `YearMonthDate`, `DateMonthYear`, `DayDateMonthYear`, `{ "Custom": "..." }` → strftime formats. |
| `Time` | `clock` | `TwelveHour(WithoutSeconds)`, `TwentyFourHour(WithoutSeconds)`, `Custom`. Graphical clocks (`BinaryCircle`, ...) → `%H:%M:%S` (approximated). |
| `data_refresh_interval` (seconds) | `interval_ms` | Only for widgets that refresh on an interval; left out (and reported) for a clock, the volume and the other widgets that update on events. |
| `label_prefix` | `"None"` → `icon = ""` | `"Text"` is approximated (an icon is shown). |
| other widget options (`label_suffix`, `show_icon`, ...) | — | Skipped and reported per widget. |
| other widgets (`Update`, `Applications`, ...) and keys (`frame`, `grouping`, `max_label_width`, ...) | — | Skipped and reported. |

### Bar and work area offsets

Users of an external bar usually keep tiled windows clear of it with a top work area offset. How
the migrated offsets work with Tessera's bar depends on `bar.reserve_space`:

* **`komorebi.bar.json`, or a yasb bar that reserves space** (`windows_app_bar: true`, or not
  given): the bar is enabled with `reserve_space = true`. Windows then shrinks the work area by
  the bar's band itself, and work area offsets come on top of it, so the top offsets of the
  monitors that show the bar are reduced by the bar's height (and margins) to avoid a doubled
  gap. With the bar on every monitor the global offset is reduced first; with the bar on some
  monitors (by index) their `[[monitors]]` offsets compensate. An offset of a monitor selected
  by name or as `primary`, which the migration cannot assign to an entry, is reported instead.
* **A yasb bar that floats** (`windows_app_bar: false` → `reserve_space = false`): the bar does
  not reserve space and floats above the windows, like the yasb bar did, so the offsets are kept:
  they are what keeps tiled windows clear of it. The report says when they are smaller than the
  bar (`tesserac check` warns about that as well).
* **No bar configuration, but a top offset:** another bar is assumed and `bar.enabled = false` is
  written (approximated, with a note how to switch).
* **Neither:** Tessera's bar stays enabled (its default); the report says so.

## yasb

```powershell
tesserac migrate --dry-run --report --yasb $env:USERPROFILE\.config\yasb\config.yaml
```

`--yasb` migrates the bar of a yasb configuration together with the komorebi files (which are
found as usual); `komorebi.bar.json` is then only read when `--bar` names it, and the yasb bar
wins. yasb's YAML is read with a YAML 1.2 parser; the `\udb80\udf43` escapes that many yasb
configurations use for Nerd Font icons are accepted. Anchors and aliases (`*name`) work; a file
whose aliases expand to more than 100 000 values (nested aliases grow exponentially) is refused
with a message.

### config.yaml

| yasb | Tessera | Notes |
|---|---|---|
| the first enabled entry of `bars` | `[bar]` (`enabled = true`) | Disabled bars are reported. |
| further `bars` | `[[bar.overrides]]` for their `screens` (position, height, padding, widgets); their screens are added to `bar.monitors` | Approximated: blur and window flags are the same on every monitor; a second bar on a monitor that already has one replaces it there (reported). |
| `screens: ['*']`, `['primary']`, names, `['primary', 'DELL U2720Q']` | `bar.monitors = "all"`, `"primary"`, names, `["primary", "DELL U2720Q"]` | Names are matched against the model, alias and device id (`tesserac monitor-information`); `"primary"` can stand next to them. |
| `alignment.position` | `bar.position` | `alignment.center` is approximated (the bar spans its monitor). |
| `dimensions.height` | `bar.height` | A `width` other than `100%` is reported. |
| `padding` | `bar.padding` (the larger of left and right) | Top and bottom are part of the height. |
| `blur_effect.enabled`, `.acrylic`, `.round_corners` | `backdrop = "blur"` / `"acrylic"`, `corner_radius = 8` | `dark_mode`, `border_color` are reported. |
| `window_flags.windows_app_bar`, `.hide_on_fullscreen` | `reserve_space`, `hide_on_fullscreen` | `always_on_top` is approximated, `auto_hide` reported. |
| `widgets.left` / `center` / `right` | `bar.left` / `center` / `right` | Only placed widgets are migrated, under their yasb names (with `type` when the name is not a Tessera kind). Unplaced widgets are reported. |
| `watch_config`, `watch_stylesheet` | — | Tessera reloads its configuration on change. `komorebi` start/stop commands are not needed. |

Widgets (`type` → Tessera kind):

| yasb widget | Tessera | Placeholders |
|---|---|---|
| `komorebi.workspaces.WorkspaceWidget` | `workspaces` | `label_workspace_btn`, `_active_btn`, `_populated_btn`, `_empty_btn` → `format`, `active_format`, `populated_format`, `empty_format` (`{index}`, `{name}`); `label_offline` → `offline_label`; `hide_if_offline` → `offline_label = ""`; `hide_empty_workspaces` → `hide_empty`; `enable_scroll_switching: false` disables the wheel. `label_zero_index` is approximated (Tessera counts from 1). |
| `komorebi.active_layout.ActiveLayoutWidget` | `layout` | `{icon}`, `{layout_name}` → `{layout}`; `layout_icons` → `icons` (`vertical_stack` → `vertical-stack`, ...; `maximised` is reported); `layouts` → `[layout] cycle`. |
| `yasb.active_window.ActiveWindowWidget` | `title` | `{win[title]}`, `{win[class_name]}`, `{win[process][name]}` → `{title}`, `{class}`, `{exe}`; `max_length`. |
| `yasb.clock.ClockWidget` | `clock` | `{%a %H:%M}` → strftime (`%` in the text around it is escaped). Windows' flags are translated: `%#d`, `%#H`, … (no leading zero) → `%-d`, `%-H`, …; `%#a`, `%#p`, … → `%a`, `%p`, …; `%#c`, `%#x` → `%c`, `%x` (approximated). A format the bar cannot use is reported and the widget keeps its default. `calendar.show_week_numbers` → `week_numbers`; `timezones` is approximated (local time). |
| `yasb.cpu.CpuWidget`, `yasb.memory.MemoryWidget` | `cpu`, `memory` | `{info[percent][total]}`; `{virtual_mem_free}`, `_percent`, `_total`, `_avail`, `_used`, `_outof`. Histograms are reported. |
| `yasb.disk.DiskWidget` | `disk` | `volume_label` → `path` (`"D"` → `D:\`); `{space[used][percent]}`, `{space[used\|free\|total][mb\|gb\|tb]}` → `{percent}%`, `{used:GB}`, ... |
| `yasb.traffic.TrafficWidget` | `network` | `{download_speed}`, `{upload_speed}` → `{down}`, `{up}`. |
| `yasb.volume.VolumeWidget`, `yasb.microphone.MicrophoneWidget` | `volume`, `microphone` | `{icon}`, `{level}` → `{volume}%`; `scroll_step` → `step`. Icon lists are reported (Tessera has its own level icons). |
| `yasb.brightness.BrightnessWidget` | `brightness` | `{icon}`, `{percent}`; `scroll_step` → `step`. |
| `yasb.media.MediaWidget` | `media` | `{title}`, `{artist}`, `{album}`; `max_field_size.label` → `max_length` (approximated). Thumbnails and controls are reported. |
| `yasb.battery.BatteryWidget` | `battery` | `{icon}`, `{percent}`, `{time_remaining}` → `{time}`, `{is_charging}` → `{status}`. |
| `yasb.wifi.WifiWidget`, `yasb.bluetooth.BluetoothWidget` | `wifi`, `bluetooth` | `{wifi_icon}`, `{wifi_name}`, `{wifi_strength}` → `{icon}`, `{ssid}`, `{signal}`; `{device_name}`, `{device_count}`, `{status}` → `{devices}`, `{connected}`, `{state}`. |
| `yasb.gpu.GpuWidget` | `gpu` | `{info[utilization]}`, `{info[mem_used]}` → `{percent}`, `{memory}` (Tessera reads every GPU vendor). |
| `yasb.weather.WeatherWidget` | `weather` | `location`, `units`; `{temp}`, `{min_temp}`, `{max_temp}` → `{temp}{unit}`, ...; `{location}`, `{humidity}`, `{conditions}` → `{place}`, `{humidity}%`, `{condition}`. Open-Meteo needs no `api_key`; at least every 10 minutes. A widget without `location` is not migrated. |
| `yasb.language.LanguageWidget` | `keyboard-layout` | `{lang[language_code]}` → `{lang}`; `{lang[language_code]}-{lang[country_code]}` and `{lang[full_name]}` → `{name}`. |
| `yasb.power_menu.PowerMenuWidget` | `power` | `buttons` → `menu` in file order with their labels (`shutdown`, `restart`, `signout`, `sleep`, `hibernate`, `lock`; `force_*` approximated; `cancel` dropped). |
| `yasb.custom.CustomWidget` | `custom` | `exec_options.run_cmd` → `command` (`use_shell: true` → `cmd /c …`), `run_interval` → `interval_ms` (at least 1 s); `{data}` → `{output}`. JSON output (`{data[key]}`) is reported. |
| `yasb.systray.SystrayWidget` | `tray` | Approximated: a button that opens the taskbar's hidden icons. |
| other widgets (home, notifications, github, taskbar, glazewm, ...) | — | Reported and removed from the bar. |

For every widget:

* `label` / `label_alt` → `format` / `alt_format`. HTML markup (`<span>`) is removed; the text
  and icon characters inside it are kept, so Nerd Font icons need a Nerd Font as
  `bar.font_family` (taken from `styles.css`; the report says when the font does not look like
  one). Placeholders without an equivalent are removed and reported.
* `update_interval` → `interval_ms` (milliseconds; seconds for `disk`, `weather` and `language`,
  as in yasb). Widgets that update on events (the clock, the volume, …) have no interval in
  Tessera: their `update_interval` is left out and reported.
* `callbacks.on_left` / `on_middle` / `on_right` → `on_click` / `on_middle_click` /
  `on_right_click`: `exec …` → `exec …`, `toggle_label` → `toggle-alt`, `toggle_calendar` and
  the `toggle_*_menu` callbacks → `popup` (clock, volume, microphone, brightness, power),
  `toggle_mute` → `toggle-mute`, `do_nothing` → `[]`, `next_layout` / `prev_layout` →
  `cycle-layout next/previous`, `toggle_monocle`, `toggle_tiling`, `toggle_float`,
  `toggle_pause`, `flip_layout`, media controls; other callbacks are reported.
* Visual options (`animation`, shadows, icon lists, thumbnails, ...) are reported together.

### styles.css

The stylesheet is read with a small CSS reader: comments, `:root { --name: value }` variables
with `var(--name, fallback)` (the fallback may be a function such as `rgb(…)`), and plain rules
(`@media` and other at-rules are skipped). Class names and variable names are case-sensitive, as
in yasb: `.TopBar` matches `class_name: 'TopBar'`. Colours may be `#rgb`, `#rrggbb(aa)`, `rgb()`,
`rgba()` (also with percentages), `transparent` and the basic colour names; lengths `px` or `pt`.

| Selector | Properties | Tessera |
|---|---|---|
| `.widget .label` (or `.label`), `*`, `.yasb-bar` (or the bar's `class_name`) | `font-family` (first family), `font-size`, `color` | `font_family`, `font_size`, `foreground`: the rule that styles the text most directly wins (`.label` over `*` over the bar's rule, as in Qt style sheets, which do not inherit them); the losing rules are reported as not migrated |
| `.yasb-bar` | `background(-color)`, `border-radius`, `border` | `background`, `corner_radius`, `border_width` / `border_color` |
| `.widget` | `background(-color)`, `padding` (left), `margin` (left + right), `border-radius` | `widget_background`, `widget_padding`, `widget_spacing`, `widget_corner_radius` |
| `.widget:hover` | `background(-color)` | `widget_hover_background` |
| `.komorebi-workspaces .ws-btn.active` | `background(-color)` or `color` | `accent` |
| `.komorebi-workspaces .ws-btn` | `color` | `muted` |
| a widget's class (`.clock-widget`, the `class_name` option), also with `.label`, `.widget-container` or `:hover` | `color`, `background(-color)`, `font-family`, `font-size`, `font-weight`, `padding`, `margin`, `border-radius`, `border` | the widget's `foreground`, `background` (`hover_background`), `font_family`, `font_size`, `font_weight`, `padding`, `margin`, `corner_radius`, `border_width` / `border_color` |

Every other selector (icons, hover effects, popups, menus, states such as `.label.alt`) and every
unsupported property of a migrated rule is listed in the report. Gradients and images are not
converted.

## After the migration

* Read the report, especially the *Skipped* section.
* `tesserac check` validates the configuration; `tesserac monitor-information` shows the serial
  numbers and ids for `[monitors.match]`.
* komorebic commands work with `tesserac` (`tesserac focus left`, `tesserac komorebic focus left`),
  including `start --whkd --bar`, `stop`, `enable-autostart`, `quickstart`,
  `static-config-schema`, `monitor-information`, `visible-windows` and `log --follow`.
* The complete configuration reference is in [configuration.md](configuration.md).
