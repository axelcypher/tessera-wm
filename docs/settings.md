# The settings application

`tessera-settings.exe` edits `tessera.toml` with a graphical interface. It changes only the
values you edit and keeps everything else of the file exactly as it was: comments, blank lines,
the order of the keys, quoting and number formats. You can switch between the settings
application and a text editor at any time.

Open it with a double click on the tray icon, from the tray menu (**Settings**), or directly:

```text
tessera-settings.exe [--config <file>] [--page <page>]
```

| Option | Meaning |
|---|---|
| `--config <file>` | Edit this file instead of `%USERPROFILE%\.config\tessera\tessera.toml`. The tray menu passes the file the daemon uses. |
| `--page <page>` | Open a page: `general`, `layout`, `monitors`, `rules`, `hotkeys`, `appearance`, `bar`, `wallpaper`, `rgb` (lighting), `devices`, `device-layout`, `daemon` (System › Tessera), `updates`, `credentials`, `all`, `advanced` (text editor), `other`. |
| `--help`, `--version` | Print help or the version (to the terminal it was started from). |

The settings window does not stay attached to the terminal it was started from: only `--help`,
`--version`, errors in the arguments and the "already running" message are printed there.
Pressing Ctrl+C in that terminal or closing it does not close the window.

Only one settings window runs per user. Starting it again brings the open window to the front
(also when it is minimized) and the new process exits immediately; its `--config` and `--page`
arguments are ignored then.

The window follows the Windows light/dark setting, is sharp on every monitor (per-monitor DPI
aware) and uses no CPU while you do not interact with it: it draws only on input and when a
background task (talking to Tessera, reading or writing the file) finishes. Reading and writing
the file has its own background task, so saving never waits for Tessera to start or stop.
Closing the window ends the program.

Memory: about 120 MB with Mesa's software OpenGL driver (llvmpipe; measured on Linux, also after
opening every page). With a hardware OpenGL driver the amount depends on the driver.

## The window

* **Title bar**: Tessera draws its own title bar. From the left: the application icon, the
  **areas** as tabs (*Windows*, *Look*, *RGB*, *System*, *File*; a dot in the colour of errors or
  warnings when a page of the area has problems), the empty part, the **search field**, whether
  Tessera is running (a small button with its version; it opens a menu with **Start**, **Stop**
  and the log folder), and the window buttons (minimize, maximize, close). The empty part of the
  title bar moves the window; a double click maximizes it; dragging it to the edge of a monitor
  snaps it; a right click opens the window menu. Pointing at the maximize button shows the snap
  layouts of Windows 11. The window can be resized at every edge, and it is drawn sharp when it
  moves to a monitor with another scaling. If Windows does not let Tessera replace the title bar,
  the window keeps the usual Windows title bar and the row shows no window buttons.
* **Page row**: the pages of the open area as tabs; the open page is underlined, a page with
  problems shows their number in a pill (red: errors, amber: warnings). Clicking the open page's
  tab again goes back from a subpage to the page. On the right: **Undo** (Ctrl+Z) and **Redo**
  (Ctrl+Y), the number of unsaved changes, and, only while there is something to save,
  **Discard changes** (also drops text typed into the text editor) and **Save** (Ctrl+S, also
  when the button is hidden; see [Saving](#saving)); at the far right the **⋯** menu: the edited
  file (its path when you point at it), open the configuration folder, open the log folder,
  [import settings](#import-settings), reload from disk, quit.
* **Areas and pages**:

  | Area | Pages |
  |---|---|
  | Windows | General · Layout & gaps · Monitors · App rules · Hotkeys |
  | Look | Borders & effects · Bar · Wallpaper |
  | RGB | Lighting · Devices · Device layout |
  | System | Tessera (the process: start, sign-in, logs, session, tray, companions) · Updates · Credentials |
  | File | All settings · Text editor · Other settings (only when there are any) |

  An area's tab opens the page of it you looked at last. Every page starts with its title, one
  line about what it is for and, when values of the page differ from the saved file, a chip
  *N changed* (point at it for the list). Pages show their main decision as large tiles to pick
  from (for example the default layout or where the bar is), and the rest as tiles that open a
  **subpage**: each tile shows the current values in one line (values that are not set in grey
  italics), a switch where the setting is just on or off, and the number of problems of its
  subpage. A subpage has a breadcrumb above its title (*Windows › Layout & gaps ›*; both parts go
  back) and its settings in cards below section titles. Rarely changed settings are behind the
  tile **More options**. **Alt+←** or the back button of the mouse go back from a subpage.
* **Reload from disk** reads `tessera.toml` and the machine configuration files (defaults and
  policy) again, for example to see new settings of your administrator. With unsaved changes,
  or text typed into the text editor and not applied, it asks first, because reloading drops
  them; the question says what Undo can bring back (the changes, but not the typed text).
* **Undo** takes back one change at a time, also **Apply text** in the text editor, an import,
  a merge and a reload (**Discard changes**, **Reload from disk**, and the automatic reload when
  another program changed the file): the text they replaced comes back with its comments and
  the values you had changed. Undo works across saving; saving afterwards writes the restored
  state. Undo past a reload of a version that another program wrote brings back your version,
  unsaved; saving it then is a conflict like any change by another program (you choose to
  merge, reload or overwrite, see [Saving](#saving)), so the other version is never overwritten
  without asking. Text typed into the text editor and not applied is not part of the undo
  history.
* **Search** (Ctrl+F, the field in the title bar): type a few letters of a setting's label, its
  key in the file (`resize_delta`, also `resize delta`) or a word of its description; plurals find
  the singular too ("gaps" finds "Gap around each window"). The matches drop down below the field
  with where they are (*Windows › Layout & gaps › Gaps*) and their key, global settings before
  settings of list elements, which say what they belong to ("Workspace padding (per
  workspace)"). Click one (or press Enter for the first) to open its page or subpage, scrolled to
  the setting and with the sections that contain it opened. A setting inside a list or a table of
  named entries (for example `rules[].exe` or `wallpaper.scenes.<name>.background`) opens the page
  at that list. Esc clears the search.
* **Problems** (the line at the bottom): every error and warning of the current values. Click
  the path of a problem to jump to the page or subpage of that setting.
* **Messages** (the result of saving, an automatic reload, errors) appear over the bottom right
  corner of the page, so the page never moves. Information disappears after a few seconds (not
  while the pointer is on it); warnings and errors stay until you close them with ✖. When another
  program changed the file while you have unsaved changes, a message there offers to reload,
  to merge or to keep editing.

Settings are grouped under section titles. Settings whose key name does not explain them have
a label in everyday words and a short help line below it (for example *Float windows of fixed
size* for `general.float_non_resizable`). Hover the label of a setting for its full description
(the same text as in the configuration reference) and its key in the file, e.g.
`general.resize_delta`.

Values with a fixed set of values are choices, on every page and in every list (also on
**All settings**): the values the configuration allows (for example `[wallpaper] span` or a font
weight by name) and the values Tessera knows:

| Field | Values offered |
|---|---|
| Wallpaper of `[wallpaper]`, of a monitor, of a schedule or playlist | The scenes of the file and the installed wallpaper packages (only the built-in ones until the package lists are read) |
| Background and fallback of a scene | The wallpaper packages |
| `rgb.effect` | The effect packages |
| `monitor` of a rule, the monitors of the bar and of a wallpaper widget | The names of the `[[monitors]]` entries and the connected monitors (index and name) |
| `rgb.sample_monitor`, the monitor of `[[wallpaper.monitors]]`, of a schedule, `match.index` | The connected monitors |
| `match.name` and `match.id` of a `[[monitors]]` entry | The names and device ids of the connected monitors |
| `workspace` of a rule | The workspaces of the configuration and of the running Tessera |
| `stack` of a rule | The stack groups the rules use |
| The widgets of the bar's sections | The built-in widgets and those of `[bar.widgets]` |
| Font families of the bar, its widgets, the stackbar and a lyrics widget on the wallpaper | Fonts that come with Windows (any installed font can be typed) |
| `community_rules.exclude` | The entries of the downloaded community rules |
| `match` of an OpenRGB device | The controllers the FX service added by itself |
| `match` of a USB RGB device (QMK, Roccat, Corsair Hydro, HyperX, Gigabyte Fusion 2) | The devices of its backend recognised on this PC, as `vid:pid` with the model, e.g. `1b1c:0c17 (Corsair Hydro H115i Platinum)` (the same list as `tesserac fx usb-devices`; it is read again whenever the Devices page is opened. Listing sends no report and nothing reaches the lights, but it asks every HID device for its manufacturer and product name (its USB string descriptors), which wakes a device that sleeps). *Not set* uses the first suitable device |
| `zone` of a Gigabyte Fusion 2 device | `D_LED1`–`D_LED4` and `LED1`–`LED8` (*not set*: the board's fixed zones together) |
| `from` and `to` of a wallpaper schedule | Every half hour from `00:00` to `24:00` (any other time can be typed) |
| `[wallpaper] max_render_height` | No limit, 720, 1080 (the default), 1440 and 2160 pixels |
| A new application entry of a hotkey, a new entry of `[wallpaper.params]` | The executables of the open windows, the wallpaper packages (the ▾ button next to the name) |
| The executable and the window class of a rule's conditions | The executables and classes of the open windows (the ▾ button next to the text) |
| `path` of a disk widget | The drives of this PC (any folder can be typed) |
| A new entry of a widget's `icons` | The layouts (for `layout`) or the workspaces (for `workspaces`) |

A choice that your file does not set shows *Default (x)*, where x is the value Tessera uses (the
built-in or the administrator's default); picking *Default (x)* removes the value from the file,
picking x itself writes it. Where other values are allowed, **Other value…** shows a text field,
and **Back to list** hides it again. A value that is not in the list is shown and kept. ⓘ next to a field says where its values come from; without them (Tessera
or the FX service does not run) the field is a text field, and ⓘ says how to get the list.
Numbers and sliders stop at the range the configuration allows (the sliders of the Wallpaper and
RGB pages cover all of it, sizes and speeds on a logarithmic scale); a value outside it in the
file stays as it is until you change it (the problems list reports it). The parameter values of
wallpapers, scenes and effects get the slider, switch or colour their package declares, also on
**All settings** (inline TOML when the package is not known). A list of fixed values (for
example the `options` of a rule) offers under **➕ Add** only the values it does not contain
yet. The name field of a new entry says what it names (*layout name*, *mode name*, …).

Fields that do not apply to an entry are not shown: an RGB device shows the fields of its
backend, a bar widget the options of its type, a wallpaper schedule entry the interval and
shuffling only for a playlist of two or more wallpapers. Such fields that are set anyway are
listed below as *Set, but not used* with the reason and **Remove** (`tesserac check` warns about
them too). A value in another spelling that Tessera reads the same (the zone `d_led1` of a
Gigabyte board is `D_LED1`) is shown as that choice and kept as it is written. A number that is
not set shows the value Tessera uses for it (an unset rotation is 0°).

A length (the size and position of a rule's `geometry`, the size of the scratchpad) is a number
with its unit next to it: **px** (pixels, written as a bare number such as `800` or with the
unit, `"800px"`) or **%** (percent of the work area, written as `"50%"`). The number is shown
and written as it is in the file (`"33.3%"` stays 33.3). Switching the unit keeps the number and
changes how it is written; it does not convert: `99` becomes `"99%"`, and switching to px writes
`"99px"` (pixels meant explicitly). Pixels are whole numbers: switching `"12.5%"` to px writes
`"13px"` and shows *rounded from 12.5*; switching back to % (or Undo) brings `"12.5%"` back. A
number typed with its unit (`50%`, `400px`) takes that unit; text that is no length (`inf`,
`1e12`, a fraction of a pixel, more than the pixel range) is not written. A rule geometry so
small that percent was probably meant (for example `width = 99, height = 99`) gets a warning that
suggests the percentages; pixels written with their unit (`"99px"`) do not.

Every list of monitors (which monitors show the bar, the monitors of a bar override and of a
wallpaper widget, also on **All settings**) is the same editor: *every monitor*, *the primary
monitor*, or *these:* with a check box per monitor Tessera knows (the `[[monitors]]` names and the
connected monitors; without Tessera only the names, no monitor is made up), the other entries of
the list (a model name, `"primary"`, a monitor that is not connected) with ✖, and **➕ Add** for
the primary monitor, a model name or a typed index or name (`primary` in any case is the primary
monitor). Switching one monitor keeps all other entries; switching to every or the primary
monitor and back to *these:* brings the list back.

Text, hints, ⓘ, the colours of errors, warnings and success, and disabled fields have a contrast
of at least 4.5:1 against their background in the light and in the dark theme (3:1 for disabled
fields); combo boxes, text fields, number fields, sliders, check boxes and buttons have the same
height.

### Look

The settings use the design system **Latinum Glas** (released by the client, tokens as of
12.12.2026): on Windows 11 the window is glass, a veil of `#161616` at 72 % over the blurred
desktop; cards, fields and everything under the pointer lie on it as steps of white; white is the
only accent (there is no accent colour to choose) and errors, warnings and success have muted
colours. The light theme (when Windows uses the light mode) mirrors it opaque: white cards on a
light grey page and black as the accent, with the same sizes. Only the settings window looks like
this; the bar, the stackbar, the borders, the wallpaper and the widgets keep their own defaults.
The colours and the sizes of the controls and of the spaces between them are defined in
`crates/settings/src/ui/theme.rs`; the building blocks of the pages (header, quick-choice tiles,
tiles, cards, switches, links) in `crates/settings/src/ui/kit.rs`. Only the previews (scene,
widgets, device layout) draw their content with colours of their own.

* **Glass**: on Windows 11 from build 22621 the window gets the Windows backdrop *acrylic*
  (`DWMWA_SYSTEMBACKDROP_TYPE` = 3, the frame extended over the client area) and egui paints the
  page as the veil over a transparent window surface (the OpenGL renderer asks for a surface with
  alpha). On an older Windows, when Windows refuses the backdrop, in the light theme or with the
  environment variable `TESSERA_SETTINGS_NO_GLASS=1` the window stays opaque `#161616`. The
  decision is `crates/settings/src/platform/backdrop.rs` (tested without a window). Glass only in
  the dark theme: a light veil over a dark desktop would lose its contrast.
* **Text levels**: the page title (18 px, semibold), section and card titles (14 px, semibold),
  tile titles (14 px), labels and values in the normal text colour (13 px), help lines and
  summaries in the secondary colour (12 px), values that are not set and placeholders in grey
  italics, and links in white, underlined, with an arrow (→). Everything that can be clicked looks
  like it: tiles get a lighter fill and edge under the pointer and have a chevron (›), tabs an
  underline.
* **Font**: Segoe UI Variable Text (else Segoe UI), titles in Segoe UI Semibold, monospace text
  (the text editor, commands, keys) in Cascadia Mono. The fonts are read once at the start from
  the Windows font folder and are not part of Tessera; without them egui's built-in fonts are
  used. A font file that egui cannot read (for example damaged) is skipped: it is checked with
  the parser egui uses and tried on a separate drawing context first, so it never stops the
  window.
* **Sizes**: buttons, fields and combo boxes 26 px high with corners of 6 px (12 px inside, a
  field 8 px); check boxes 16 px, switches 32 × 18 px; the title bar 36 px with window buttons of
  44 × 36 px and the 16 px app icon; the tab row 30 px with a 2 px underline; cards, tiles,
  menus, notices and dialogs with corners of 8 px; 16 px around the page and 12 px between cards.
* **Rows**: inside the cards of a subpage, the label left in a column of 200 px, the field right,
  a help line below the field, a fine line between rows. Rows have fixed heights, so that they
  line up on every page: a row is 40 px high, a row with a help line 56 px; only lists and nested
  conditions are taller. The help line stays on one line (up to 560 px wide; a longer one ends in
  "…" and shows in full when you point at it). Lists (bar widgets, rules, monitors, bindings) are
  cards with the actions at the right end of their header; nested tables are groups with an edge.
  Folding sections have their title semibold with an arrow that turns down when open. *Set, but
  not used* is a box with a dashed edge.
* **Unset and required values**: a value that is not set in your file (*not set*, *Default
  (x)*, a default shown in a field, a slider or a choice) is drawn in grey italics, a set value in
  the normal colour. Switches are the exception: they show the value that applies the same way
  whether your file sets it or not; **Reset** after them says that it is set. A field that must
  be set has a small red **\*** after its label.
* **Controls**: switches for true/false settings (white with a dark knob when on, outlined with a
  grey knob when off), combo boxes with an arrow, text fields, check boxes and radio buttons for
  lists and choices, **Save** as the white button with dark text, **Discard changes** without a
  fill, and the buttons that drop changes (*Close without saving*, *Reload (discard my changes)*)
  with red text. The chosen quick-choice tile has a 2 px white outline. The control with the
  keyboard focus has a 2 px outline in the accent colour. Menus, the lists of combo boxes,
  tooltips, notices and dialogs are almost black (`#0c0c0c` at 95 %) with an edge; a notice has
  its edge in the colour of its kind.

Translucent colours are given as white (or the colour) with its opacity; in brackets the opaque
equivalent over `#161616`, against which the contrast is checked.

| Colour | Dark | Light |
|---|---|---|
| window without glass / veil with glass | `#161616` / `#161616` at 72 % | `#f5f5f5` (no glass) |
| cards and tiles | white 4 % (`#1f1f1f`) | `#ffffff` |
| edge of tiles, menus, dialogs / of cards, lines between rows | white 10 % (`#2e2e2e`) / white 8 % | `#e3e3e3` / `#e8e8e8` |
| fields, buttons, combo boxes, icon squares / their edge | white 8 % (`#292929`) / white 14 % | `#ffffff` (icon squares `#f0f0f0`) / `#cfcfcf` |
| under the pointer, selected entries | white 12 % (`#323232`) | `#eeeeee` |
| pressed | white 16 % | `#e3e3e3` |
| strong lines (switch off, empty check box, tab under the pointer) | white 35 % | `#8a8a8a` |
| menus, lists of combo boxes, tooltips, notices, dialogs | `#0c0c0c` at 95 % | `#ffffff` |
| accent: outline of a chosen tile, switch on, open tab, **Save** | `#f2f2f2` | `#1f1f1f` |
| **Save** under the pointer / its text | `#d9d9d9` / `#161616` | `#3a3a3a` / `#ffffff` |
| text | `#f2f2f2` | `#161616` |
| secondary text (help, summaries) | `#a6a6a6` | `#5c5c5c` |
| values not set, placeholders (italics) | `#9a9a9a` | `#6a6a6a` |
| links (underlined, →) | `#ffffff` | `#161616` |
| errors / warnings / success / information | `#e07a7a` / `#d6b25e` / `#7fbf8f` / `#8fa8c8` | `#b33a3a` / `#85600e` / `#2e7442` / `#3b5d8a` |
| close button under the pointer | `#c42b1c` (Windows) | `#c42b1c` |

Deviations from the tokens, for contrast: values not set use `#9a9a9a` instead of Text.Schwach
`#8b8b8b` (4.27:1 on a field, 3.8:1 under the pointer); selected entries use white 12 % like the
active entry of a menu instead of Auswahl 16 % (the settings have no navigation bar, and the grey
of unset values would fall below 4.5:1 on 16 %).

Every text colour has a contrast of at least 4.5:1 against every background it is drawn on in
both themes (the tests check it), the edges of switches and check boxes at least 3:1, and
disabled text at least 3:1.

Lists, rules, bindings and other entries have a **⋯** button at the end of their row. It opens
a menu with the actions of that entry, each with its name: *Move up*, *Move down*, *Duplicate*,
*Remove …*, *Move to the right section* and so on. Actions that do not apply are greyed out
(hover for the reason) or not listed.

Next to each setting:

| Sign | Meaning |
|---|---|
| **Reset** | The value is written in your file. Click to remove it from the file; the default (shown in the tooltip) applies again. |
| 🏢 admin default | Not set in your file; the value comes from the machine defaults of your administrator (`%ProgramData%\Tessera\defaults.toml`). Changing it writes your own value. |
| 🔒 locked | Set by the administrator policy (`%ProgramData%\Tessera\policy.toml`). It is shown read-only with the policy's value. If your file also sets it, the tooltip says so: that value is ignored. |
| 🔒 partly locked | The policy sets some values inside (for example one option of a bar widget). The other values can be changed, but the whole cannot be replaced, renamed or removed. |
| ⛔ / ⚠ | An error or a warning for this value (hover for the message). |

The values shown are the ones Tessera uses: the settings merge the machine defaults, your file
and the policy with Tessera's own rules (also for hotkeys, see [Hotkeys](#hotkeys)).

Lists the policy adds entries to (`[policy] append`, e.g. mandatory rules) show those entries
below your own as "added by your administrator"; they are read-only and are never written to
your file.

### Symbols

The symbols of the window (tiles, title bar, buttons, signs before messages) are line symbols in
the style of [Lucide](https://lucide.dev): drawn on a 24 × 24 grid with a stroke of 1.75, round
ends and corners, at 16 points (tiles, title bar, buttons) or 14 points (small buttons, signs next
to text), in the colour of the text around them. They are vector shapes drawn by the window
itself (`crates/settings/src/ui/icons.rs`: the path data of the Lucide SVG files and a small
parser), so they stay sharp at every scaling and need no font with emoji. The shapes are
Lucide's, under the ISC license ([`crates/settings/LICENSE-LUCIDE`](../crates/settings/LICENSE-LUCIDE),
also in `THIRD-PARTY-NOTICES.html`). Only the settings window uses them; the bar keeps its icon
fonts (`bar.icon_font_family`).

This document writes the symbols as characters: **⋯** is the menu button with three dots,
**➕** the plus of *Add* buttons, ▾ and ⏷ the arrow down that opens a list, ✖ close or remove,
ⓘ information, ⚠ and ⛔ a warning and an error, ⏺ the record button and → the arrow of a link.
The marks 🔒 (locked) and 🏢 (admin default) and the coloured dots of a status are drawn as text.

## Pages

| Page | What it edits |
|---|---|
| **General** (Windows) | A switch tile **Focus follows the mouse**, then tiles for the groups of `[general]`, each a subpage: *Focus and mouse* (mouse follows focus, following windows that activate themselves, switching back with the same workspace key), *New windows* (tile or stack, position, monitor), *Floating windows*, *Moving, resizing and hiding*; **More options**: the space kept free on every monitor, the delay for slow-starting applications, window commands while a dialog has the focus, and settings newer than the page. The default workspace names are on **Monitors** (a link leads there). |
| **Layout & gaps** (Windows) | The default layout as a quick choice (**BSP**, **Columns**, **Rows**, **Scrolling**; every other layout, also the custom ones, in the list below the tiles), then tiles: *Gaps* (around each window, at the monitor edges, smart gaps, scaling with the monitor), *Layout cycle*, *Scrolling layout*, *Scratchpad* (its size, the monitor it is pinned to, always on top, hiding when it loses the focus; the tile names what is set), and the link **Edit custom layouts** to the custom layouts (`[layouts.<name>]`: a choice of *Columns* or *Rows*, then the list of columns with their width or of rows with their height). |
| **Monitors** (Windows) | The monitors connected right now (from the running Tessera: index, name, device id, resolution, scaling, workspaces) in a card, then the tile *Default workspaces* (the names for monitors without an entry) and a tile per `[[monitors]]` entry with how it is matched, its number of workspaces and which connected monitor it is now. An entry's subpage has its name and work area offset, how it is matched (pick a connected monitor to match it by device id; *Now:* says which connected monitor the entry is for with the values shown, assigned like Tessera does), and the table of workspaces (name, layout — the built-in and the custom layouts, *not set* for the default —, tiling, paddings; layout rules and mirroring below); its ⋯ menu moves or removes the entry. **Add monitor** and **Add the connected monitors** (one entry per connected monitor; monitors of the same model get distinct names, `dell-u2720q`, `dell-u2720q-2`) are on the page. |
| **App rules** (Windows) | The fixed places of applications (`[[rules]]`): the list of apps and groups on the left, the selected one on the right with *What happens with its windows* as a quick choice (the list and the app scroll on their own, each down to the bottom of the window); the community rules (`[community_rules]`) on a subpage opened by the tile below the list. See [Rules](#rules). |
| **Hotkeys** (Windows) | A switch tile for the built-in hotkeys, tiles for the key bindings, the application-specific bindings and one per binding mode, each a subpage; see [Hotkeys](#hotkeys). |
| **Borders & effects** (Look) | Tiles with a switch for `[border]`, `[transparency]` and `[animation]` (the switch turns it on or off, the tile opens its settings: for the borders also the colours) and a tile for `[stackbar]`. |
| **Bar** (Look) | The quick choice **Off / Top / Bottom** (`enabled` and `position`; below it, in grey, the defaults while the file sets neither), then tiles that open the subpages. **Monitors**: which monitors show a bar (the list of monitors described above). **Widgets**: the widgets of the left, center and right section (add, remove, reorder, move between sections) and **New widget** with its type (for example a second clock `clock2` of type `clock`); the list of types says what each one shows, and choosing a type suggests a free name, one that is neither defined nor in the bar (`clock2` while the built-in clock is in the center); **Add** refuses a taken name and is one undo step. While no lyrics widget is in the bar, **➕ Add lyrics** below it defines `[bar.widgets.lyrics]` and places it in the center section in one click ([the lyrics widget](bar.md#lyrics-05-s)). Select a widget to edit its options: only the options of its type are shown ([which ones](bar.md#widgets)); its **⋯** menu removes its options. A lyrics widget has a group of its own: the offset (a slider from −10000 to 10000 ms), **Look up online (LRCLIB)** (with the note that title, artist, album and length go to lrclib.net), the lyrics folder, how a line appears (word by word or whole) and what it shows without lyrics (artist and title, muted, or nothing). *Mouse actions* offers per button the built-in behaviour, *nothing*, the bar actions that do something on this type (`popup`, `toggle-mute`, …) or **Commands…** (checked like hotkeys, with ⏷). **Size and behaviour**: height, margin, padding, whether windows keep off the bar and whether it hides for fullscreen apps. **Appearance**: colours, fonts, the edge and the look of the widgets, and under *More options* any newer key of `[bar]`. **Per monitor** holds the `[[bar.overrides]]`: the monitors (chosen as above) and the options that differ there. |
| **Wallpaper** (Look) | Animated wallpapers and the desktop icons. The quick choice says how the wallpaper covers the monitors: **Off**, **One per monitor**, **One canvas over the desktop** or **One window over all monitors** (`enabled` and `span`); five tiles with a summary each open the subpages. **Wallpaper and parameters**: the wallpaper (an installed package or a scene), a different wallpaper per monitor (the monitor is chosen from the connected monitors; **Add monitor assignment** takes the first one without an assignment; or only a different span: a monitor with a picture of its own or as part of the desktop canvas) and the parameters of each wallpaper (sliders, colours, switches as declared by the package). **Scenes**: the scene editor, see below. **Widgets**: widgets over the wallpaper, see below. **Performance and pausing**: frame rate, resolution, pause conditions, audio capture and the output device it captures (`audio_device`, a part of the device name), schedules and additional package folders, and under *More options* any newer key of `[wallpaper]`. **Desktop icons**: see below. |
| **Lighting** (RGB) | Where the colours come from as a quick choice: **Off**, **Effect**, **Wallpaper**, **Screen** (`enabled` and `source`; other sources in the fields below the tiles). Tiles: *Effect & parameters* (the effect from the installed effect packages and its parameters; with another source the tile says that it applies only with the source *effect*), *Brightness & idle* (brightness, frame rate, off when idle, the sampled monitor), *Workspace colours*, *OpenRGB connection* (with a switch), **More options**; links to the Devices and the Device layout page. |
| **Devices** (RGB) | A tile per device with its backend and its status (a coloured dot and a few words: working, not reachable, …), and **New device**: it asks for the backend first (and a name, the backend's name if none is typed), then **Add device** adds it and opens it. A device's subpage shows its status with the cause and **Retry now**, its name, backend and switch, the fields of its backend (`host` and `port` for WLED, `match` for the USB devices, …), its LEDs and placement (a link opens it on the Device layout page), its colour correction, and the keys that it does not use but that are set under *Set, but not used* with the reason and **Remove** (`tesserac check` warns about them too). A QMK keyboard's layout file has **Browse…**. When a device uses OpenRGB, the page asks the FX service once for the controllers it found, so that `match` offers them. Its ⋯ menu moves or removes the device. |
| **Device layout** (RGB) | The devices on a canvas of the monitors, see below. |
| **Tessera** (System) | Whether Tessera is running, with **Start**, **Stop** and the log folder; tiles for *Start at sign-in* (the switch **Start Tessera when I sign in**, see [Start at sign-in](#start-at-sign-in)), and the groups of `[daemon]`, each a subpage: *Logs* (level and retention), *Session* (session restore, configuration watching), *Tray and notifications*, *Companion programs* (starting the bar and the FX service); **More options** for newer settings, and *Machine configuration* (which machine files apply) when there are any. |
| **Updates** (System) | Which new versions Tessera offers as a quick choice: **Off**, **Releases**, **Prereleases** (`[update] enabled` and `channel`; choosing the default removes the value from the file), the status (the installed version with the build number of a numbered build, a new one, **Check now**, **Install …**, whether the token for the private repository is used and how to store it) and how often Tessera looks. |
| **Credentials** (System) | The entries of the Windows Credential Manager that Tessera reads, see [Credentials](#credentials). |
| **Other settings** (File) | Shown only when the configuration has sections without a dedicated page (for example after an update). |
| **All settings** (File) | Every key of the file, generated from the configuration schema. Nothing is missing here, even keys that are newer than the pages above. |
| **Text editor** (File) | The complete file as text, see [Text editor](#text-editor). |

The package lists of the Wallpaper and RGB pages come from the running wallpaper/RGB service
(`tessera-fx`), which also knows the parameters of the built-in packages. When it does not run,
the package folders are scanned instead; built-in packages are then listed by name only.

### Scene editor

The **Scenes** subpage of the Wallpaper page composes a wallpaper from a background (an
installed wallpaper package, an image or a video) and up to four images on top of it that move with the mouse
([wallpapers.md](wallpapers.md#scenes-image-layers-with-parallax)).

* **Scene**: pick a scene, or type a name and press **Add scene**. **Use as the default
  wallpaper** sets `[wallpaper] default` to it (and enables wallpapers); **Delete scene** removes
  it from `tessera.toml`.
* **Preview**: point at it with the mouse and the layers move exactly like on the desktop (the
  same parallax code as the renderer), including the smoothing. The background is a stand-in in
  the colours of the package (the real shader only runs on the desktop); the grid shows how the
  layers move against it.
* **Background**: a wallpaper package (with its parameters), an image or a video
  ([wallpapers.md](wallpapers.md#image-and-video-backgrounds)). For an image or video: the file
  (type it, or **Browse…** for the Windows file dialog), how it fills the screen (**Fit**:
  cover, contain, stretch, center, tile), the **Colour** around it and a **Fallback** package
  for when the file cannot be shown. Switching between the kinds keeps what fits: a package
  becomes the fallback of an image or video, and comes back from it. The preview shows an image
  with its fit (PNG, JPEG and BMP; other formats only on the desktop) in the size of the
  desktop canvas when monitors take part in it (`span = "desktop"`, also only through
  `[[wallpaper.monitors]]` entries, without the monitors that keep their own picture), otherwise
  of the first monitor; a video is shown as a stand-in.
* **Parallax** (strength in percent of the screen size, smoothing in seconds, direction,
  horizontal/vertical) and **Layers** (image path with **Browse…**, depth, opacity, size,
  position; reorder or
  remove a layer with its ⋯ menu).
* **Images**: type the path of a PNG or JPEG file (absolute, or relative to the folder of
  `tessera.toml`) into the **New layer** row and press **Add layer** (or Enter), or drop image
  files onto the window: each dropped file becomes a new layer. A layer is only added with an
  existing image file; otherwise the row says why. The preview decodes the images in the
  background (it shows "loading…" until then) and scales them down.

Like every page, the editor changes the configuration in memory; **Save** writes it (comments
kept) and the wallpaper service shows the result a moment later.

### Widgets

The **Widgets** subpage of the Wallpaper page edits `[[wallpaper.widgets]]`: widgets drawn over the
wallpaper on chosen monitors. The kinds: the **audio trace** that jumps with the music
like a heart monitor ([wallpapers.md](wallpapers.md#widgets-an-audio-trace-like-a-heart-monitor)),
**lyrics**, the current line of the playing song built up word by word as it is sung (like
the bar's [lyrics widget](bar.md#lyrics-05-s), see [wallpapers.md](wallpapers.md#widgets-lyrics);
hidden while nothing plays or the song is paused), and seven **status tiles** of homelab systems
(Kubernetes cluster, host with Glances, cron jobs, backups, Gatus, Argo CD, Komodo; each tile is
a widget of its own, see [wallpapers.md](wallpapers.md#widgets-homelab-status-tiles)).
The description of the subpage names them.

The subpage has two columns when the page is wide enough (about 1070 pixels beside the
navigation): the list and the settings on the left, scrolling on their own, and the preview on
the right, which stays in view while they scroll. On a narrower page the preview sits below the
list in one column.

* **List**: one line per widget (its name, or kind and number, and its monitors). Click a line to
  edit the widget; its **⋯** menu duplicates it, moves it up or down or removes it. A widget that
  overlaps another on one of its monitors has a red **⚠** in its line; the tooltip names the
  others (and the monitors when there are several).
* **New widget** row: choose the kind and the monitor (or all monitors), then **Add widget**.
  The list of kinds shows below the audio trace and lyrics, in grey, what they show (also their
  tooltip); the status tiles follow under a heading of their own, with what they show as their
  tooltip. The line below the row repeats it for the chosen kind. The widget starts with just its `kind` (and
  the monitor) and is selected; everything else, position and colour included, uses the
  defaults of its kind.
* **Preview**: one monitor with every widget shown there (the same rules as the wallpaper:
  **Show** and the monitors; a widget that is off is not drawn). A selector picks the monitor when the widget is on
  several, or there are several to choose from; without a running window manager the monitors are
  stand-ins of 1920×1080 at 100 % (monitor 0 and every number the widgets name). The selected
  widget is drawn at full strength, the others dimmed; tiles have a solid outline, the lyrics
  block and the band the trace sweeps a dashed one. Where two widgets overlap the area is red and
  both outlines turn red; the line below the preview names the overlaps (*Overlaps Gatus on this
  monitor.*), or says there are none, or which other widgets overlap each other. The areas are
  worked out like on the wallpaper: a tile is its rectangle laid out with example figures (a
  real tile can be taller: a host with three disks, a long list of jobs), the lyrics take two
  lines of their max width at their font size, the trace the band from the dot to the edge in
  its direction, as high as its height plus the line with its glow. Click another widget to edit
  it; drag a widget to move it (it keeps the point where it was grabbed, also when it was pushed
  against the edge; one step in the undo history); click or drag on the free area to put the
  selected widget there. A click on the selected widget leaves it where it is. A locked position
  (the config file sets it) is not moved. Right below the preview are the rows that place the widget:
  dot position, direction and height of a trace; position, alignment and max width of the
  lyrics; position, anchor and size of a tile.
* **Preview** of an audio trace: the selected trace is driven by a made-up beat: 9 seconds of
  music at 112 beats per minute, then 9
  seconds of silence, so the line goes flat, stops after the timeout and runs out. It runs the
  same simulation as the wallpaper service and shows the phase (drawing, silent, stopped, idle).
  Line, glow and dot are as large relative to the monitor as on its wallpaper: they grow with
  the monitor's DPI scale like in the renderer (100 % without a running window manager) and
  shrink with the preview. It animates while it is visible and the window has the focus; the
  other traces stand still.
* **Preview** of a lyrics widget: a made-up line, fully sung, at
  the widget's position (a small ring marks it) in its alignment, colour and opacity, about its
  font size (grown with the DPI scale and shrunk with the preview like the trace, in the font of
  the settings app), wrapped at its max width onto two lines and drawn smaller when it does not
  fit, with the shadow when it is on. It does not animate.
* **Preview** of a status tile: the tile at its position (a small
  ring marks the position, `anchor` says which point of the tile sits there), laid out with
  example figures like on the wallpaper (the same layout, drawn in the font of the settings
  app), and below the placement rows the tile at its real size on a dark ground. It asks no
  system: the settings app never connects to the homelab.
* **Warnings** above the preview: wallpapers are off (`[wallpaper] enabled = false`), or audio
  capture is off (`[wallpaper] audio = false`, the audio trace never draws a line; only for an
  audio trace).
* **Settings** of every kind in the group *Widget*, which names the kind and what it shows:
  name, show and monitors (the list of monitors described under [The window](#the-window); the
  connected monitors come from the window manager, or else the FX service). Below it only the
  groups of the widget's kind; a key of the other kind that is set anyway stays in the file and
  the problems list names it.
* **Settings of an audio trace** with sliders and short explanations, in the groups *Line* and
  *Music*: dot position, direction
  (left, right, up, down or an angle), speed, height, colour, thickness, glow, dot size,
  opacity. The *Music* group starts with what it reacts to (beat or loudness) and, right below,
  what it listens to (the whole spectrum, bass, mids or treble), then the sliders of that mode:
  for the beat the sensitivity (which beats count and how tall), the jitter and, only with
  jitter (or when it is set), the smoothing; for the loudness the sensitivity (the gain), the
  smoothing and the jitter. A value the mode does not use stays in the file. Then the silence
  threshold, the timeout and what the dot does after it (only asked with a dot, a dot size
  above 0), and the **Output device** (`[wallpaper] audio_device`, a part of the device name;
  empty = the default device): one setting for every audio reactive wallpaper and widget, the
  same as on the subpage Performance and pausing. The
  monitor of the **New widget** row lists the connected monitors only. The explanation of
  **Reacts to** suggests the
  loudness for music whose pulses do not match the beat (trap, trance with an off-beat bass).
* **Settings of a status tile** in two groups. *Tile* (position, anchor and size are below the
  preview): colour (text, icons and bars), opacity, language of the labels and, for the cluster,
  the host and the backups, the levels for yellow and red. *Source*: the address, the page a
  click opens (empty: the address, or nothing for the cluster and the host; **Open nothing** for
  no page), the interval, and
  the credentials: the token, or user and password, and for Komodo the API key and secret. An
  empty field reads the kind's standard entry and shows its field in Vault as its placeholder
  (*Default: apps/server/argocd/api-tessera#TOKEN*; the cluster's under its name, else the first
  part of the host of its address, and an IP address needs a name); a field can
  also hold a reference (`vault:<mount>/<path>#<FIELD>`, `credman:<name>` or `env:<NAME>`; a
  `credman:` name under the naming rule, `apps/<path>/<FIELD>`, counts as
  `vault:apps/<path>#<FIELD>`, another name under `apps/` is refused; the help
  explains them and points to [Credentials](#credentials)). An emptied field removes its key,
  so the tile reads the standard entry again; then **Longhorn** for the
  cluster and the disks (`mounts`) for the host.
* **Settings of a lyrics widget** in two groups. *Text*: the position (x and y like the dot of a
  trace; unset they show the default, the lower centre), the alignment (the lines start at the
  position, are centred on it or end there), the font (a text field with *Segoe UI* in grey
  while it is empty and ▾ with the fonts that come with Windows; any installed font can be
  typed), the size (8–160 px at 100 % scaling), the colour (unset: white, in grey), the max width
  (0.1–1.0 of the monitor width; a longer line wraps onto a second line, then gets smaller), the
  shadow, **Last word** (it *stays in the line* or *breaks off and falls away* once it has been
  sung) and the opacity. *Lyrics*: the same rows as the bar's lyrics widget: the offset (a
  slider from −10000 to 10000 ms), **Look up online (LRCLIB)** (with the note that title, artist,
  album and length go to lrclib.net), the lyrics folder, how a line appears (word by word or
  whole) and what it shows without lyrics (artist and title, muted, or nothing).

### Desktop icons

The **Desktop icons** subpage of the Wallpaper page edits `[desktop_icons]`
([configuration.md](configuration.md#desktop_icons)): a slider for the **opacity** (10–100 %),
switches to **hide the icons** while Tessera runs and for **auto-hide**, a slider for the
**auto-hide delay** (1 second to an hour, only while auto-hide is on) and one for the **fade**
(0–2 seconds), each with a short help line. **Hide / show now** and **Show now** run
`toggle-desktop-icons` and `show-desktop-icons` on the running Tessera to try it out (disabled
while the machine policy locks the commands). A status line below them shows what the running
Tessera does with the icons (shown, at which opacity, hidden, faded out by auto-hide, paused),
whether the opacity is not available on the system and why. It is asked for again every two
seconds while the tab is shown, and at once after saving or a button, so it follows auto-hide,
hotkeys and `tesserac`. Windows' own *Show desktop icons* setting is not changed.

### Device layout

The **Device layout** page (RGB) places the RGB devices where they are in front of you,
so that the lighting continues the effect or the wallpaper beyond the screens
([rgb.md](rgb.md#placing-devices-on-the-desktop)). The canvas shows every monitor with its size
in pixels and its place (as arranged in Windows: monitors left of or above the primary one,
portrait monitors, any number of them; with mixed scaling a 4K monitor is drawn twice as large as
a 1080p monitor of the same physical size, see
[rgb.md](rgb.md#placing-devices-on-the-desktop)) with its number and name, the primary and the
sampled monitor marked, and the devices on and around them as shapes with their LEDs as dots;
the first LED of a device is ringed, so its direction shows.

* **List** (left): the devices on the canvas, and below them the devices *not placed yet*: those
  with canvas coordinates (drawn dashed where they sample now, on the sampled monitor) and the
  OpenRGB controllers the FX service added by itself. Click a device to select it; drag one onto
  the canvas, or press **Place** to put it on the desktop where it samples now. A dropped device
  gets the default shape of its kind (a keyboard, a mouse, a strip, a microphone…) at a size that
  fits the monitor next to it. A dropped OpenRGB controller becomes a new device of your file.
* **Canvas**: drag a device to move it, its corner handles to resize it (Shift keeps the
  proportions), and the round handle above it to turn it. Edges and centres snap to the edges of
  the monitors and of other devices (a line shows where), otherwise the corner snaps to the grid;
  rotation snaps to multiples of 15°. Hold Alt to place freely. Ctrl + mouse wheel zooms, dragging
  the background (or with the middle button) pans, **Fit** shows everything, and the arrow keys
  move the selected device by a pixel (with Shift by the grid step) while the pointer is over
  the canvas.
* **Inspector** (below): the exact position and size in desktop pixels, the rotation, mirroring
  (left ↔ right, top ↕ bottom), the LED shape (as on the device, line, ring with its start
  corner, circle, matrix with its columns, one point, custom), the LED order, and which monitor
  the device is near. Below, for every device (also one not placed yet), the fields of its
  backend and no others, as on the device's subpage on the Devices page and with the same
  choices: the controller of an OpenRGB device, the USB device of a QMK, Roccat, Corsair, HyperX
  or Fusion 2 device (the devices recognised on this PC), the zone (OpenRGB; the headers and
  fixed zones of a Gigabyte board, also before one is set; a segment of a WLED controller), the
  LED count (not for a fixed zone of a board or a WLED zone), the address of a network device,
  the layout file of a QMK keyboard (with **Browse…**); keys of another backend that are set are
  listed as not used, with **Remove**. **Duplicate for another zone** (⋯ menu, OpenRGB, Fusion 2
  and WLED) copies the device with its own name for the same controller, so the zones of a
  graphics card or a mainboard, two identical RAM sticks and the segments of one WLED strip are
  placed one by one. **Remove from the canvas** returns a device to canvas coordinates.
* **Live colours**: while the FX service runs with RGB on, every LED shows the colour the service
  gives it, from its current canvas image, sampled exactly like the devices are, and the canvas
  image is shown faintly where it lies on the desktop. A device moved but not saved yet shows the
  colour of the current canvas at its new place (after saving, an effect's canvas also grows to
  cover devices beyond the monitors). The image is asked for once a second while the tab is shown
  and the window has the focus (the window then redraws once a second; every five seconds while
  the service shows no colours or **Live colours** is unticked); untick **Live colours** for a
  static preview. Without the
  service, the LEDs are grey and the device's configured shape is shown (its LED count, or eight
  LEDs); the shapes of connected devices (the keys of a keyboard, the LEDs of a mouse or a cooler)
  come from the service.

Every drag, every **Place** and every value is one undo step (Ctrl+Z, Ctrl+Y; a series of
arrow-key moves is one step as well, and a drag right after them is a step of its own). If the
file is reloaded during a drag (another program changed it while nothing was unsaved) and the
dragged device is no longer where it was, the drag ends instead of changing another device.
**Save** writes `position`, `size`, `rotation` and the other keys of the device into
`tessera.toml` and keeps the rest of the file as it is.

The monitors are those the FX service reports with every answer, named like in the window
manager (with their aliases, matched by the monitor's id, so a name stays with its monitor when
two monitors of the same size change places); the FX service follows every change of the
arrangement, so the canvas does too: monitors moved in Windows, another primary monitor, a
monitor plugged in or out (the view is fitted to the new arrangement; during a drag, once the
drag ends). Without the FX service they come from the window manager, unless the monitors
Windows reports show that its list is out of date, and else from Windows directly. The window
manager is asked again when the tab is opened, on **Refresh**, when the arrangement changes, and
at most every five seconds while its list does not fit the FX service's monitors (a monitor it
does not know yet, or monitors that changed places).

### Rules

Rules give applications a fixed place (monitor, workspace, position in the layout) or change
how they are managed. The page shows your rules as **apps**: the list on the left, the selected
app on the right.

**The app list** shows each app with its icon (the program's icon while it runs, else a letter),
its name (the rule's `name`, else the executable without `.exe`), one summary line (for example
*Tile · Comms / Comms · 2 variants*) and the sign of its worst problem. The search box filters by
name, executable, conditions and settings. Rules without an `exe` or `path` condition (for
example `class = "OperationStatusWindow"`) are listed under *Other window rules*. **➕ Add app**
adds an app by its executable, or from the list of open windows (refresh it first; Tessera must
be running); an app that has rules already is selected instead.

**An app** starts with its name, its executable condition and a **⋯** menu (duplicate, move up
or down in the file — the order matters: later rules override earlier ones — and remove), and how
many open windows it matches. Then the essentials:

* *What happens with its windows*: **Tessera decides** (no action), **Tile**, **Float**,
  **Scratchpad** or **Ignore**. Each choice is one undo step and writes the keys it needs
  (`action`, `scratchpad`; Tessera decides removes `geometry` and `sticky`, which would make the
  windows float).
* *Where they go*: monitor and workspace, **Move it back when it shows up elsewhere**
  (`enforce = "always"`) and **Switch to the workspace when it opens** (`follow`), the last two
  once a monitor or workspace is set.
* Only what applies to the behaviour follows: the size and position (`geometry`) for Float and
  Scratchpad, **On every workspace** (`sticky`) for Float, the position in the layout and the
  stack group for Tile and Tessera decides; Ignore shows nothing else. A key that is set but has
  no effect with the behaviour is listed with the reason (for example *no effect with Float*) and
  a **Remove** button.
* **More options** (collapsed; its title says how many are set): **Always on top**
  (`always_on_top`: on, off or not set), title bar, focus border, transparency when unfocused, **Also take windows Tessera normally skips** (`action =
  "manage"`; for Float only with a fixed position and size or On every workspace), the
  compatibility options, the app's own extra conditions (class, title, path) and, with window
  variants, whether all matching variants apply in order or only the first (`windows_match`).

Conditions have an operator (is, contains, starts with, ends with, matches regex), the text,
*not* and case sensitivity; ▾ next to the executable and the class offers those of the open
windows. ➕ after a condition adds another condition on the same property (all of them must
match); conditions that are nested deeper are edited as TOML text.

**Window variants** (`[[rules.windows]]`) make some windows of the app behave differently: each
card reads *When title starts with "Settings" → Float*, opens into the same editor (its
behaviour choice starts with **Same as app**) and says how many open windows it matches; its
**⋯** menu moves, duplicates or removes it. **➕ Add variant** takes the title or class of an open
window of the app, or starts empty. A variant needs a title or class condition.

**Several rules of one app** (the same executable written as plain text) are one app in the
list (*2 rules*); each rule has its own card. **Combine into one app** turns them into one entry:
the rules without a class or title condition become its settings, the others its window
variants (one undo step). It is offered only when the result behaves the same; otherwise the
reason is shown (for example a rule of another app between them that sets the same key, or an
`ignore` that would no longer win). App groups are never part of it.

**App groups** (`[[rules]]` with `apps`, see [configuration.md](configuration.md)) are listed
under *Groups* above the apps: the stacked icons of their first apps, the name (*Group 1* without
one) and a line such as *Tile · Comms · 3 apps*. The search finds a group by its name or by the
executable, class, title or path of one of its apps. An app that is only in a group (no rule of
its own) appears only inside its group. **➕ New group** (next to **➕ Add app**) offers the
executables of the open windows and of the listed apps and starts `{ name = "New group", apps =
["…"] }`. A group's page has its name, **Apps** (one row per app: icon, executable, **⋯** to move
or remove it, and *Conditions* under a fold for its class, title and path, which makes the plain
executable a table; it is a plain string again once only the executable is left), **➕ Add app**
(from the open windows or the list, or empty), the live check and then the same editor as an app:
behaviour, where they go, more options (with **Always on top** for the windows of all its apps)
and window variants. A group without apps is shown as an error.

An app's own rule wins over its groups wherever it stands; its page says *Also in group Chat —
its own rule wins* with **Show group**. Its **⋯** menu has **Add to group…** (it appends the
app's conditions to the group; its own rule stays) and **Remove from group …**. When other
single-app rules have the same settings and window variants (everything but the name and the
conditions), the page offers *Apps with the same settings: Spotify, mpv* with **Make a group**:
one group at the place of the first rule, one undo step. It is refused, with the reason, when it
would behave differently: the settings or variants differ, or another rule could match the same
windows (it names the same executable, a non-plain executable or none), since groups are applied
before the rules of single apps.

Windows that Tessera does not manage (for example because a rule ignores them) are not in the
window list; type their executable or class instead.

**Community rules** (a collapsible section below the apps): komorebi's community application rules, which Tessera
downloads regularly and applies below your rules (see
[configuration.md](configuration.md#community_rules)). The switch turns them on and off; the
status line shows how many rules are in use, when they were downloaded and when the next check
is due, and **Update now** checks at once (Tessera must be running; a failed check is shown in
red, the last good version stays in use). *Download settings and exclusions* holds the interval,
the address and the `exclude` list. The list of community entries is read-only and searchable
(application name, conditions or action); the **⋯** menu of an entry excludes it or includes it
again (it edits `community_rules.exclude`; save to apply). Excluded entries and rules are struck
through; rules that your own rules override are shown in italics, and their tooltip names your
rule (the status lists them too). Community `ignore`s that still keep some windows of a rule of
yours ignored (your rule does not look at their class, say) are shown in the warning colour; the
tooltip, a line of the status and the editor of your rule say which condition to add. After
saving, the status follows the change. A cache that was
downloaded from another address than the configured one is not listed (it is not in use). While
the machine policy sets these keys, they are shown as locked.

### Hotkeys

Each binding is one row: its key combination, the command(s) it runs and a **⋯** menu with
the other actions of the binding.

* **New binding**: the row at the top of the list (and of each mode) has a field for the key
  combination, one for the command and **Add binding**. The binding is added only when both are
  valid (also with Enter in one of the fields); the line below the row says what is missing.
  So a binding without a command, which would be an error, is never created. A complete binding
  that you did not add yet is added when you save; an incomplete one stays in the row and is not
  saved.
* **Key combinations** can be typed (`alt+shift+h`, `win+enter`) or recorded with ⏺: press the
  combination. The Windows key cannot be recorded (Windows does not report it to applications
  as a modifier); tick **Add the Windows key** in the recording window instead. Combinations
  that Tessera or another program has registered are delivered to that program and cannot be
  recorded while it runs; type them instead.
* Combinations are compared like Tessera does, by the keys and not by the spelling: `Alt + H`
  in your file and `alt+h` in the machine defaults or the policy are the same binding. The list
  shows a binding in the spelling of your file, and editing it changes that line of your file.
* **New binding** and changing the combination of a binding refuse a combination that is
  already bound (in any spelling, also by the machine defaults or the policy); change that
  binding instead.
* **Commands** are checked with the same parser as Tessera; an unknown command or wrong
  arguments turn the field red (hover for the reason). **⏷** opens the list of all commands
  with a search box; click one to insert it. *Run another command after this one* (⋯ menu) adds
  a second command; the binding then runs them in order, and each command has its own ⋯ menu
  (move, remove).
* *Different commands per application* (⋯ menu) turns a binding into an application specific
  one: a command for all other applications (or *receive the key*: those applications get the
  key combination) and entries per executable that either run other commands or let the
  application receive the key (remove one with its ⋯ menu; ▾ next to the name of a new entry
  offers the executables of the open windows that have none yet). *Same command in all applications*
  turns it back into the command for all other applications; it is available when the binding
  has such a command (untick *receive the key* first).
* *Remove binding* (⋯ menu) removes a binding of your file. If your file changes a binding of
  the machine defaults, the menu says *Restore the default binding* instead; a binding that
  only the machine defaults set is not in your file and has no such entry.
* A binding the policy sets is locked as a whole (🔒), with its default and all its application
  entries: the daemon uses the policy's binding and ignores yours for the same keys.
* **Modes**: each mode has the combination that enters it, the combinations that leave it, the
  *oneshot* option and its own bindings; its **⋯** menu removes it. **New mode** below the
  modes takes the name and the combination that enters it (typed or recorded with ⏺); **Add
  mode** adds the mode, left with Escape or Enter, once both are valid.

### Text editor

The **Text editor** page (File) shows the complete file as it would be saved, with syntax
colours. You can edit it freely; the text is checked as you type (TOML syntax with line and
column, then the structure of the configuration): the first line of the message is shown above
the text, the full message below it. **Apply text** makes it the content of the editor (the
other pages then show its values; Undo brings back the previous text); **Revert text** discards
the typed text and shows the current values again. Saving writes the applied text exactly.

Text you typed and did not apply is never dropped silently (the tab of the text editor has an
amber dot while there is such text):

* **Save** (Ctrl+S) applies valid text first and saves it. If the text is not valid, nothing
  is saved; the settings open this page and say why, and the text stays.
* If you changed values on other pages after you started typing here, applying the text would
  undo those changes. The page warns about it, and saving asks whether to apply the text or to
  save without it (it then stays in the text editor).
* Closing the window asks to save, also when only typed text is unsaved; **Save and close**
  closes only when everything was saved.

If `tessera.toml` cannot be parsed when the settings open, only this page is available until
the syntax error is fixed.

### Credentials

**System › Credentials** lists the entries of the Windows Credential Manager that Tessera
needs: *Tessera needs these entries in the Windows Credential Manager. Castellan creates them
from Vault when its automatic sync is on. Without Castellan you can store a value here by hand.*
The list is Tessera's app list for Castellan
([wallpapers.md](wallpapers.md#widgets-homelab-status-tiles)) of the saved configuration: one
row per credential that an enabled status tile reads from its standard entry, a `vault:`
reference or a `credman:` name under the naming rule (`apps/<path>/<FIELD>`), and the token of
the automatic updates. Only this page shows the entry's name with `/`; the empty credential fields
of a tile show the field in Vault (*Default: apps/server/argocd/api-tessera#TOKEN*). Each row shows what the entry is for, its
name (monospace), its field in Vault (dimmed, `<mount>/<path>#<FIELD>`) and its state:
**Present** (accent colour) or **Missing** (warning colour; *Unknown* with the reason when the
Credential Manager cannot be asked or the value is not text). An entry whose value is empty, or
only white space or a line ending, is **Missing**, by the same rule as the tiles, which say
*entry "…" missing* for it. Values are never shown.

**Store value…** opens a dialog with a masked field: **Store** writes the generic credential
with that name, the user `latinum` and the value in UTF-16LE (a line ending at the end of a
pasted value is dropped), for this Windows user on this computer. Only names of the current
list are written; the check is in the code that writes, against the list of the saved file.
Castellan overwrites the value with the one from Vault at its next sync when its automatic sync
is on. The field keeps no undo history (Ctrl+Z does nothing there), so the settings hold no
earlier states of the value, and they forget the field when the dialog closes; the typed value
is overwritten in memory when it is stored or the dialog is cancelled (best effort: buffers left
behind while the value grew and copies egui makes while drawing the field are freed without
being overwritten; nothing reaches the disk). **Check again** reads the states again; they are also read when the page opens, after a
value was stored and after the configuration was saved.

### Import settings

**⋯ → Import settings…** converts a komorebi configuration, its hotkeys (`whkdrc` or
`komorebi.ahk`) and/or a yasb bar with the same migration as `tesserac migrate` (see
[migration.md](migration.md)). The dialog does not name these programs: it lists the settings by
what they are.

* **Choose files…** chooses one or more files at once. Tessera tells by their content (and by the
  file name where the content does not tell) what each holds: *Window settings*
  (`komorebi.json`), *App rules* (`applications.json`), *Hotkeys* (`whkdrc` or `komorebi.ahk`),
  *Bar* (`komorebi.bar.json` or yasb's `config.yaml`) or *Bar styles* (yasb's `styles.css`). A
  file that holds none of these is left out (the dialog says how many).
* **Look in the usual places** finds the komorebi files where `tesserac migrate` looks for them
  and a yasb bar in `YASB_CONFIG_HOME` or `%USERPROFILE%\.config\yasb` (with the `styles.css`
  next to its `config.yaml`). A yasb bar found there is used instead of `komorebi.bar.json`.

Each kind found has a tick (clear it to leave that file out) and **Change…** (choose another
file; a file of another kind goes to its own place). File paths are not shown. A yasb bar without
a stylesheet takes the `styles.css` next to its `config.yaml`, like `tesserac migrate --yasb`.

The preview follows the files: "N settings imported, N approximated, N skipped", the approximated
and skipped settings by kind, a note when hotkeys were imported (stop the program that handled
them so far, or turn off Tessera's hotkeys) and any problem when the result is loaded together
with the machine files. The texts use the neutral wording of the migration
(`tessera_config::migrate::Wording::Neutral`). **Load into the editor** replaces the current
content of the editor with the result (Undo brings back the previous content); nothing is written
until you save, and the previous file is kept as a [backup](#backups).

## Saving

Saving is blocked while there are errors (the problems list shows them); warnings do not block
it. Text typed into the [text editor](#text-editor) and not applied yet is applied first (or
you are asked, see there). If the file already has exactly the content that would be saved,
nothing is written ("Nothing to save"), so pressing Ctrl+S again does not touch the file or its
backups. Otherwise:

1. Only the values you changed are applied to the text the file had when it was loaded. A
   changed value keeps the comment after it; a removed value disappears with the comment lines
   directly above it; a hotkey that got a new key combination keeps its place; rules that you
   moved move together with their comments, and so does the comment after an element of a
   list spread over several lines. New values are added to the end of their section, new
   sections to the end of the file. Values you never touched — including defaults that are not
   in your file — are not added. Text with line breaks is written as `"first\nsecond"`.
2. The line endings of the file are restored (see below), then the result is read back and
   compared with the intended values. If they differ (which would be a bug), nothing is
   written; you can save a freshly formatted file instead (its comments are lost; the old file
   is kept as a backup).
3. The new text is loaded the way Tessera loads it, together with the machine files. If Tessera
   would refuse it, nothing is written and the reasons are shown. One exception: if the machine
   files themselves cannot be loaded (Tessera then refuses to start whatever your file
   contains, and only an administrator can fix them) and your file is fine on its own, it is
   saved and a message says that Tessera will not load the configuration until the machine
   files are fixed.
4. If the file was changed by another program since it was loaded, nothing is written; you
   choose to **merge**, **reload** (drop your changes) or **overwrite**. A merge applies the
   values you changed (compared with the version of the file you edited: the file as it was
   loaded or saved, or the default configuration if there was no file yet; after Undo past a
   reload, the version before that reload) to the new version and keeps everything else of it;
   values changed on both sides keep your value and are listed. If the other program turned a
   table that holds a value of yours into a single value (for example a binding with
   application entries into a plain command), your whole table is kept and listed.
5. The previous version is kept as a [backup](#backups). The text is written to a temporary
   file in the same folder and flushed to the disk, and the temporary file replaces
   `tessera.toml` in one step. Programs reading the file (Tessera's file watcher) see either
   the old or the new file, never a partial one. Links are kept, see
   [Links](#links-dotfiles).
6. Tessera applies the file automatically when `[daemon] watch_config` is on (the default).
   Otherwise the settings ask the running Tessera to `reload-configuration` and show its answer.

You can go on editing while the file is written: values you change, text you apply in the text
editor and an import stay as they are and unsaved. Reloading or merging a version that another
program wrote waits until the file is written. Closing the window while the file is written
lets the save finish first.

A key combination typed into a field of the Hotkeys page is stored when the field loses the
focus, and also when you save (Ctrl+S) or close the window while the field still has it: an
invalid combination stops the save and is reported, and closing then asks first. A complete
new binding that was not added yet is added when you save or close (closing then asks); an
incomplete one stays in its row.

Example: changing *Resize delta* to 75 and adding a rule in this file

```toml
[general]
# bigger steps for my 4k screen
resize_delta = 50   # px

# chat apps
[[rules]]
exe = "Discord.exe"
workspace = "chat"
```

saves as

```toml
[general]
# bigger steps for my 4k screen
resize_delta = 75   # px

# chat apps
[[rules]]
exe = "Discord.exe"
workspace = "chat"

[[rules]]
exe = "Spotify.exe"
workspace = "music"
```

Other details:

* If the file does not exist yet, it is created on the first save from the commented default
  configuration (as `tesserac init` writes it). When machine defaults exist, a file with only a
  header is created instead, so that the machine defaults keep applying to everything you do
  not change.
* Line endings are kept per line: every line that was in the file keeps its line ending (CRLF
  or LF); new lines get the line ending most lines of the file have (on a tie, that of the
  first line). Line breaks inside multi-line strings are part of the value and never change.
  The text editor shows plain line breaks (no invisible carriage returns); text applied there
  gets the line endings of the file the same way: unchanged lines keep theirs, typed lines get
  the most common one.
  A UTF-8 byte order mark is kept. Files saved as UTF-16 (for example by Windows PowerShell 5)
  are read and written back as UTF-8 with a byte order mark.
* Special numbers that TOML allows (`nan`, `inf`) are values like any other: a file containing
  them can be edited and saved, and they are written back as they were.
* When another program changes the file while there are no unsaved changes, the settings reload
  it and say so; Undo goes back to your version (saving that is a conflict, see above). With
  unsaved changes a message offers reload, merge or keep editing.
* Closing the window with unsaved changes asks whether to save them.
* When an installer needs the program's files (an upgrade with the MSI), the window closes by
  itself and opens again after the installation, unless closing the window yourself would ask
  first: unsaved changes, text typed into the TOML editor and not applied, a key combination
  typed into a field that still has the focus, or a complete new binding that was not added
  yet. Then it stays open and says so; save or discard them, close the window and retry in the
  installer (see [installation.md](installation.md#upgrading-with-the-installer)). The window
  checks again right before it closes, so a change made while the installer asks is kept as
  well. Only a forced shutdown (`MSIRMSHUTDOWN=1`) ends the program anyway, after about 30
  seconds.

### Backups

Before the file is replaced, its previous version is kept next to it as `tessera.toml.bak`; the
four versions before that are kept as `tessera.toml.bak.1` (the newer) to `tessera.toml.bak.4`
(the oldest). So the file you had before an import is still there after the next saves. A save
that changes nothing writes no backup.

### Links (dotfiles)

* **Symbolic link** (for example `tessera.toml` linked into a dotfiles repository): the settings
  write to the file the link points to, in the same safe way (the temporary file is created next
  to that file), and the link stays. The backups are kept next to the link, not in the linked
  folder.
* **Hard link** (the file has several names), or a symbolic link to a file in a folder where no
  temporary file can be created: replacing the file would separate it from its other names (or
  is not possible), so the new content is written into the file itself and flushed to the disk,
  after the backup was written. This is not a single step: a program reading the file at that
  moment can see a partial file (Tessera's file watcher waits for the writes to settle). If
  writing fails, the previous content is written back.
* The backups are written next to `tessera.toml` (next to the link for a symbolic link). In a
  folder where you cannot create files no backup can be kept, so saving fails with "cannot back
  up" and the file stays as it was.
* On Windows the new file gets the permissions its folder gives new files; permissions set on
  the file itself (a custom access list) are not copied. On other systems the permissions of the
  file are kept.

## Starting and stopping Tessera

The toolbar shows whether Tessera is running: checked every four seconds, also while a tab asks
Tessera for its status, and at once when a request finds Tessera gone. **Start** runs
`tessera.exe` from the folder of the settings application in the background, with the same
`--config` as the settings; **Stop** asks Tessera to stop (all windows are restored), like
`tesserac start` and `tesserac stop`.

### Start at sign-in

The *Startup* group of the **Daemon** page has the switch **Start Tessera when I sign in**. It
manages the same login entry as `tesserac autostart enable` / `disable` (the value `Tessera`
under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`): only for your user account, no
administrator rights needed. It is a Windows setting, not part of `tessera.toml`: it takes
effect at once (a notice confirms it, or shows why the registry refused it) and does not need
**Save**; Undo and Discard do not touch it.

* The entry starts the `tessera.exe` in the folder of the settings application. When the
  settings edit another file than the default one (`--config`), the entry passes that file
  with `--config`; the help line under the switch says so.
* The line below shows the entry. When it starts another `tessera.exe` (an old install
  location, a launcher of another tool) or another configuration file than the one being
  edited, it says what differs and **Fix** rewrites the entry for this installation and file.
  Entries written by hand or by other tools are understood (unquoted paths with spaces,
  `--config=<file>`, `-c <file>`, the long path forms `\\?\C:\…` and `\\?\UNC\server\share\…`,
  and environment variables such as `%LOCALAPPDATA%`, which Windows replaces when it runs the
  entry; in a plain `REG_SZ` value that is observed behaviour, not verified at a sign-in; the
  line shows the entry as stored).
* A configuration file whose path contains `%NAME%` of a defined environment variable (e.g. a
  folder named `%USERNAME%`) cannot be registered: Windows would replace it at sign-in and
  start another file. The notice says so; rename the folder or use another path.
* The entry is read again whenever you open System › Tessera, so changes made with `tesserac`
  meanwhile show up there.
* **Elevated scheduled task:** when you open System › Tessera, the settings application also
  looks (in the background, read only) for a scheduled task that starts Tessera with the
  highest privileges at sign-in, as described in
  [Running elevated](installation.md#running-elevated): a task in the root folder of the Task
  Scheduler named `Tessera` or starting a `tessera.exe`. If there is one, a note below the
  status says to leave the switch off, and warns when it is on: with both, two instances start
  at sign-in, and if the one from the Run key is first, Tessera runs without administrator
  rights and cannot manage elevated windows. Turn the switch off then; the task is not changed.
  Should the Task Scheduler list tasks in that folder which your account may not read (one that
  another administrator account created, for example), the note names them as well: one of them
  might start Tessera. Whether Windows lists such tasks to your account at all has not been
  verified.
* On other systems than Windows the switch is greyed out ("Only on Windows").
* An entry in the machine's Run key (`HKLM`, set up by an administrator for all users) is not
  shown here (see [installation.md](installation.md#start-at-login)).

## Troubleshooting

| Symptom | What to do |
|---|---|
| The window does not open; the log says that no OpenGL context could be created | The settings application draws with OpenGL 2.0 or newer, which every Windows 10/11 graphics driver provides. Virtual machines and remote sessions without a GPU driver may lack it: install the graphics driver of the VM, or place a software OpenGL `opengl32.dll` (Mesa llvmpipe) next to `tessera-settings.exe`. Edit `tessera.toml` with a text editor meanwhile. |
| Starting it again does nothing | One instance runs per user; the open window is brought to the front. If it is on another virtual desktop, switch there. |
| Save is greyed out | There is an error (see the problems list) or nothing changed. |
| "Not saved: … would not load" | Tessera's own loader refuses the content; the message lists the reasons. |
| "Not saved: the text in the TOML editor … is not valid" | Text typed into the **Text editor** has an error; fix it there or press **Revert text**. |
| "Saved, but Tessera will not load the configuration …" | The machine configuration files of your administrator cannot be loaded; Tessera refuses to start until they are fixed. |
| A setting is greyed out with 🔒 | Your administrator locked it in the machine policy. |
| Monitors or open windows are missing | Tessera must be running; press **Refresh**. |
| A key combination cannot be recorded | It is registered by Tessera or another program; type it. |
| "Cannot write the sign-in entry: …" | Windows refused to change the Run key (for example a policy of your administrator); `tesserac autostart enable` reports the same. "Windows would replace %…% in the path": the path of the configuration file (or of the installation) contains the name of an environment variable between `%` signs; use a path without it. |
| "The scheduled task … starts Tessera elevated" under the switch | Tessera is started elevated by a scheduled task ([Running elevated](installation.md#running-elevated)); leave the switch off. |
| The wallpaper/effect list shows only names | The FX service is not running; enable wallpapers or RGB, save, and press **Refresh** once it started. |

The settings application logs to the Tessera log folder (`tessera-settings.<date>.log`; File →
Open logs) with the level of `[daemon] log_level`.
