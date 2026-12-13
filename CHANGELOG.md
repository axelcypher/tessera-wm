# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). The section of a version is the text of its GitHub release.

## [Unreleased]

### Fixed

- Kubernetes status tiles (desktop and Stream Deck plugin) showed *no answer* for a k3s API that
  asks for a client certificate during the TLS handshake: requests now go without one instead of
  failing before they are sent.

## [0.7.1] - 2026-12-12

### Changed

- The app icon (window, taskbar, tray, `tessera.exe`, Stream Deck plugin) is now the symbol as
  white lines on a transparent background, without the dark tile, with the same margin as in all
  Latinum apps. The paused tray icon is grey lines on transparent.
- The release notes, on GitHub and in the update dialog, are the release's section of this
  changelog instead of a generated list of pull requests.

### Fixed

- Settings window: the title bar icon is no longer cut off and keeps 16 px from the window edge,
  in line with the page content.

## [0.7.0] - 2026-12-12

### Added

- **Configuration:** `[[wallpaper.widgets]]`, kind `lyrics`: new key `last_word` (`"stay"`, the default, or
  `"break-off"`). Going back to 0.5.0 with `last_word` in the user file: 0.5.0 does not know the
  key and runs without the user file.
- **Configuration:** `[transparency]`: new keys `mode` (`"uniform"`, the default and the behaviour so far,
  `"overlap"` or `"floating"`), `floating_alpha` (default `255`) and `front_border` (default
  `false`); `[border.colors]`: new key `front`. Going back to 0.5.0 with one of them in the user
  file: 0.5.0 does not know the key and runs without the user file.
- **Configuration:** `[[wallpaper.widgets]]`: seven new kinds of status tile, `kubernetes`, `glances`,
  `crontab-ui`, `backup-ui`, `gatus`, `argocd` and `komodo`, with the keys `url`, `link`,
  `token`, `username`, `password`, `api_key`, `api_secret`, `refresh`, `warn_at`, `critical_at`,
  `anchor`, `scale`, `language`, `longhorn` and `mounts`. Secrets are only referenced
  (`"vault:<mount>/<path>#<FIELD>"`, `"credman:<name>"`, `"env:<NAME>"`); an empty credential
  field reads the kind's standard entry of the Windows Credential Manager
  (`apps/server/<kind>/api-tessera/<FIELD>`, for `kubernetes` with the tile's `name`), so a tile
  usually needs no credential key at all. Two fields whose entries differ only in upper and
  lower case, and a field that names the update token's entry (`latinum/github/releases`), are
  refused. Going back to 0.5.0 with a tile in the user file: 0.5.0 does not know the kind and
  runs without the user file.
- **Configuration:** `[[rules]]` and `[[rules.windows]]`: new key `always_on_top` (`true` or `false`), also in app
  groups. Going back to 0.5.0 with `always_on_top` in the user file: 0.5.0 does not know the key
  and runs without the user file.
- **Configuration:** `[scratchpad]`: new keys `monitor` (index or monitor name; not set: the focused monitor, as
  before), `always_on_top` (default `false`) and `hide_on_focus_loss` (default `false`). Going
  back to 0.5.0 with one of them in the user file: 0.5.0 does not know the key and runs without
  the user file.
- **Configuration:** `[[rgb.devices]]`: new key `start_corner` (`layout = "ring"`; `"top-left"`, the default and the
  behaviour so far, `"top-right"`, `"bottom-right"` or `"bottom-left"`); `zone` now also applies
  to `wled` devices (a segment of the controller). Going back to 0.5.0 with `start_corner` in the
  user file: 0.5.0 does not know the key and runs without the user file; a `wled` device with a
  `zone` drives the whole strip there, and a second one on the same controller fails.
- WLED zones: one strip split into segments in WLED is driven by one device per segment
  (`zone`, by the segment's name or number, also `Segment 1` as WLED shows an unnamed one), each
  placed on its own, for example a strip that runs around two panels of a pegboard. Tessera
  reads the segments from the controller (`/json/si`) and follows when they change; LEDs outside
  every zone stay dark, and a strip that loses every zone goes back to WLED's own effects. A
  controller in WLED's 2D mode is refused. The device layout offers **Duplicate for another
  zone** for WLED devices.
- `ring` layouts start at any corner (`start_corner`; settings app: **Start corner** in the
  device layout's inspector), instead of only at the top-left one.
- Credentials from standard names, the same for all Latinum applications (Scry, Cavea,
  Castellan): the Vault field `<mount>/<path>#<FIELD>` is the generic credential
  `<mount>/<path>/<FIELD>` (user `latinum`). Status tiles read their standard entries
  (`apps/server/argocd/api-tessera/TOKEN`, …) without any configuration; Gatus, backup-ui and
  crontab-ui are asked without authentication while their entries do not exist (backup-ui and
  crontab-ui only while `username` and `password` are both empty: a field written alone needs
  the other's standard entry), Kubernetes, Argo CD and Komodo name the missing entry on the tile
  and in `tesserac fx status`, with where Castellan takes it from. An entry with an empty value
  counts as missing. The daemon writes Tessera's app list for Castellan,
  `%LOCALAPPDATA%\Latinum\credentials\tessera.json`: the entries of the enabled tiles and the
  update token, after every applied configuration change and only when it changes (a failed
  write is tried again after 5 seconds and at the next change), so that Castellan can create
  them from Vault
  ([docs/wallpapers.md](docs/wallpapers.md#widgets-homelab-status-tiles)). A `credman:` name
  under the naming rule (`credman:apps/<path>/<FIELD>`) counts as `vault:apps/<path>#<FIELD>`:
  it is in the app list with that Vault field, a missing entry gets the same text, and one that
  is exactly the field's standard entry counts as the empty field; another name under `apps/`
  (another case, or the Vault field as the empty field shows it, `apps/<path>#<FIELD>`) is
  refused with a message naming both forms that work; other `credman:` names stay kept by hand
  and outside the list. A test checks for every credential field of every kind (empty, `vault:`,
  `credman:` under the rule, and the fields without a standard) and for the update token that
  the entry the tile reads is in the app list with the same name and Vault field. A `kubernetes`
  tile without a `name` reads the standard entry of the name it shows from the host of its `url`
  (`apps/server/<host>/api-tessera/TOKEN`), like Komodo or Argo CD without anything written; only
  an IP address still needs a `name`.
- Settings: **System › Credentials** lists these entries with their purpose, their Vault field
  and whether they hold a value, and stores a value by hand (masked, without undo history, only
  for names of the list); empty
  credential fields of a tile show the Vault field of the standard entry they read
  (*Default: apps/server/argocd/api-tessera#TOKEN*)
  ([docs/settings.md](docs/settings.md#credentials)).
- Homelab status tiles on the wallpaper: a Kubernetes cluster, a host with Glances, crontab-ui,
  backup-ui, Gatus, Argo CD and Komodo, each a widget of its own that you place freely, refreshed
  every 15 seconds while visible, yellow from 85 % and red from 95 %; a click on a tile opens the
  system in the browser. The tiles look like the info bar of the homepage, straight on the
  wallpaper without a card, with short lines between their columns; the tiles of a monitor are
  as tall as the tallest one, so their names line up. In the settings
  app: Wallpaper → Widgets, with a preview of example figures
  ([docs/wallpapers.md](docs/wallpapers.md#widgets-homelab-status-tiles)).
- Rules: `always_on_top = true` keeps a window above all others, `always_on_top = false` takes
  that away from a window whose application puts itself on top; without the key nothing changes.
  Tessera gives the window its own state back when it releases it, when it stops and, after a
  crash, at the next start. The key works in rules, window variants and app groups. In the
  settings app: **App rules** → **More options** → **Always on top**
  ([docs/configuration.md](docs/configuration.md#always-on-top)).
- Scratchpad: `scratchpad.monitor` pins the scratchpad window to a monitor,
  `scratchpad.always_on_top = true` keeps the windows of the scratchpad above all others, and
  `scratchpad.hide_on_focus_loss = true` hides the shown scratchpad window as soon as another
  window gets the focus (its own dialogs and popups keep it shown). In the settings app: **Layout & gaps** → **Scratchpad**
  ([docs/configuration.md](docs/configuration.md#scratchpad)).
- Lyrics widget on the wallpaper: with `last_word = "break-off"` (in the settings app: **Last
  word**, *breaks off and falls away*) the last word of every line breaks off once it has been
  sung, tips over at the corner where it joined the line and falls away while the rest of the
  line stays ([docs/wallpapers.md](docs/wallpapers.md#widgets-lyrics)).
- Overlapping windows with transparency: `transparency.mode = "overlap"` keeps an unfocused
  window that lies in front of another one opaque, `"floating"` gives floating windows their own
  opacity (`floating_alpha`), and `front_border = true` colours the frame of unfocused windows in
  front with `border.colors.front` (Windows 11 system border). No extra windows, timers or blur
  ([docs/configuration.md](docs/configuration.md#transparency)).
- Stream Deck plugin (`Tessera-StreamDeck-<version>-windows-x64.streamDeckPlugin`, installed by
  double-click): homelab status tiles of Tessera's kinds on Stream Deck keys, one tile per key
  with its first two rows (or the second column), its colours, icon and name. It stands on its
  own: each key is set up in the Stream Deck application (kind, address, name, column, own link,
  credential references, details), and nothing of Tessera is read or needed. A short press opens
  the system, a long press asks it again at once. The plugin asks the systems itself with the
  code of Tessera's tiles, only for visible keys, and reads the credentials like Tessera from the
  Windows Credential Manager; the settings page shows what is missing or wrong, the hints of
  `tessera validate` and which entries Castellan fills. A tile is asked, and gets credentials,
  only once it is confirmed on this computer (entering its address on the settings page does
  that; a key from an imported profile asks for it with the host named). The plugin keeps its own
  app list for Castellan (`%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json`) with the
  entries of the confirmed tiles a key showed in the last 30 days
  ([docs/streamdeck.md](docs/streamdeck.md)).

### Changed

- **Configuration:** `[[wallpaper.widgets]]`: at most 32 widgets instead of 16. Going back to 0.5.0 with more than
  16: 0.5.0 refuses the list and runs without the user file.
- The settings window uses the shared Latinum Glas look of all Latinum apps: on Windows 11
  (build 22621 and later) an acrylic backdrop behind a dark veil, surfaces as white steps, white
  as the only accent, compact sizes (controls 26 px, title bar 36 px, tabs 30 px). Older Windows
  versions, the light theme and `TESSERA_SETTINGS_NO_GLASS=1` keep the window opaque. The bar,
  the stackbar, the borders, the wallpaper and their defaults are unchanged.
- New app symbol (window, tray, `tessera.exe`, Stream Deck plugin): white lines on a dark tile,
  drawn from one source (`tessera-common`).
- The settings window draws its symbols as line symbols in the style of Lucide (stroke 1.75,
  16 and 14 points) instead of emoji and Unicode signs: the tiles, the title bar (search, status,
  undo and redo, the menu, the window buttons), the breadcrumb, the arrows of tiles and links, the
  *Add*, *Refresh*, menu, record and close buttons and the signs of information, warnings, errors
  and success. The bar keeps its icon fonts.
- The tray (tooltip, menu and update dialog), `--version` of the programs, `tesserac ping` and
  `tesserac update status`, and the title bar, status badge and Updates page of the settings app
  name the build number of a numbered build, e.g. `Tessera 0.6.0 (build 25)`: test builds of one
  version differ only in it (the fourth field of the file version). A local build shows the
  version alone. The update status has a new field `build` for it.
- Settings: more space between the window's edges and the page, the page tabs, the icon of the
  title bar and the status line (20 px instead of 14 px).
- Releases and test builds: every push to `dev` builds a test build (zip, MSI and checksums with
  the build number in their names, e.g. `Tessera-0.6.0.712-windows-x64.msi`; on helen copied
  to the build folder), and a push to `main` builds, tags and publishes the release of a new
  version by itself; a tag pushed by hand and the dry run still work. The build number, the
  fourth field of the file and MSI version, is now the number of commits (a release has the
  number of the test build of the same code) instead of the run number of the workflow. A pull
  request into `main` gets a release check (from `dev`, version greater than every tag and not
  tagged yet, changelog section present). The rule for when and with which version a release
  is made is in [docs/releasing.md](docs/releasing.md#when-to-release).
- Settings, wallpaper widgets: the preview stays beside the list and the settings on a wide
  page (they scroll on their own) and shows every widget of the monitor, the selected one at
  full strength and the others dimmed, with a monitor choice. Overlapping widgets are marked in
  red in the preview and with ⚠ in the list, and the line below the preview names them. Click a
  widget to edit it, drag it to move it; the rows that place it (position, anchor, size,
  direction, alignment, max width) sit right below the preview
  ([docs/settings.md](docs/settings.md#widgets)).

### Fixed

- Automatic updates work with the private repository: Tessera now sends a token with read
  access from the credential manager (`latinum/github/releases`, shared with the other Latinum
  applications) to GitHub's API and downloads the installer and `SHA256SUMS.txt` through the API,
  following the redirect to GitHub's storage itself and without the token. Until now every check
  ended with "status 404" and no update was ever found. Castellan creates the entry from Vault
  (`apps/extern/github/latinum-releases-read#TOKEN`); without it, store the token under System ›
  Credentials in the settings or with `cmdkey /generic:latinum/github/releases /user:latinum /pass`
  (it asks for the token) ([docs/installation.md](docs/installation.md#automatic-updates));
  `tesserac update status` and
  System › Updates in the settings application show whether it is used. A token that is refused
  while downloading is explained like one refused while checking, and a repository that was
  renamed or moved is reported as such instead of a bare "status 301".

### Security

- The programs, the program of the Stream Deck plugin and the MSI are signed with the
  self-issued Latinum code signing certificate shared by all Latinum apps, with a timestamp
  (test builds too). Windows shows an unknown publisher until the certificate is trusted; how to
  check the signature and optionally trust the certificate:
  [docs/installation.md](docs/installation.md#verifying-a-download).
- Tessera's app list for Castellan holds names and Vault paths only, never values. It is trusted
  like the Credential Manager itself: whoever can change it runs as the same user and could read
  the entries directly; what Castellan copies stays limited by the Vault policy of its role
  ([SECURITY.md](SECURITY.md#credentials)).

## [0.5.0] - 2026-11-15

### Added

- **Configuration:** `[[wallpaper.widgets]]`: new kind `lyrics` with the keys `font_family`, `font_size`, `align`,
  `max_width` and `shadow` for the text and `offset_ms`, `online`, `lyrics_dir`, `reveal` and
  `fallback` as in the bar's lyrics widget. `position` and `color` now have a default per kind
  (unchanged for the audio trace; for lyrics the lower centre of the monitor and white). The
  configuration check warns about keys a widget's kind does not read. Going back to 0.4.0 with
  a lyrics widget in the user file: 0.4.0 does not know the kind and runs without the user
  file.
- A lyrics widget on the wallpaper: the current line of the playing song, built up word by word
  as it is sung, over the wallpaper on the monitors you choose, with its own position,
  alignment, font, size, colour, width and a soft shadow that keeps it readable on bright
  wallpapers. It uses the same lyrics as the bar's lyrics widget (local `.lrc` files, the cache,
  LRCLIB when allowed), shows `♪` in music breaks and artist and title while a song has no
  synchronized lyrics, and hides while nothing plays. The settings app adds it under Look >
  Wallpaper > Widgets, where the kind is now chosen when a widget is added (audio trace or
  lyrics), and shows only the options of the widget's kind
  ([docs/wallpapers.md](docs/wallpapers.md#widgets-lyrics)).

### Changed

- Settings, *App rules*: the list of apps and the selected app scroll on their own, so the list
  stays in view while a long app is edited.
- Settings: the quick-choice tiles at the top of a page share the width of the window and grow
  until their whole description fits, instead of cutting it off after two lines.

### Fixed

- Settings, *Device layout*: the list of devices is a column beside the canvas again (it was laid
  out as one row across half the page), and the canvas is fitted again when its size changes
  until it is zoomed or panned (it could open at 2 %).

## [0.4.0] - 2026-11-14

### Added

- **Configuration:** `[[rules]]`: new key `apps` for app groups: one rule for several applications that should
  behave the same (`apps = ["Discord.exe", { exe = "slack.exe", class = "…" }]`); its settings and
  window variants apply to all of them. An application's own rule wins over its group wherever it
  stands. Going back to 0.3.0 with a group in the user file: 0.3.0 does not know `apps` and runs
  without the user file.
- RGB: a status for every device that says whether it works and, if not, why – and whether the
  cause is the network or the device, another program, the configuration or Tessera
  (connected, connecting, reconnecting, unreachable, name not resolved, connection refused, not
  found, in use, not responding, protocol error, not receiving, configuration problem, disabled),
  with the last error, since when, the last frame, failed attempts and the next one. The settings
  app shows it on the RGB page (a coloured dot with the status in words under each device on the
  *Lighting* tab, details on click, **Retry now**; the dot in the device list and on the canvas of
  the *Device layout* tab), `tesserac fx rgb-status` prints it and `tesserac fx rgb-retry`
  tries again at once. A connected WLED controller is checked now and then (`/json/info`, every
  30 s, with a backoff while it does not answer, never while the LEDs are off), which also tells
  when it does not show Tessera's frames or is driven by another address. IPC: `list-devices`
  carries `problem`, `since`, `last_frame`, `attempts`, `retry_at` and `answered`; new request
  `rgb-retry`. See [docs/rgb.md](docs/rgb.md#device-status).

### Changed

- **Configuration:** Bar, `lyrics` widget: the default of `fallback` is now `"title"`: while a song has no
  synchronized lyrics, while they are looked up and when they cannot be fetched, the widget
  shows artist and title (muted) instead of disappearing. `fallback = "hide"` keeps the old
  behaviour.
- **Settings: new look and navigation.** The settings app is monochrome now (white as the only
  accent, muted status colours; the light theme mirrors it) and structured as areas in a title
  bar of its own (*Windows*, *Look*, *RGB*, *System*, *File*) with the pages of an area as tabs
  below. Every page starts with a header (title, what it is for, *N changed*), shows its main
  decision as large tiles (for example the default layout, where the bar is, how the wallpaper
  covers the monitors, where RGB colours come from, which updates are offered) and the rest as
  tiles with a summary of their values that open subpages with a breadcrumb. Titles, labels, help
  text, values that are not set (grey italics) and links (underlined, with an arrow) look clearly
  different. The title bar keeps everything of the Windows one: moving, double-click to
  maximize, snapping, the snap layouts of the maximize button, resizing and the scaling of each
  monitor. The search lists its matches below the field with where they are, and opens the
  subpage of a setting. RGB has three pages now (Lighting, Devices, Device layout) and updates a
  page of their own. See [docs/settings.md](docs/settings.md#the-window).
- Settings: importing settings of another window manager, hotkey program or bar is one entry,
  **Import settings…**, in the ⋯ menu; it finds out what each file contains by itself.
- Settings, *App rules*: app groups: a *Groups* section above the apps (with the icons of their
  apps, searchable by every app), **New group**, a group page with its apps and the usual editor,
  **Add to group…** / **Remove from group** on an app, and **Make a group** for apps whose rules
  have the same settings (only where the result behaves the same).
- Settings, *Bar*: the lyrics widget is easy to find: the list of widget types says what each
  type shows, choosing a type suggests a name, and **Add lyrics** puts a lyrics widget into the
  center section in one click. Its options have a group of their own (offset slider, LRCLIB
  check box with what is sent, lyrics folder, reveal and fallback as choices).

### Fixed

- RGB, WLED on a weak Wi-Fi link: the LED count read from the controller is kept across
  reconnects (it was asked again before every reconnect, and Tessera sent nothing while it did
  not answer), its HTTP requests wait up to 3 s instead of 1 s, and the hand-back frame on exit is
  sent three times (a single lost copy could leave the strip dark in realtime mode until WLED
  restarted).
- Settings, *Wallpaper → Widgets*: the music settings of the audio trace hid what matters
  between sliders that do not apply. "Listens to" (the band) now follows "Reacts to" directly,
  only the sliders of the chosen mode are shown (values of the other mode stay in the file), and
  the **Output device** (`[wallpaper] audio_device`) can be set there as well.

## [0.3.0] - 2026-11-12

### Added

- **Configuration:** Rule conditions: `{ any = [...] }` lists alternatives for one property (at least one must
  match), and the new key `match = "any"` of a rule or window variant makes one of its `class`,
  `title` and `path` conditions enough (a rule's `exe` must match in any case).
- **Configuration:** Window variants (`[[rules.windows]]`) take a `path` condition, also on its own.
- **Configuration:** Bar: new widget type `lyrics` with the keys `offset_ms`, `online`, `lyrics_dir`, `reveal` and
  `fallback` in `[bar.widgets.<name>]`.
- **Configuration:** Audio trace widgets (`kind = "audio-trace"`): `band` (`"all"`, `"bass"`, `"mid"`, `"treble"`)
  picks the part of the sound that drives the line, and `smoothing` (0–1) calms the loudness that
  `mode = "level"` and the jitter follow. The defaults behave as before.
- **Configuration:** `[wallpaper] audio_device` picks the output device whose sound is captured (a part of its name
  or its endpoint id; empty = the default device as before). It applies to every audio reactive
  wallpaper, effect and widget.
- **Configuration:** Going back to 0.2.0 with one of the configuration keys above in the user file: 0.2.0 does
  not know them and runs without the user file
  ([configuration across versions](docs/installation.md#configuration-across-versions)).
- Bar: the `lyrics` widget shows the current line of the playing song's synchronized lyrics and
  builds it up word by word as it is sung (exact with enhanced LRC, estimated from the
  syllables otherwise), with `♪` in instrumental parts, a frozen line while paused, and seeks
  followed. Lyrics come from local `.lrc` files, a cache in `%LOCALAPPDATA%\Tessera\lyrics` or
  [LRCLIB](https://lrclib.net); with `online = true` (the default) the title, artist, album and
  length of the track are sent to lrclib.net ([docs/bar.md](docs/bar.md#lyrics-05-s)).
- Audio trace: with a band, the line pulses on the onsets the audio analysis finds in that part
  of the spectrum (every clear rise, also a kick drum under a held bass note or a hi-hat right
  after a snare drum), so `band = "bass"` pulses on kick drums, `"treble"` on the hi-hats. Soft
  hi-hats need a higher sensitivity (0.7–0.8 is recommended for the treble), a bass line of its
  own pulses only in part, and the mids also pulse on the click of a kick drum. The settings'
  *Widgets* tab has **Listens to** and **Smoothing**, and the preview follows both.
- Audio capture of a chosen output device (`[wallpaper] audio_device`). `tesserac fx status`
  lists the active output devices (`audio.capture.devices`). If no active device matches, the
  default one is captured; the status (`audio.capture.warning`) and the log say so.

### Changed

- Settings: unset values are greyed out everywhere ("not set", "Default (…)", empty fields),
  required fields have a red "*", "More options" looks like a button, section titles stand out,
  and setting rows follow fixed heights (32 px, 48 px with a help line). The *App rules* page
  edits the new OR conditions ("All must match / Any one matches") and a variant's path.
- Minimizing keeps stacks: a window minimized out of a stack returns into that stack when it is
  restored (at its former place, in front and focused), also after a restart of Tessera and if
  the stack was moved to another workspace or monitor meanwhile. Before, it came back as a tile
  of its own. It still gets a tile of its own if none of its former stack mates is tiled any
  more, or if they are on a workspace without tiling.

### Fixed

- Settings, *App rules*: apps without an open window showed a letter instead of their icon; the
  icon is now found through the rule's path, the registry, Start-menu shortcuts and Store
  packages too.

## [0.2.0] - 2026-11-10

### Added

- **Configuration:** New section `[update]`: `enabled` (default `true`), `channel` (`"stable"` or `"prerelease"`,
  default `"stable"`) and `interval_hours` (default `6`, 1–720).
- **Configuration:** `[[rules]]`: new keys `windows` (window variants, `[[rules.windows]]`) and `windows_match`
  (`"all"`, default, or `"first"`). A rule now holds everything about one application: variants
  narrow it down by `title` or `class` and override its keys; within one rule a variant's action
  replaces the rule's action, also `ignore`. Existing files keep working unchanged. Going back to
  0.1.0 with variants in the user file: 0.1.0 does not know `windows` and runs without the user
  file ([configuration across versions](docs/installation.md#configuration-across-versions)) —
  turn the variants into separate rules first (see
  [docs/configuration.md](docs/configuration.md#window-variants)).
- **Automatic updates**, like those of the arch-tools apps: the window manager looks for a new
  GitHub release about a minute after it starts and then every six hours (errors are only
  logged), announces a new version once with a tray notification and an *Install update x.y.z…*
  entry in the tray menu, and installs it only after you confirm: it downloads the MSI and the
  release's `SHA256SUMS.txt`, verifies the checksum and runs `msiexec /passive` (the installer
  closes Tessera and starts it again). A portable copy gets the release page instead.
  `tesserac update status|check|install`, an *Updates* section on the *Daemon* page of the
  settings application, IPC requests `update-status`, `check-for-update` and `install-update`.

### Changed

- Settings, *App rules*: the page lists applications (with icon, search and a summary) next to
  the selected application. Its editor leads with what happens with the windows (Tessera decides,
  tile, float, scratchpad, ignore) and where they go, folds the rest into "More options" and hides
  options that do not apply to the chosen behaviour. Window variants are edited with the
  application, and separate rules of one application can be combined into one.

### Fixed

- `[transparency]`: windows that draw with OpenGL, Vulkan or DirectX — the settings app among
  them — flickered with every frame once they had lost the focus a single time. Tessera made a
  window layered for its translucency and left it layered when it was opaque again; the window
  is now layered only while it is translucent. A window that version 0.1.0 left layered keeps
  flickering until it is opened again.
- `[desktop_icons]` with an `opacity` below 100 on the raised desktop of Windows 11 24H2 and
  later: whenever the icons were visible, a dark film lay over the whole wallpaper, as dark as
  the icons were opaque, and with `auto_hide` the wallpaper grew darker and brighter with every
  fade. Tessera made the icon view a layered window of its own, which Windows draws opaque
  there. It now gives the opacity to the layered window the shell composes the icons on
  (`SHELLDLL_DefView`, only its alpha value): the icons are translucent and the wallpaper keeps
  its brightness (checked on a real desktop).
- Wallpaper `nebula`: the brightness of the whole picture rose and fell all the time — by a
  factor of three to five within minutes, more with large clouds (`scale` below the default),
  because the clouds drifted through the noise and ever new bright or dark structures came into
  view. The clouds now swirl in place: brightest and darkest picture differ by about a quarter
  at most (spread about 5 %) at any `scale` and `speed`, and the picture moves nearly as much as
  before.

## [0.1.0] - 2026-11-04

The first published release. What it contains:

- Tiling window manager (`tessera.exe`): layouts, stacks, floating and sticky windows,
  scratchpad, workspaces per monitor, window rules, built-in hotkeys with binding modes, crash
  recovery and session restore, monitor hot-plugging.
- Command line client `tesserac` with komorebic compatible commands, configuration checks and
  migration from komorebi and yasb.
- Status bar `tessera-bar` with 25 widget types.
- Wallpaper and RGB service `tessera-fx`: shader wallpapers, scenes with parallax, RGB effects
  and native drivers for WLED, QMK (with a firmware module), Roccat Kone Aimo and Corsair Hydro
  coolers, plus OpenRGB, Razer Chroma, Nanoleaf and Govee.
- Settings application `tessera-settings`.
- Machine wide defaults and policy for administrators.
- MSI installer and portable zip with checksums and third-party license notices.
- First version of the format: `tessera.toml`, `defaults.toml` and `policy.toml`, described in
  [docs/configuration.md](docs/configuration.md) and by the JSON schema
  (`schema/tessera.schema.json`, `tesserac schema`).

The sections below list the changes made after this scope was first written down, while 0.1.0
was not yet published.

### Added

- **Configuration:** New bar widget type `taskbar` with the options `scope` (`"all"`, `"monitor"`, `"workspace"`)
  and `icon_size` (8–64, default 16).
- **Configuration:** New rule key `scratchpad = true`: the window goes to the scratchpad as soon as Tessera manages
  it (hidden, floating) instead of onto a workspace; `toggle-scratchpad` shows it with the rule's
  `geometry`, or with the size of `[scratchpad]`.
- **Configuration:** `[layouts.<name>]` takes `rows` instead of `columns`: rows from top to bottom (for a monitor in
  portrait orientation) with `height` instead of `width`, the same `kind`, `capacity` and `split`;
  inside a row the containers are side by side by default (`split = "vertical"`). A layout has
  either `columns` or `rows`. Existing column layouts are unchanged.
- **Configuration:** New section `[community_rules]` (`enabled`, `url`, `interval_hours`, `exclude`). It is
  **enabled by default**: Tessera makes an HTTPS request to GitHub once a day. Set
  `enabled = false` (also in `policy.toml`) to switch it off.
- **Configuration:** New section `[desktop_icons]` (`opacity`, `hidden`, `auto_hide`, `auto_hide_delay`, `fade`).
  The defaults leave the desktop icons alone.
- **Configuration:** `[wallpaper] span` also takes `"desktop"` (one seamless canvas over all monitors) and
  `"monitor"` (the same as `false`). `false` stays the default and `true` keeps its meaning (one
  window over all monitors), so existing files look as before. `[[wallpaper.monitors]]` entries
  have a new `span` (`"desktop"` or `"monitor"`) and no longer need `wallpaper`.
- **Configuration:** `[wallpaper.scenes.<name>] background` also takes a table: `{ image = "…" }` or
  `{ video = "…" }` with `fit`, `color` and `fallback`. A string stays a wallpaper package.
- **Configuration:** New RGB backend `backend = "hyperx-mic"` for `[[rgb.devices]]`.
- **Configuration:** New keys of `[[rgb.devices]]`: `position` and `size` (the device in desktop pixels instead of
  canvas coordinates), `flip_x`, `flip_y`, `columns`, and the layouts `matrix` and `point`.
  Existing devices with `x`, `y`, `width` and `height` work as before.
- **Configuration:** `[[rgb.devices]]`: new backend `gigabyte-fusion2`; for it `zone` names a zone of the board
  (`D_LED1`–`D_LED4`, `LED1`–`LED8`) and `led_count` the LEDs on a D_LED header.
- **Configuration:** New key `stack` of `[[rules]]` (stack groups, see below).
- Bar widget `taskbar`: the open windows as program icons, one button per program with its
  windows stacked on it, like the taskbar of Windows. It also lists the windows Tessera hides on
  other workspaces, in stacks and in the scratchpad; `scope` limits it to the bar's monitor or
  its focused workspace. A left click brings the program to the front (or minimizes it, or
  switches to its next window), a right click lists its windows. See
  [docs/bar.md](docs/bar.md#taskbar).
- Command `focus-window <handle>`: focuses a managed window by its handle, switching to its
  workspace, restoring it or showing it from the scratchpad.
- Custom layouts of rows (`rows` in `[layouts.<name>]`), the counterpart of the column layouts
  for monitors in portrait orientation. The settings show a choice of *Columns* or *Rows* for
  each custom layout.
- Custom layouts can be resized: the resize commands and dragging an edge change the width of a
  column or the height of a row, and inside a column or row the border between two containers.
  `balance` restores the sizes of the definition. Every custom layout keeps its own sizes.
- Stackbars are drawn with per-pixel transparency (Direct2D and DirectWrite in a layered
  window, as smooth as the bar): translucent tabs, alpha `00` for invisible surfaces (clicks on
  them reach the window behind), antialiased text with an ellipsis for long titles, rounded upper
  corners, a gap between the tabs and the program icon in each tab. A bar is only redrawn when
  its titles, focus, size or settings change. Tabs that do not fit end exactly at the right edge
  of the container, and the overlay focus border of a stack encloses its stackbar instead of
  covering the lower edge of the tabs. Icons of executables are read in the background and kept
  across workspace switches.
- Window rules: **stack groups** (`stack = "chat"` in `[[rules]]`). A tiled window of a group
  that Tessera places on a workspace (when it starts managing it, or when an
  `enforce = "always"` rule brings it there) joins the stack of another window of its group on
  that workspace, the one focused last if there are several; without one it gets a tile of its
  own as before. A new window comes to the front and takes the focus; an enforced move joins
  behind the window in front, so the focus stays (the window you are working in comes to the
  front of a stack on screen and keeps the focus; moved out of view, the focus stays on your
  workspace, as with `send-to-workspace`). The group goes before `general.new_window` and
  `slot`; floating, sticky and ignored windows are not stacked, nor is anything new on a
  workspace without tiling (stacks made before tiling was switched off stay, without
  stackbars), and `tesserac check` warns about such rules and about empty group names.
  Group names ignore surrounding spaces and the case of ASCII letters, like workspace names.
  Stacks the user takes apart stay apart; session restore and reconnected monitors keep the
  stacks. The *App rules* page edits the group with suggestions of the groups in use.
- Wallpapers: **image and video backgrounds** for scenes. Images (PNG, JPEG, BMP, GIF, TIFF, ICO;
  WebP, HEIF, AVIF with their codecs) are decoded once with WIC and cost nothing while they stand
  still; videos (everything Media Foundation plays) loop without sound, decoded once per file for
  every monitor that shows them, on the GPU where possible (frames stay on the GPU; a frame the
  decoder delivers in system memory is uploaded instead), at most at their own frame rate, and pause
  with the wallpaper. Fill modes cover/fill, contain/fit, stretch, center and tile, per monitor or
  across the desktop canvas; layers, parallax and widgets work over them. A missing file, codec or a
  damaged file shows a fallback package (or a colour) and is reported in the status, the
  configuration check and a `media-error` notification; while a picture loads the monitor keeps what
  it shows, standing still (no fallback flashes up). A video that breaks while it plays holds its
  last frame without costing anything, is reported, and is opened again after 2 s, then at growing
  intervals up to 5 minutes, also when it breaks again soon after opening (reported once per
  series). Opening and closing videos never stalls the other monitors, also not for a file on a
  network drive that is away: files the configuration names (images, videos, package directories,
  the configuration itself when it is reloaded) are only read on helper threads, never by the
  renderer or by the thread that answers `tesserac fx …` and pauses the wallpapers (only the cache
  of the built-in shaders under `%LOCALAPPDATA%` is read there, when a GPU device is created). At
  the start only the configuration file is read before the service runs; the wallpapers appear once
  the packages are scanned (the LEDs start at once with a built-in effect or `source = "screen"`; an
  effect of your own waits for the scan, and a change of the configuration that switches them off or
  to such an effect takes effect at once), and `tesserac fx wallpapers`, `fx effects`, `fx wallpaper
  <name>` and `fx effect <name>` wait up to 2 s for a scan, so a package installed just before is
  found. The scene editor chooses the file (with a file dialog), the fit, the colour and the
  fallback and previews images in the size of the area they fill (the desktop canvas as the renderer
  builds it, also from per-monitor `span` entries).
- Wallpapers: **one canvas over all monitors** (`span = "desktop"`). Every monitor renders only its
  own part, at its own resolution and DPI, with per-monitor pausing, and gets its position in the
  canvas (`canvas_rect`, `canvas_size`, `canvas_pos(uv)`, `canvas_uv(uv)` in the shader preamble),
  so wallpapers, scene layers and parallax continue across the edges; monitors that show the same
  wallpaper share its time and render on a common frame grid. All built-in wallpapers use it;
  without `"desktop"` they look as before. The stars of `aurora` and `nebula` lie on a grid of
  desktop pixels, so they also continue between monitors with different internal resolutions
  (`max_render_height`), and keep their density at very low render scales. The canvas uses virtual
  desktop coordinates in physical pixels, the desktop pixels of the RGB device layout (negative left
  of and above the primary monitor; see docs/wallpapers.md, "The desktop canvas", and
  `tessera_config::desktop_space`) and follows hot-plug and arrangement changes. The settings
  application has a selector on the Wallpaper tab and per monitor.
- RGB: devices can be placed on the desktop, in the coordinates of the monitors (`position`,
  `size`): beside and below the monitors and across several of them. Effects then cover the
  monitors and all devices, so they continue beyond the screens; with the wallpaper or the
  screen as the source, a device outside the monitors takes the colour of the nearest monitor
  edge, and a spanned wallpaper is sampled as a whole. LED positions are computed when the
  configuration or the monitors change, not per frame. Settings application: the **Device
  layout** tab of the RGB page shows the monitors and the devices with their LEDs (live colours
  from the running FX service), with dragging, resizing, rotating, snapping, zoom, exact values
  and undo; OpenRGB controllers and their zones are placed one by one. New IPC request
  `rgb-preview` of the FX service.
- RGB: HyperX microphones over USB HID (`backend = "hyperx-mic"`), without NGENUITY or OpenRGB:
  the QuadCast S (Kingston and HP ids, e.g. `03f0:028c`) and DuoCast with their upper and lower
  zone, the QuadCast 2 S with its 108 LEDs. Only the lighting collection of the microphone's LED
  controller is opened; the audio device is never touched, and nothing but lighting reports is
  sent (no gain, mute or saved settings). The colours are repeated as the microphone needs it
  (QuadCast S every 40 ms, QuadCast 2 S once a second); when Tessera stops, the microphone
  returns to its own lighting. `tesserac fx usb-devices` names the LED controller and the audio
  device, and the original QuadCast and the QuadCast 2 as not controllable. Not yet tried on a
  real microphone; docs/rgb.md lists what needs verification.
- RGB: Gigabyte mainboards with an RGB Fusion 2 USB controller (ITE `048d:8297`, `5702`, `5711`,
  `8950`) are driven directly (`backend = "gigabyte-fusion2"`), one device per zone so each can
  be placed on the canvas: the addressable D_LED headers LED by LED and the board's fixed zones
  and 12 V headers with one colour each. The zones of known boards (X570, Z390, B450 and TRX40
  boards with the 8297) are read from the board's name; other boards get the controller's
  generic layout. Only lighting commands are sent, at most 30 updates per second and only when
  colours change; on exit the D_LED headers return to their own effect and the fixed zones go
  dark. `tesserac fx usb-devices` names the controller and its chip. Tested against simulated
  controllers only; boards with the older SMBus controller stay with OpenRGB.
- Settings application: **Start Tessera when I sign in** on the Daemon page (the per user
  login entry of `tesserac autostart`, no administrator rights needed). It acts at once, shows
  the entry, and offers **Fix** when the entry starts another `tessera.exe` (an old install
  location) or another configuration file. `tesserac autostart enable` accepts `--config` like
  `enable-autostart`. Entries are compared as Windows runs them: environment variables
  (`%LOCALAPPDATA%`) are replaced, in `REG_SZ` values too (observed, not verified at a sign-in),
  and the long UNC form
  `\\?\UNC\server\share\…` is the same path as `\\server\share\…`. A path that contains the name
  of a defined variable between `%` signs is refused, because Windows would start another file.
  When a scheduled task starts Tessera elevated at sign-in ("Running elevated"), the switch
  advises staying off, and `tesserac autostart enable` and `status` (while the entry exists)
  point it out (the Task Scheduler is only read). Tasks that cannot be read are named as well
  instead of only being logged, as far as the Task Scheduler lists them. `tesserac autostart
  status` also says when the entry starts another `tessera.exe` (an old install location), like
  the switch.
- Desktop icons: a configurable opacity (10–100 %), the commands `toggle-desktop-icons`,
  `show-desktop-icons` and `hide-desktop-icons` (hotkeys; Windows' own "Show desktop icons"
  setting is not changed) and auto-hide after a delay without activity over the desktop (the
  mouse over the visible desktop, the desktop getting the focus, keys, clicks or the wheel on
  the focused desktop with the mouse on it; not Tessera's hotkeys, also not the modifier key
  held before a hotkey's key, nor a modifier key pressed on the desktop before you went
  elsewhere, such as the Win key that opens the Start menu), with short fades. The
  icons stay while the mouse moves over the desktop, also with the smallest delay of one
  second. The opacity has not been tried on Windows yet; `opacity = 100` avoids it. Tessera
  changes only Explorer's icon view, from its own process; if the opacity is not possible on a
  system, the icons are only shown and hidden. A stop, the crash recovery (next start, or
  `tesserac stop` while Tessera does not run) and Explorer restarts are handled; a status query
  while Explorer starts again (also before Tessera hears of it) or while a busy Explorer has not
  hidden the icons yet keeps hidden icons hidden. `tesserac desktop-icons` shows the
  status; the settings application has a *Desktop icons* tab on the Wallpaper page with a
  status line that follows the running Tessera.
- komorebi's community application rules (`applications.json` of
  LGUG2Z/komorebi-application-specific-configuration) are downloaded regularly in the
  background and applied below the configured rules, which always win. Conditional requests,
  a cache of the last good version, `exclude`, `tesserac rules community` / `tesserac rules
  update`, and a section on the settings application's *App rules* page.
- The file is converted and compiled on a background thread within limits (rules, conditions,
  regular expressions and their compiled size, see `[community_rules]` in
  docs/configuration.md); a file that exceeds them is rejected and the last good version stays.
- All five programs carry a Windows version resource and the Tessera icon: product *Tessera*,
  manufacturer *Tessera contributors*, a description, the copyright, the product version (e.g.
  `0.2.0-rc.1`) and a numeric file version equal to the MSI version (`0.2.0.<build>`), for
  Explorer (*Properties → Details*), software inventories and AppLocker/WDAC file rules.
- Upgrading with the MSI while Tessera runs: the settings application now closes when Windows
  Installer asks it to (through the Restart Manager) and is opened again after the
  installation, unless it has unsaved changes: then it stays open, says so, and the installer
  lists it as a program in use. It stays open until you close it, also when you save within a
  few seconds of the installer's request. Like the window manager, it registers with the
  Restart Manager for this.
- docs/releasing.md: branches, making a release, and what signing the release with a signing
  service (the keys of public code signing certificates cannot be exported any more) would
  take.
- Releases of the public repository carry a build provenance attestation for the zip and the
  MSI (`gh attestation verify <file> --repo axelcypher/windowmanager` with `--signer-workflow`
  for the release workflow and `--source-ref` for the tag, see docs/installation.md, "Verifying
  a download"). While the repository is private there is none; the release does not
  depend on it.
- docs/installation.md describes a forced shutdown by an installer (`MSIRMSHUTDOWN=1` ends the
  settings application after about 30 s even with unsaved changes) and another program's
  installer closing only the bar or the wallpaper/RGB service (the window manager does not
  start them again by itself).
- IPC: the environment variable `TESSERA_IPC_NAMESPACE` moves the pipes of a process (and of the
  processes it starts) into a namespace of their own (docs/ipc.md). Without it the pipe names are
  unchanged. The test suites use a random namespace, so `cargo test` no longer talks to a Tessera
  that runs on the same machine. The variable works in installed builds as well; messages that
  Tessera is not running (`tesserac`, the settings, the bar's log) then name the namespace.

### Changed

- **Configuration:** Lengths (a rule's `geometry`, `[scratchpad] width` and `height`) written as `"NNpx"` mean the
  same pixels as a bare number, but are now kept in that spelling and count as explicitly meant:
  `tesserac check` does not suggest percent for them.
- **Configuration:** Wallpaper and effect packages: parameter ids must not start with `tessera_` (the prefix of the
  new shader inputs `tessera_canvas_rect`, `tessera_canvas_size`, `tessera_canvas_pos`,
  `tessera_canvas_uv`). Ids such as `canvas_size` stay allowed.
- **Configuration:** The configuration schema (`tesserac schema`, `schema/tessera.schema.json`) declares the
  ranges that the validation checks, for example of `rgb.brightness`, `gamma` and `rotation` of
  `[[rgb.devices]]`, `bar.height` or `layout.container_padding`, so editors with schema support
  flag such values like `tesserac check`. Files are read as before.
- **Configuration:** `tesserac check` warns about every key of `[[rgb.devices]]` that the device's backend does not
  read, e.g. `token` of a Corsair cooler or `led_count` of an OpenRGB device (before, only `host`,
  `port` and `led_count` of USB devices and `layout_file`).
- **Configuration:** `tesserac check` warns about every option of `[bar.widgets.<name>]` that the widget's type does
  not read, e.g. `interval_ms` of a clock or `path` of a cpu widget (before, only `menu`).
  docs/bar.md lists the options of each type.
- **Configuration:** New keys of `[stackbar]`: `corner_radius` (6), `gap` (4) and `show_icons` (`true`). The default
  colours and font size changed to match the settings app (dark palette: tabs `#1c1c20cc` with
  text `#f2f2f5`, the focused tab `#6a4bf0` with white text, 10 pt text instead of 12 pt).
  Colours that a configuration file sets stay as they are; their alpha channel now counts.
  What looks different with an existing file: the band beside the tabs and the gaps between
  them are transparent (before, the whole bar was filled with `unfocused_background`), titles
  are left aligned instead of centred, and only the stack with the focus shows its visible tab
  in `focused_background`; the visible tab of every other stack has the colours of the other
  tabs with a line in `focused_background` along its lower edge. `gap = 0`,
  `corner_radius = 0` and `show_icons = false` come close to the former look.
- Settings application: lengths (a rule's `geometry`, the scratchpad size) are a number with a
  unit choice **px** / **%** next to it instead of one text field; switching the unit keeps the
  number and changes how it is written (`99` → `"99%"`, a switch to px writes `"99px"`). The
  number is kept as written (`"33.3%"` stays 33.3; a fraction rounded on the way through pixels
  is shown and comes back when switching back to %), and only valid lengths are written (no
  `inf`, `NaN`, exponents or pixels beyond the range). `tesserac check` and the settings warn
  about a rule geometry so small that percent was probably meant (every value a bare number of
  at most 100 and the window under 150 × 150 pixels, such as `width = 99, height = 99`); pixels
  written with their unit (`"100px"`) are meant so and do not warn.
- Settings application: the look of Scry's settings, but more compact (see
  [docs/settings.md](docs/settings.md#look)): Scry's colours and accent `#7c5cff` in the light and
  the dark theme (some shades adjusted to keep 4.5:1), Segoe UI Variable Text with Segoe UI
  Semibold titles and Cascadia Mono, read from the Windows font folder (egui's fonts without
  them), corner radii of 8 and 12 px, 26 px fields and 32 px rows, a sidebar with the open page
  in the accent colour and the number of problems as a pill, lists as cards, nested tables as
  groups, a line between field rows and help lines below the field. True/false settings are
  check boxes in the accent colour, combo boxes have an arrow, **Save** is in the accent colour,
  and **Save** and **Discard changes** appear only while there is something to save (Ctrl+S,
  Undo and the questions before closing work as before). A choice that is not set shows
  *Default (x)* with the value Tessera uses; **Back to list** leaves **Other value…**.
- Settings application: every list of monitors (the bar, its overrides, a wallpaper widget, also
  on **All settings**) is one editor with one reading of typed entries (before: three editors,
  and `Primary` was a name for the bar but the primary monitor for a widget). Entries of a
  wallpaper schedule show `interval_minutes` and `shuffle` only for a playlist of two or more
  wallpapers. Labels are looked up in an index: 0.6 µs instead of 9.6 µs per label in the release
  build, a frame with 40 open RGB devices takes 12 ms instead of 32 ms.
- Settings application: every value with a fixed set of values is a choice, also on **All
  settings** and in lists: the choices of the schema (for example `[wallpaper] span`, a font
  weight by name, the direction of an audio trace) and values Tessera knows: the installed
  wallpaper and effect packages and the scenes, the monitors (by index and by the names of the
  `[[monitors]]` entries), the workspaces, the stack groups of the rules, the bar widgets, the
  fonts that come with Windows, the community entries to exclude, the OpenRGB controllers, the
  zones of a Gigabyte Fusion 2 board, and the applications of the open windows for application
  specific hotkeys. Where other values are allowed, **Other value…**
  shows a text field; a value that is not listed is shown and kept. Without the data (Tessera or
  the FX service not running) such a field is a text field with a hint (ⓘ).
- Settings application: an RGB device shows only the fields of its backend (a Corsair cooler no
  longer shows *Razer device*, *Token* or *Host*), of its LED layout (*Columns* for a matrix) and
  of its placement. Such keys that are set anyway are listed below as *Set, but not used* with
  the reason and **Remove**.
- Settings application: numbers have the ranges of the validation (sliders and fields stop at
  them), and labels spell abbreviations as such (*LED count*, *URL*).
- Settings application, RGB page: the `match` of a QMK, Roccat, Corsair Hydro, HyperX or
  Gigabyte Fusion 2 device offers the devices of its backend recognised on this PC (`vid:pid`
  with the model, the list of `tesserac fx usb-devices`, read again when the RGB page is
  opened). The listing sends no report and nothing reaches the lights, but it asks every HID
  device for its manufacturer and product name (its USB string descriptors), which wakes a
  device that sleeps. The Lighting tab
  asks the FX service once for the OpenRGB controllers when a device uses OpenRGB.
- Settings application, RGB page: the inspector of the Device layout shows the fields of the
  device's backend and no others, like the Lighting tab, with the same choices (the zone of a
  Fusion 2 board, also before one is set; the controller or USB device; the LED count only for
  an LED strip header), keys of other backends as *Set, but not used*, and the fields also for
  devices that are not placed yet. **New device** on the Lighting tab asks for the backend first
  and names the device after it. The effect and its parameters are shown only with the source
  *effect*. The QMK layout file has **Browse…**; the device fields have labels in everyday words
  (*Device to drive*, *Mirror left ↔ right*, *White balance*).
- Settings application, Wallpaper page: the parameters with a declared range are sliders, also
  on **All settings** (parameter values used to be inline TOML there); the monitor of a
  per-monitor wallpaper is chosen from the connected monitors and **Add monitor assignment**
  takes the first one without an assignment; the render height and the times of a schedule are
  choices; a scene layer's image has **Browse…**; the monitors of a widget come from the
  `[[monitors]]` names and the connected monitors (also from the FX service), never three
  made-up ones; *Dot after silence* is only shown with a dot. The sliders of scene layers and
  widgets cover the whole allowed range (a layer up to 10 times the screen, a line up to 20 px,
  speed and sizes on a logarithmic scale).
- Settings application, *Bar* page: a widget shows only the options of its type (a clock no
  longer shows *Path*, *Command* or *Menu*); options that are set anyway are listed as *Set, but
  not used*. The mouse actions offer the built-in behaviour, *nothing*, the bar actions that do
  something on the widget's type, or commands (checked, with the command list). **New widget**
  takes a type (a second clock `clock2` of type `clock`); the widget's **⋯** menu removes its
  options. The monitors of the bar are *all*, *primary* or a list with a check box per known
  monitor and the other entries (model names, `"primary"`) with ✖ and **➕ Add**. A new section
  *Per monitor* edits `[[bar.overrides]]` with the same monitor choice. The `path` of a disk
  widget offers the drives of the PC, a new entry of `icons` the layouts or workspaces.
- Settings application, *App rules*: ▾ next to the executable and the class of a condition
  offers those of the open windows; several conditions on one property are edited as rows of
  their own (TOML only for deeper nesting); the stack group is a choice of the groups in use;
  a rule's `options` offer only the options not chosen yet; the options of a rule have labels in
  everyday words.
- Settings application, *Hotkeys*: ▾ next to a new application entry offers the executables of
  the open windows; **New mode** adds a mode only with a name and a valid key combination
  (typed or recorded); the mode's **⋯** menu removes it.
- Settings application, *Monitors & workspaces*: an entry says which connected monitor it is for
  (*Now: …*); the layout of a workspace is the generic choice (also the custom layouts), the
  paddings use the ranges of the schema. *Daemon*: the process settings in groups (logs,
  session, tray and notifications, companion programs). The import dialog has **Browse…** next
  to each file. Borders, the bar's appearance, the daemon and the monitors have labels and help
  lines in everyday words; the name field of a new layout, mode or widget says what it names.
- Window manager: with `general.new_window = "append"`, a new window on a workspace without
  tiling gets a tile of its own instead of joining the focused stack. Such a workspace draws no
  stackbars, so the window behind it was out of reach.
- **IPC, for scripts:** the `wallpaper-changed` notification of the FX service writes `span` like
  the file: `false`, `true`, or now the string `"desktop"`. A subscriber that expects a boolean
  must accept the string (docs/ipc.md).
- **Own shader packages:** the new canvas inputs are declared with the prefix `tessera_`
  (`tessera_canvas_rect`, `tessera_canvas_size`, `tessera_canvas_pos`, `tessera_canvas_uv`);
  `canvas_rect`, `canvas_size`, `canvas_pos` and `canvas_uv` are `#define`s for them. A shader
  that declares one of the short names itself (a helper `float2 canvas_uv(float2)`, a global
  `canvas_size`, a parameter id) does not get that `#define` and compiles as before; only a
  declaration in a list after a comma (`float2 a, canvas_size;`) is not recognised. Compiled
  shaders are cached anew once.
- **Behaviour of existing configurations:** `action = "float"` decides *how* a window is
  managed, not *whether* (like komorebi's `floating_applications`): popups, menus, tool and
  no-activate windows of an application with a float rule stay unmanaged, as without the rule,
  also when the rule sets a `geometry`, `monitor` or `workspace`. To float a window the
  heuristics leave alone (a picture-in-picture window that is a popup, for example), use
  `action = "manage"` with a `geometry` or `sticky = true`; `manage` alone tiles it as before.
  Whether a window is managed in any case follows from all matching rules: a `manage` rule,
  also one of the community rules, in whatever order, keeps a window managed that another
  rule makes float or places (`float`, `geometry`, `sticky`); it then floats. The
  picture-in-picture example in docs/configuration.md now works with Chrome, Edge and Firefox
  (Chromium's title "Picture in picture", and Firefox's class, which the community rules
  ignore).
- **Behaviour of existing configurations:** `action = "tile"` no longer forces management. Like
  `float`, it decides *how* a window that the heuristics manage is managed (tiled, also a dialog
  they would float); only `action = "manage"` and the `manage` command take windows the
  heuristics ignore: tool windows, popups, windows without a title, owned windows (such as the
  file dialogs of an application that an `exe`-wide `tile` used to tile), windows with
  `WS_EX_NOACTIVATE`, and layered windows (`WS_EX_LAYERED`, such as an Electron window with
  `transparent: true`) without the option `layered`. A rule that relied on `tile` for such a
  window needs `action = "manage"` (for a layered window, the option `layered` is enough).
  Windows that let clicks through (`WS_EX_TRANSPARENT`), drag images (class `SysDragImage`) and
  windows smaller than 8 pixels are never managed, also not by `manage`; the `manage` command
  says so.
- **Behaviour of existing configurations:** a configured rule that only places an application
  (`workspace`, `monitor`, `slot`, `follow`) or sets another property of managed windows
  (`sticky`, `border`, `transparency`, `titlebar`, the options `layered` and `slow-start`) now
  wins over a community `ignore` of that application: the window is managed and placed as
  before. Without this, rules such as `exe = "Zoom.exe"`, `workspace = "chat"` would stop
  working, because the community file ignores Zoom (and e.g. paint.net, Dropbox, the Snipping
  Tool). The community rules that your rules override are listed by `tesserac rules community`
  and on the *App rules* page.
- A community `ignore` gives way only to a rule of yours that looks at every property it looks
  at (`exe`, `class`, `title`, `path`; a `path` condition also counts for `exe`). The community's
  `ignore`s for some windows of an application (the dialogs of the JetBrains IDEs, Photoshop's
  dialog boxes, plug-in and picture-in-picture windows) therefore stay in force when you place
  or manage the whole application by `exe`; these windows are not tiled. A rule of yours for
  those windows (e.g. with `class = "SunAwtDialog"`) or `exclude` still overrides them, and a
  rule of yours without `exe` or `path` does not override a community `ignore` of an
  application.
- For `exe` and `path` only a condition that names the application counts: a negated one
  (`exe != "x.exe"`) or one that every program satisfies (`regex = ".*"`, `ends_with = ".exe"`,
  `path contains "\"`) does not, and neither does a catch-all condition on the class or title.
  A broad style rule such as "no title bars except for one program" no longer lifts the
  community's `ignore`s of whole applications. A `path` condition that only names a place
  (`Program Files (x86)`, `AppData\Roaming`, `AppData\Local\Programs`, `WindowsApps`,
  `C:\Windows`, the root of a drive such as `D:\`, a network share, a folder of a user profile
  such as `C:\Users\me\AppData\Roaming\` whatever the user name) does not name an application
  either. A negated condition on the class or title (`class != "Shell_TrayWnd"`,
  `title != ""`) counts only in a rule that also names the application (`exe = "idea64.exe"`,
  `class != "SunAwtFrame"`); a negated title also next to a condition that narrows the class
  down (an exact copy of Ableton Live's `ignore`: its window class and a title without
  "Ableton"). As a style rule for all windows it lifted 54 (class) or 18 (title) of the 168
  community `ignore`s, now none, and a narrowed title does not make a negated class count
  (`title contains " - "` with `class != "Chrome_WidgetWin_1"` lifts no more of them than
  without the exception).
- Whether a community `ignore` is lifted no longer depends on the order of your rules: once one
  of them covers it, the actions of all your matching rules apply, also those of rules before
  it.
- `[community_rules] exclude` takes an application out of all community rules: no community rule
  applies to the windows of an excluded executable or of the executables an excluded entry names,
  also no class rule that other entries share (`exclude = ["IntelliJ IDEA"]` now also leaves the
  IDE's dialogs alone, although eight other JetBrains entries ignore `SunAwtDialog` too). A
  shared host process is the exception: excluding an entry that names an executable other
  entries name too, or a host such as `ApplicationFrameHost.exe`, `javaw.exe` or
  `msedgewebview2.exe`, leaves out only that entry's rules (`exclude = ["MaxxAudioPro"]` no
  longer takes every Store app, such as the calculator, out of the community rules). Naming the
  executable itself (`exclude = ["ApplicationFrameHost.exe"]`) still exempts it.
- `tesserac rules community` and the *App rules* page also list the community `ignore`s that
  still keep some windows of a rule of yours ignored, with the condition your rule lacks
  (`uncovered` in the IPC status); the rule editor shows them for its rule. When a window
  appears that such an `ignore` keeps ignored although a rule of yours wants it managed (also
  one the status cannot foresee, such as Unity's `UnityWndClass`), the log says so once.
- The list of overridden community rules is decided with all community rules (a rule of yours
  for Firefox's picture-in-picture window is no longer listed while the class `ignore` of
  Firefox's dialogs keeps the window ignored), takes rules of yours with regular expressions
  into account, and is computed about twenty times faster (a migrated community file as your
  rules: from about 300 ms to about 15 ms).
- Release channel `main`: CI runs on pushes to `main` and `dev` and runs every job for every
  pull request, also for one from a branch of this repository such as `dev` → `main` (those
  jobs were skipped and counted as passed). Dependabot's update pull requests go to `dev`. The
  release workflow publishes only a tag on a commit of `main`.
- When an installer closes the window manager (an MSI upgrade), it no longer blocks its window
  procedure for up to four seconds while the windows are restored (that is only needed at the
  end of the session, when Windows terminates the process right afterwards); it stops the
  regular way, as with `tesserac stop`, while the installer waits for the process to exit.

### Fixed

- A changed `[[rules]]` section now applies to windows that are already open: a visible window
  the old rules or the heuristics left alone (e.g. a layered window that gets
  `options = ["layered"]`) is managed at once, not only after it is shown again. Windows you
  unmanaged stay unmanaged.
- With minimize-hiding, a window Tessera had minimized and its application had hidden since
  could stay "hidden" for Tessera after its application showed it again (two windows of a
  stack visible at once): Tessera expected the restore of a show it did not send, or the
  minimize of a window that was minimized already, and took the application's restore for it.
- `tesserac rules community` and the *App rules* page no longer list a community `manage` as
  overridden by a `tile` or `float` of yours: the `manage` still takes the windows.
- A maximized window that Tessera was hiding and about to unmaximize could be restored right
  after you minimized it with the `minimize` command: Tessera ended the maximization with a
  restore that ran after your minimize. The window now stays minimized; its maximization ends
  while it is minimized, or at the latest when you restore it.
- Dragging a tab in VS Code (or another Electron or Chromium application) made its stack
  flicker under a rule such as `exe = "Code.exe"`, `action = "tile"`, `stack = "Code"`: the rule
  forced management, so the window that shows the dragged tab was tiled into the stack and taken
  out again many times per second. It is no longer managed (see the change of `tile` above). A
  window that goes away within 1.5 seconds after Tessera started managing it also gives the
  front of its stack and the focus of its workspace back (also to a floating window), so a
  short-lived helper window no longer changes which window a stack shows.
- Settings application: a damaged Windows font file (Segoe UI, Segoe UI Semibold or Cascadia
  Mono) no longer stops the window at every start; the file is checked with the parser egui
  reads it with and tried on a separate drawing context, and the built-in fonts are used
  instead.
- Settings application: help lines below fields no longer wrap into the narrow field column
  (rows of 66–81 px on *General*); they stay on one line (a longer one ends in "…" with the full
  text as its tooltip), so a row with help is at most 48 px high.
- Settings application: **Save**, the navigation entries, buttons and combo boxes show the
  keyboard focus as a 2 px outline in the accent colour; the radio buttons of the monitor lists
  and the *Start with Windows* check box are drawn like the other check boxes (in the accent
  colour, the empty edge with 3:1 contrast); a page with errors in the navigation has normal
  text under the pointer (4.3:1 before in the light theme); an unset render height shows
  *Default (1080 px)* instead of *Default (1080 px (default))*; the spaces of the pages are
  defined in one place with the other sizes.
- Window manager, after a restart: with `window_hiding = "minimize"`, a window that Tessera kept
  minimized and that its application then hid (closed to the tray) was taken over as one Tessera
  had hidden; showing its workspace left a gap where the invisible window was. It is now let go
  when it would come into view, as before the restart. A window Tessera minimized shortly before
  it was moved to another virtual desktop is no longer taken for one you minimized (and stays
  managed after a restart).
- Window manager, maximized windows: `manage` of a window you had maximized yourself put it into
  a tile while it stayed maximized (Tessera did not know it was maximized); it now keeps its
  maximization. A maximized window behind another one in a stack that went to another virtual
  desktop and back, or that came to the front when the window in front was closed to the tray,
  stayed maximized at the size of its tile when it was shown (`unstack`, for example); it now
  keeps its maximization there too. A window maximized with `toggle-maximize` no longer stays
  maximized in a tile when you maximize another window of the workspace right after.
- Window manager: a reload of the configuration after more than 2.5 seconds without any window
  event took Tessera's own show and hide notifications for the windows' own, and a rule with
  `enforce = "always"` could move a window out of its stack.
- Windows of a workspace without tiling, floating windows and the scratchpad: a late
  notification of a move Tessera itself had asked for a moment before could make Tessera forget
  where it was putting the window, so that a window minimized at that moment came back at its
  old place. A move of your own (`Win+Arrow`) is still noticed.
- With `window_hiding = "minimize"`, a minimized, maximized window that Tessera shows again is
  restored after its maximization was ended (only if its application is busy at that moment it
  appears maximized for a moment); the end of the maximization can no longer minimize a window
  that was shown at the same time, and a show is never left behind when Tessera stops while an
  application does not respond.
- Window rules: an `exe`-wide `action = "float"` rule took the popups of the application as
  well (Chrome's download bubble, menus, notifications) and moved them to the rule's
  `geometry`, monitor and workspace; the download bubble ended up squeezed into a corner. Such
  windows now stay unmanaged and untouched (see Changed).
- Window manager: a window you maximized right after Tessera had ended its maximization (within
  0.4 seconds) could be moved into a tile while it was maximized when the workspace was
  rearranged at that moment.
- Window rules: an `enforce = "always"` rule that moved the window you were working in to a
  workspace out of view left the focus to Windows; it now stays on your workspace, as with
  `send-to-workspace`.
- Settings application: an RGB device without `rotation` showed −360° (the lower end of the new
  range) on the Lighting tab and on **All settings**; dragging it wrote −359.5. A number that is
  not set now shows the value Tessera uses for it (checked for every list of the schema).
- Settings application: a Gigabyte Fusion 2 zone in another valid spelling (`d_led1`) was shown
  as "not in the list"; it is now the zone it is, and the file keeps its spelling.
- Settings application: switching the monitors of the bar to *all* or *primary* dropped the list
  (only Undo brought it back); it now comes back with *these:*.
- Settings application: weak text (hints, ⓘ, "not set", placeholders), links and the colours of
  errors and warnings had too little contrast (down to 2.4:1 in the light theme); every text
  colour now has at least 4.5:1 in both themes, disabled fields 3:1 (tested), and the colours are
  set in one place. Combo boxes, text fields, number fields, sliders and buttons have the same
  height.
- Migration (yasb and komorebi-bar): `update_interval` and `data_refresh_interval` were written
  as `interval_ms` also for widgets without an interval (the clock, the volume), which
  `tesserac check` then warned about; they are now left out and reported.
- Settings application: a hint about USB devices contained a block of spaces.
- Settings application: a number outside its range (for example `port = 70000` of an RGB
  device) was set to the nearest allowed value as soon as its page was shown, which changed the
  file without an edit. It now stays as it is until it is edited; the problems list reports it.
- Settings application: the same for the sliders and number fields of the Wallpaper and RGB
  pages: a package parameter outside its declared range, a scene layer's size, position, depth or
  opacity, the parallax strength and smoothing, a widget's position, direction, speed,
  thickness, dot size and timeout, and a device's position, size and rotation in the device
  layout. Showing them rewrote the file, also allowed values beyond a slider's end (a layer of
  size 5 became 3, a widget's thickness of 15 became 10).
- Settings application, *Bar* page: switching a monitor of the list `bar.monitors` dropped every
  entry that was not an index (monitor names, `"primary"`); without Tessera the page offered three
  made-up monitors. The other entries are kept now, and only known monitors are offered.
- Settings application, *App rules*: *Create a rule from an open window* offered the monitors
  0–2 when Tessera reported none; it now offers the monitors and workspaces Tessera and the
  configuration know.
- Settings application, *Hotkeys*: **Add mode** wrote a mode with `enter = ""`, an error right
  away.
- Upgrading with the MSI while the settings application is open: a key combination typed into
  a field that still had the focus, or a complete new binding that was not added yet, was
  dropped when the installer closed the window, and a change made while the installer asked
  could be lost as well. They now keep the window open like other unsaved changes; the window
  checks again with its current state right before it closes, the same way as when you close
  it. A `--config` path too long to register for the restart after the installation is logged
  instead of being skipped silently.
- Building from source on a network share or a mapped network drive failed (`rc.exe`: file not
  found, the icon path had become relative), and on ARM64 Windows with only the x64 tools of
  the Windows SDK `rc.exe` was not found.
- Audio trace widget: off-beat hi-hats no longer pulse at 100 to 110 BPM or after a tempo
  change (but for at most one pulse in its first two seconds), and in trap sixteenth hi-hats no
  longer pulse right before the 808 (a triplet roll right before the downbeat still does at
  about 130 BPM). A kick drum on the "and" that counts only for being stronger no
  longer sets the beat period, and an onset without a bass part counts as on the beat grid only
  within 75 ms of it (60 ms would also catch the triplet roll and halve the few extra pulses of
  trap played with loose timing, but miss kicks played loosely at slow tempos; 75 ms keeps the
  kicks). Measured with synthetic tracks: pop at 100 and 108 BPM 2.8 and 1.1 extra
  pulses per 10 s before, none now; trap with sixteenth hi-hats 1.7 extra pulses and as many
  double pulses per 10 s before, none now. Below about 100 BPM an off-beat hi-hat still pulses
  now and then (in pop at 70–95 BPM about 2 to 9 weak beats in 10 s, depending on the track, of
  which the default `sensitivity` draws about 1 to 4). docs/wallpapers.md lists this, and it
  and the settings application suggest `mode = "level"` for trap and trance with an off-beat
  bass.
- Audio trace widget: on a very coarsely sampled line (the lowest `speed`, a rotated 32:9
  monitor, the dot outside it) four or more beats a second could fill the line's point budget
  with the extra points at the corners of the pulses and cut the line off on the monitor. The
  corner points are now limited; the spikes keep their full height.
- RGB with OpenRGB for some devices and native drivers for others (RAM and graphics card through
  OpenRGB, microphone and mainboard natively): `auto_add` no longer adds OpenRGB's controller of
  a device that a native backend (`qmk`, `roccat`, `corsair-hydro`, `hyperx-mic`,
  `gigabyte-fusion2`) drives, recognised by the USB ids in the controller's location (OpenRGB on
  the same PC only). Such a controller is listed as `disabled` with a warning, also in the log:
  OpenRGB still talks to the device. docs/rgb.md explains how to turn off its detection in
  OpenRGB, and that SignalRGB has to be closed or told to leave these devices alone.
- RGB, waking from standby: the USB devices (QMK, Roccat, Corsair, HyperX, Gigabyte Fusion 2) are
  opened and set up anew and get the last frame again, also with a still picture. A Gigabyte
  Fusion 2 controller, which resets on wake (and when OpenRGB starts), showed its own effect on
  the D_LED headers and, with a still picture, on the fixed zones until `tessera-fx` restarted;
  it now also gets everything sent again every two seconds while frames come.
- RGB, Gigabyte Fusion 2: before a suspend, "off" was confirmed up to 33 ms before the black was
  sent. The 5702 controller takes at most 256 LEDs per D_LED header (was 1024), as OpenRGB
  limits IT57xx chips.
- RGB, Corsair coolers (Hydro Platinum and CoolIT): a colour whose request got no answer counted
  as shown, so with a still picture the cooler kept the old colour. It is sent again now.
- RGB, USB devices: two configured devices of the same name (or one whose `match` changed while
  running) could drive one device at the same time. A USB device is now driven by one session at
  a time, told apart by its device path; a replacement waits for its predecessor. The
  configuration warns about RGB devices of the same name.
- Device layout: the list "Found by OpenRGB" offered configured OpenRGB devices again when their
  name did not contain their `match` (as in the examples of docs/rgb.md), and the second of two
  identical controllers ("… #2") became a device without a controller. It now lists only the
  controllers the FX service added automatically (`list-devices` and `rgb-preview` report their
  `controller`), never natively driven ones, and "… #2" matches the controller.
- RGB device layout (settings application): after monitors were rearranged in Windows, another
  monitor became the primary one or a monitor was plugged in or out while the settings were
  open, the canvas kept showing the old monitors. It now takes the monitors from every answer of
  the FX service (named like in the window manager), asks the window manager again when the tab
  is opened, on **Refresh** and when the arrangement changes, and fits the view to it.
- RGB device layout: a drag right after arrow-key moves of the same device is an undo step of
  its own (one Undo took back both), as are **Place**, the ⋯ menu entries and the rotation field.
  A drag across an automatic reload of the file no longer writes another device; it ends when the
  dragged device is no longer where it was.
- RGB: devices with canvas coordinates and a `rotation` are placed exactly as before desktop
  placement existed (they differed by rounding, at most 1.8 · 10⁻⁷ of the canvas).
- RGB effects with devices placed on the desktop: `aspect` is the aspect ratio of the area the
  effect is stretched over (the bounding box of monitors and devices) instead of 2, so round
  shapes stay round (over three monitors they were about 1.8 times as wide as high), and
  `canvas_size` is that area in desktop pixels. Configurations without `position` are unchanged.
- Upgrading with the MSI while Tessera runs: the wallpaper/RGB service did not exit when the
  installer asked it to close (it only stopped rendering, as at the end of a session, and kept
  running). It now stops the regular way: the RGB devices are released, the wallpaper is
  removed and the process exits.
- `THIRD-PARTY-NOTICES.html`: the anchors are unique (every MIT text had `id="MIT"`), and the
  overview links to the first text of each license.
- RGB with two identical OpenRGB controllers (two RAM sticks): placing "… #2" in the device
  layout first made a device that drove the *first* stick, and "… #2" stayed in the list, so the
  two sticks ended up with each other's colours. `match = "Name #2"` now binds exactly the
  second controller called "Name" in the server's order (devices with such a `match` are bound
  first, so the order in the file does not matter), the device layout writes it for "… #2", and
  the list then offers the other stick. Identical controllers added automatically are numbered
  by their place among all controllers of that name ("Name #2" stays "Name #2" when the first
  one is configured; before, it became "Name").
  Devices an earlier device layout wrote for "… #2" (`name = "Name #2"`, `match = "Name"`) still
  bind the first free stick; `tesserac check`, the settings and the log now warn about them and
  name the fix (`match = "Name #2"`, see docs/rgb.md); devices with a `zone` (one controller
  split by hand) are left alone. The FX service and the device layout
  share one rule for these numbers and for a blank `match` (it means the name, as for USB
  devices; the FX service took it for "any controller").
- RGB, Gigabyte Fusion 2: when Tessera exits, a fixed zone whose black report failed was switched
  all the same and kept Tessera's last colour (or, if no colour had reached it, showed whatever
  its effect register held). A failed black is now sent once more, and only the zones that took
  the black are switched.
- RGB, OpenRGB: while waiting for an answer the client read with a receive timeout. On Windows a
  socket is in an undefined state after such a read timed out, so now and then a later read
  failed ("os error 997") or data from the server never arrived: the connection was set up anew
  (a short flicker, Direct mode again), or a changed device list went unnoticed until the next
  connection. The client now always reads without blocking.
- RGB, waiting for an answer (OpenRGB, the HTTP devices, Corsair and CoolIT coolers, QMK
  keyboards, HyperX microphones): when the worker thread stood still past the time limit (a
  fully loaded PC), an answer that had already arrived counted as missing. OpenRGB then assumed
  protocol 0 for the whole connection, a cooler was asked for its status again. What has arrived
  is now always read before the time limit is judged.
- RGB, connecting to `localhost` (an OpenRGB server on this PC, the Razer Chroma SDK): Windows
  tries `::1` first, and a server that listens on IPv4 only refuses it only after about two
  seconds, so every connection (and every reconnect) took two seconds longer. The addresses of a
  name are now tried 250 ms apart while the earlier ones keep trying ("Happy Eyeballs"): such a
  connection takes about 250 ms; servers on IPv6 only are reached as before.
- RGB device layout: monitor aliases follow the monitor (by its id), not its place: after two
  monitors of the same size changed places, each showed the other's alias. The window manager is
  also asked again (at most every five seconds) while its monitors do not fit the FX service's.
  A change of the arrangement during a drag fits the view once the drag ends (it never did).
- RGB, OpenRGB next to native drivers: a QMK keyboard configured without a `vid:pid` `match` is
  recognised as well (by its QMK raw HID interface, or with a text `match` by its name), and a
  text `match` such as `"duocast"` no longer leaves out every HyperX microphone (or every model
  of the other backends) but only the devices whose manufacturer and product name contain it.
  For this the OpenRGB worker lists the HID interfaces of the USB ids OpenRGB names (only for a
  server on this PC with native devices configured; reading their names only). An OpenRGB server
  given by this PC's name or one of its own addresses (also `0:0:0:0:0:0:0:1`) counts as the
  same PC; nothing is resolved or sent for that. docs/rgb.md explains the rules.
- Settings application: while the *Desktop icons* tab was open it did not notice that Tessera
  stopped or crashed (the header kept "running" and **Start** stayed disabled): the tab's status
  request every two seconds postponed the four-second check each time. The check now keeps its
  pace, and a request that finds Tessera gone reports that at once.
- Window manager, maximized windows: a natively maximized window hidden behind another one in a
  stack (or on an inactive workspace) could end up maximized at the size of its tile after a
  restart or a reload of Tessera, when another window of the workspace was maximized meanwhile.
  A hidden maximized window that cannot keep its maximization now leaves it when it is shown.
  A floating window that opens maximized is no longer moved to its rule's `geometry`, and a
  maximized floating or sticky window that Tessera moves (for example to another monitor when its
  monitor is disconnected) leaves the maximized state first; tiled later, it no longer stays
  maximized at the wrong size.
- Window manager, virtual desktops: a window on another virtual desktop keeps its place (stack,
  position) across a restart of Tessera with `restore_session`, and when its monitor is
  disconnected and reconnected meanwhile, also if it comes back while the monitor is away. With
  `window_hiding = "minimize"`, a window kept minimized on another virtual desktop whose
  application hid and showed it there was released (no longer managed) when it came back.
- Configuration: a policy with `[policy] append = ["monitors"]` no longer lets the workspaces of
  the user's `[[monitors]]` override a locked `layout.default`, `layout.container_padding`,
  `layout.workspace_padding` or `general.default_workspaces`.
- Status bar: a machine policy that cannot be applied and is deployed while the bar runs is now
  enforced at once (the bar's hot reload applies what can be applied with the policy's locks,
  like the daemon and `tessera-fx`); before, the bar kept its configuration until a restart.
- IPC clients (`tesserac`, bar, settings): when the token of the process serving the pipe cannot
  be read, a pipe owned by the user is accepted only if its integrity label is at least medium.
  A sandboxed process of the same user that hid its token from the user could otherwise serve
  the pipe name.
- Documentation: the README no longer says that a policy users may not read always fails
  closed; docs/configuration.md explains that restricting the machine folder (instead of the
  file) makes Tessera ignore it.
- Window manager: a floating window that was moved with `Win+Arrow` or by its application jumped
  back to the place Tessera had last put it when it was restored from the taskbar. The same
  happened to a window of a workspace without tiling (`toggle-tiling`): it jumped back to its
  old tile, or to where Tessera had centred it after the workspace moved to another monitor.
- Window manager, maximized windows: a hidden maximized window that had to leave the maximized
  state while it was hidden (its monitor was disconnected, its stack was moved, Tessera was
  restarted) stayed maximized at the size of its tile when it came back without Tessera:
  restored from the taskbar with `window_hiding = "minimize"`, or shown by its application. It
  now leaves the maximized state then too. With `window_hiding = "minimize"` such a window
  returns in its normal state when Tessera shows it or you restore it (its placement is changed
  while it is still minimized); before, the restore could come before the change that ends the
  maximization and leave the window maximized.
- Window manager: a window Tessera had hidden with `SW_HIDE` and that the user minimized (after
  its application showed it) was taken for one Tessera minimized once `window_hiding` was
  switched to `"minimize"` at runtime, and stayed on its workspace.
- Hotkeys: when a one-shot mode ended with a key that is passed through to the application, a
  binding of the same combination in the normal bindings was registered again at once and could
  catch the passed key itself; it is now registered when the pass-through ends.
- Status bar, brightness: after quick wheel steps or slider moves the widget and the slider no
  longer jump back to an older level (the level set first was read back before the newer ones
  were set, or while a newer one was being requested).
- Status bar, weather: a refresh shortly after a forecast (unlocking, waking the display, the
  `refresh` action) no longer causes an extra request five minutes later.
- `tesserac check`: the check of a bar that does not reserve space also looks at
  `[[bar.overrides]]` (an override that moves the bar to the other edge, makes it taller or gives
  it a margin), and warns when `layout.scale_with_dpi = false` makes the work area offsets
  physical pixels that do not cover the bar on scaled monitors. It checks the monitor of each
  `[[monitors]]` entry by itself: one monitor with enough offset no longer hides the warning for
  the others. docs/configuration.md gives the units of the offsets; docs/bar.md no longer says
  that the bar runs elevated with the daemon.
- Migration from komorebi-bar: a floating bar a few pixels above the bottom edge of a 1080p or
  1440p monitor became a top bar. One whose start is exactly a common monitor height (a 24 px
  bar at y = 1050) still does, as it looks like a bar at the top of a lower monitor; the report
  says so (docs/migration.md).
