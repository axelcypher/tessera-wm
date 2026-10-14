# Migrating from komorebi

`tesserac migrate` converts a komorebi setup into a `tessera.toml`:

| komorebi file | Converted into |
|---|---|
| `komorebi.json` (static configuration, with its custom layout files) | `[general]`, `[layout]`, `[layouts]`, `[border]`, `[transparency]`, `[animation]`, `[stackbar]`, `[[monitors]]`, `[[rules]]` |
| `applications.json` (application specific configuration) | `[[rules]]` |
| `whkdrc` **or** `komorebi.ahk` | `[hotkeys]` (Tessera has built-in hotkeys) |
| `komorebi.bar.json` | `[bar]` |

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
| `--bar <file>` | `komorebi.bar.json`. Default: next to `komorebi.json`. |
| `--output <file>` | Where to write (default: the user configuration). |
| `--dry-run` | Print the TOML to stdout only (`tesserac migrate --dry-run > tessera.toml` works). |
| `--report` | Also print the report (Markdown) to stderr. |
| `--force` | Overwrite an existing file, and write the result even if it is invalid. |

When `--komorebi` is given, `applications.json` and `komorebi.bar.json` are only taken from that
file's references or its directory, never from the home directory. Files may be UTF-8 or UTF-16.

The result is validated together with the machine defaults and policy, exactly as `tesserac
check` would do after writing it. An invalid result is **not written** (exit code 1) unless
`--force` is given; the errors are printed. Status messages go to stderr, the TOML (with
`--dry-run`) to stdout.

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
| other `.` directives | — | Skipped. |
| application specific blocks `keys [ Proc : cmd ... ]` | the `Default` entry | Approximated: per-application bindings are not supported. |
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
| Combinations with `&`, hotstrings, hotkeys without komorebic calls | Skipped and reported with the line number |

## komorebi.bar.json

| komorebi-bar | Tessera | Notes |
|---|---|---|
| (the file exists) | `bar.enabled = true` | |
| `monitor` / `monitor.index` | `bar.monitors = [index]` | Approximated: add more indices to show it elsewhere. `monitor.work_area_offset` is not needed (Tessera's bar reserves its own space). |
| `font_family`, `font_size`, `height`, `widget_spacing` | same keys | |
| `position` (`start` = top left corner, `end` = size) | `bar.position`, `bar.margin` | Approximated: a bar starting more than twice its height (at least 100 px) below the top edge → `position = "bottom"`; otherwise `"top"` with `start.y` as `margin.top`; `start.x` → `margin.left`. The width is reported, not converted. |
| `background`, `transparency_alpha` | `bar.background` (alpha from `transparency_alpha`, in any order) | |
| `theme` (Catppuccin) | `bar.accent`, `background`, `foreground`, `muted`, `border_color`, `warning_color`, `critical_color` | Base16 is reported. No other colour is converted. |
| `left_widgets`, `center_widgets`, `right_widgets` | `bar.left`, `bar.center`, `bar.right` | All three start empty: a missing section stays empty. Disabled widgets are left out. A kind used more than once gets numbered names (`clock`, `clock-2`, with `type = "clock"`). |
| `Komorebi` widget | `workspaces` (`hide_empty_workspaces` → `hide_empty`), `layout`, `title` (from `focused_container`, or `focused_window` of older versions) | Other parts (`workspace_layer`, `locked_container`, `configuration_switcher`, `workspaces.display`, ...) are reported. |
| `Media`, `Storage`, `Memory`, `Cpu`, `Network`, `Battery`, `Keyboard` | `media`, `disk`, `memory`, `cpu`, `network`, `battery`, `keyboard-layout` | `Storage` is approximated: Tessera's disk widget shows one drive. |
| `Date` | a `date` widget of type `clock` | `MonthDateYear`, `YearMonthDate`, `DateMonthYear`, `DayDateMonthYear`, `{ "Custom": "..." }` → strftime formats. |
| `Time` | `clock` | `TwelveHour(WithoutSeconds)`, `TwentyFourHour(WithoutSeconds)`, `Custom`. Graphical clocks (`BinaryCircle`, ...) → `%H:%M:%S` (approximated). |
| `data_refresh_interval` (seconds) | `interval_ms` | |
| `label_prefix` | `"None"` → `icon = ""` | `"Text"` is approximated (an icon is shown). |
| other widget options (`label_suffix`, `show_icon`, ...) | — | Skipped and reported per widget. |
| other widgets (`Update`, `Applications`, ...) and keys (`frame`, `grouping`, `max_label_width`, ...) | — | Skipped and reported. |

### Bar and work area offsets

Users of an external bar usually reserve space with a top work area offset. To avoid two bars or
a doubled gap:

* **`komorebi.bar.json` migrated:** the bar is enabled and the top offsets of the monitors that
  show it are reduced by the bar height (Tessera's bar reserves its own space).
* **No bar configuration, but a top offset:** another bar is assumed and `bar.enabled = false` is
  written (approximated, with a note how to switch).
* **Neither:** Tessera's bar stays enabled (its default); the report says so.

## After the migration

* Read the report, especially the *Skipped* section.
* `tesserac check` validates the configuration; `tesserac monitor-information` shows the serial
  numbers and ids for `[monitors.match]`.
* komorebic commands work with `tesserac` (`tesserac focus left`, `tesserac komorebic focus left`),
  including `start --whkd --bar`, `stop`, `enable-autostart`, `quickstart`,
  `static-config-schema`, `monitor-information`, `visible-windows` and `log --follow`.
* The complete configuration reference is in [configuration.md](configuration.md).
