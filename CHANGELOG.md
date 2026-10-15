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

### Added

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
* For `exe` and `path` only a condition that names the application counts: a negated one
  (`exe != "x.exe"`) or one that every program satisfies (`regex = ".*"`, `ends_with = ".exe"`,
  `path contains "\"`) does not, and neither does a catch-all condition on the class or title.
  A broad style rule such as "no title bars except for one program" no longer lifts the
  community's `ignore`s of whole applications.
* Whether a community `ignore` is lifted no longer depends on the order of your rules: once one
  of them covers it, the actions of all your matching rules apply, also those of rules before
  it.
* `[community_rules] exclude` takes an application out of all community rules: no community rule
  applies to the windows of an excluded executable or of the executables an excluded entry names,
  also no class rule that other entries share (`exclude = ["IntelliJ IDEA"]` now also leaves the
  IDE's dialogs alone, although eight other JetBrains entries ignore `SunAwtDialog` too).
* `tesserac rules community` and the *App rules* page also list the community `ignore`s that
  still keep some windows of a rule of yours ignored, with the condition your rule lacks
  (`uncovered` in the IPC status); the rule editor shows them for its rule. When a window
  appears that such an `ignore` keeps ignored although a rule of yours wants it managed (also
  one the status cannot foresee, such as Unity's `UnityWndClass`), the log says so once.
* The list of overridden community rules is decided with all community rules (a rule of yours
  for Firefox's picture-in-picture window is no longer listed while the class `ignore` of
  Firefox's dialogs keeps the window ignored), takes rules of yours with regular expressions
  into account, and is computed about twenty times faster (a migrated community file as your
  rules: from about 300 ms to about 15 ms).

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
