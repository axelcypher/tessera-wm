# Changelog

All notable changes to Tessera are listed here, newest first. Every release has the sections
that apply, in this order:

* **Configuration** — keys that were added, renamed or removed, and changed defaults. Read this
  before an upgrade, and before going back to an older version (see
  [docs/installation.md](docs/installation.md#configuration-across-versions)).
* **Added**, **Changed**, **Fixed**, **Removed**, **Security**.

Versions follow [Semantic Versioning](https://semver.org); before 1.0, a minor version (0.x)
may change the configuration format. Release tags are `v<version>`; prereleases have a suffix
such as `-rc.1`.

## [Unreleased]

### Configuration

* New section `[community_rules]` (`enabled`, `url`, `interval_hours`, `exclude`). It is
  **enabled by default**: Tessera makes an HTTPS request to GitHub once a day. Set
  `enabled = false` (also in `policy.toml`) to switch it off.
* New section `[desktop_icons]` (`opacity`, `hidden`, `auto_hide`, `auto_hide_delay`, `fade`).
  The defaults leave the desktop icons alone.
* `[wallpaper] span` also takes `"desktop"` (one seamless canvas over all monitors) and
  `"monitor"` (the same as `false`). `false` stays the default and `true` keeps its meaning (one
  window over all monitors), so existing files look as before. `[[wallpaper.monitors]]` entries
  have a new `span` (`"desktop"` or `"monitor"`) and no longer need `wallpaper`.
* `[wallpaper.scenes.<name>] background` also takes a table: `{ image = "…" }` or
  `{ video = "…" }` with `fit`, `color` and `fallback`. A string stays a wallpaper package.

### Added

* Wallpapers: **image and video backgrounds** for scenes. Images (PNG, JPEG, BMP, GIF, TIFF, ICO;
  WebP, HEIF, AVIF with their codecs) are decoded once with WIC and cost nothing while they stand
  still; videos (everything Media Foundation plays) loop without sound, decoded once per file for
  every monitor that shows them, on the GPU where possible (frames stay on the GPU), at most at
  their own frame rate, and pause with the wallpaper. Fill modes cover/fill, contain/fit,
  stretch, center and tile, per monitor or across the desktop canvas; layers, parallax and
  widgets work over them. A missing file, codec or a damaged file shows a fallback package (or
  a colour) and is reported in the status, the configuration check and a `media-error`
  notification. The scene editor chooses the file (with a file dialog), the fit, the colour and
  the fallback and previews images.

* Wallpapers: **one canvas over all monitors** (`span = "desktop"`). Every monitor renders only
  its own part, at its own resolution and DPI, with per-monitor pausing, and gets its position in
  the canvas (`canvas_rect`, `canvas_size`, `canvas_pos(uv)`, `canvas_uv(uv)` in the shader
  preamble), so wallpapers, scene layers and parallax continue across the edges; monitors that
  show the same wallpaper share its time and render on a common frame grid. All built-in
  wallpapers use it; without `"desktop"` they look as before. The canvas uses virtual desktop
  coordinates in physical pixels (negative left of and above the primary monitor; see
  docs/wallpapers.md, "The desktop canvas", and `tessera_core::canvas`) and follows hot-plug and
  arrangement changes. The settings application has a selector on the Wallpaper tab and per
  monitor.

* Settings application: **Start Tessera when I sign in** on the Daemon page (the per user
  login entry of `tesserac autostart`, no administrator rights needed). It acts at once, shows
  the entry, and offers **Fix** when the entry starts another `tessera.exe` (an old install
  location) or another configuration file. `tesserac autostart enable` accepts `--config` like
  `enable-autostart`.

* Desktop icons: a configurable opacity (10–100 %), the commands `toggle-desktop-icons`,
  `show-desktop-icons` and `hide-desktop-icons` (hotkeys; Windows' own "Show desktop icons"
  setting is not changed) and auto-hide after a delay without activity over the desktop (the
  mouse over the visible desktop, the desktop getting the focus, keys typed on it), with short
  fades. The opacity has not been tried on Windows yet; `opacity = 100` avoids it. Tessera changes only Explorer's icon view, from its own process; if the
  opacity is not possible on a system, the icons are only shown and hidden. A stop, the crash
  recovery (next start, or `tesserac stop` while Tessera does not run) and Explorer restarts
  are handled. `tesserac desktop-icons` shows the status; the settings application has a
  *Desktop icons* tab on the Wallpaper page with a status line.

* komorebi's community application rules (`applications.json` of
  LGUG2Z/komorebi-application-specific-configuration) are downloaded regularly in the
  background and applied below the configured rules, which always win. Conditional requests,
  a cache of the last good version, `exclude`, `tesserac rules community` / `tesserac rules
  update`, and a section on the settings application's *App rules* page.
* The file is converted and compiled on a background thread within limits (rules, conditions,
  regular expressions and their compiled size, see `[community_rules]` in
  docs/configuration.md); a file that exceeds them is rejected and the last good version stays.

### Changed

* **Behaviour of existing configurations:** a configured rule that only places an application
  (`workspace`, `monitor`, `slot`, `follow`) or sets another property of managed windows
  (`sticky`, `border`, `transparency`, `titlebar`, the options `layered` and `slow-start`) now
  wins over a community `ignore` of that application: the window is managed and placed as
  before. Without this, rules such as `exe = "Zoom.exe"`, `workspace = "chat"` would stop
  working, because the community file ignores Zoom (and e.g. paint.net, Dropbox, the Snipping
  Tool). The community rules that your rules override are listed by `tesserac rules community`
  and on the *App rules* page.
* A community `ignore` gives way only to a rule of yours that looks at every property it looks
  at (`exe`, `class`, `title`, `path`; a `path` condition also counts for `exe`). The community's
  `ignore`s for some windows of an application (the dialogs of the JetBrains IDEs, Photoshop's
  dialog boxes, plug-in and picture-in-picture windows) therefore stay in force when you place
  or manage the whole application by `exe`; these windows are not tiled. A rule of yours for
  those windows (e.g. with `class = "SunAwtDialog"`) or `exclude` still overrides them, and a
  rule of yours without `exe` or `path` does not override a community `ignore` of an
  application.

## [0.1.0] — first release (not yet published)

### Configuration

* First version of the format: `tessera.toml`, `defaults.toml` and `policy.toml`, described in
  [docs/configuration.md](docs/configuration.md) and by the JSON schema
  (`schema/tessera.schema.json`, `tesserac schema`).

### Added

* Tiling window manager (`tessera.exe`): layouts, stacks, floating and sticky windows,
  scratchpad, workspaces per monitor, window rules, built-in hotkeys with binding modes, crash
  recovery and session restore, monitor hot-plugging.
* Command line client `tesserac` with komorebic compatible commands, configuration checks and
  migration from komorebi and yasb.
* Status bar `tessera-bar` with 24 widget types.
* Wallpaper and RGB service `tessera-fx`: shader wallpapers, scenes with parallax, RGB effects
  and native drivers for WLED, QMK (with a firmware module), Roccat Kone Aimo and Corsair Hydro
  coolers, plus OpenRGB, Razer Chroma, Nanoleaf and Govee.
* Settings application `tessera-settings`.
* Machine wide defaults and policy for administrators.
* MSI installer and portable zip with checksums and third-party license notices.
