# Stream Deck plugin

The Stream Deck plugin puts Tessera's [homelab status tiles](wallpapers.md#widgets-homelab-status-tiles)
on the keys of an Elgato Stream Deck: one tile per key, with the same figures, colours and
texts as on the wallpaper. A short press opens the system in the browser, a long press asks it
again at once.

The plugin is a program of its own (`tessera-streamdeck.exe`), started by the Stream Deck
application. It reads the tiles from Tessera's configuration and asks the systems itself, with
the same credentials as Tessera; Tessera itself does not have to run.

## Installation

You need the Stream Deck application 6.5 or newer on Windows 10 or 11, and a Stream Deck with
keys (Stream Deck, MK.2, XL, Mini, Neo, +, or the mobile app).

1. Take `Tessera-StreamDeck-<version>-windows-x64.streamDeckPlugin` from the release (the test
   builds have the build number in the name: `Tessera-StreamDeck-0.6.0.712-windows-x64.streamDeckPlugin`).
2. Double-click it. The Stream Deck application asks whether to install the plugin; it then
   shows the category **Tessera** with the action **Homelab-Kachel**.

An update is installed the same way: the application replaces the older version. To remove the
plugin, right-click it in the application's list of plugins (*Preferences › Plugins*) and
choose *Uninstall*.

The package is a zip archive of the folder `io.github.axelcypher.tessera.sdPlugin` with the
executable, the manifest, the images, the settings page, `LICENSE` and
`THIRD-PARTY-NOTICES.html`; CI builds it from
[`crates/streamdeck/plugin`](../crates/streamdeck/plugin) with the version of the release
(`docs/releasing.md`).

## Putting a tile on a key

1. Drag **Homelab-Kachel** from the category **Tessera** onto a key.
2. Choose the tile in the settings below the keys:

| setting | meaning |
|---|---|
| **Tile** | the status tile, by the name it shows (`name`, or the kind's default name such as *Gatus*). The list holds every status tile of `tessera.toml` |
| **Column** | which column of the tile the key shows: *1* or *2*. A tile with one column shows it in both cases (a Glances host with its disks in the second column, Kubernetes with Longhorn) |
| **Own link** | an address the short press opens instead of the tile's own (optional; `https://…` or `http://…`) |

The settings belong to the key and are stored by the Stream Deck application (in its profiles);
the plugin keeps no files of its own except its log and its [app list](#credentials).

## Which tiles are offered

Every widget of `[[wallpaper.widgets]]` whose `kind` is a status tile (`kubernetes`, `glances`,
`crontab-ui`, `backup-ui`, `gatus`, `argocd`, `komodo`) and whose `url` is usable, read from the
same files as Tessera: `%APPDATA%\Tessera\tessera.toml` with the machine defaults and the policy
([configuration.md](configuration.md)). A tile with `enabled = false`, on another monitor or on a
wallpaper that is switched off is offered too: those settings are about the wallpaper, so a tile
can live on the Stream Deck only. Its other keys apply as on the wallpaper: `refresh`,
`warn_at`, `critical_at`, `language`, `longhorn`, `mounts`, `link` and the credential fields.

A key names its tile by the name it shows; of two tiles with the same name, the first one in
the file counts. The plugin notices a change of the files within 3 seconds and redraws every
key. A key whose tile is no longer there says *not in tessera.toml*; while the configuration has
an error that Tessera would refuse, keys whose tile cannot be found say *tessera.toml is broken*,
and the error is in the plugin's log.

## What a key shows

A key is 144 × 144 pixels and shows one column of the tile: its first two rows, each with the
value, the grey tag (the mount, *synced*, …) and the thin bar under figures with a share. Values
and bars turn yellow at `warn_at` and red at `critical_at`, exactly as on the wallpaper. At the
bottom are the icon of the system and the tile's name. A tile that lists entries (crontab-ui)
shows its first two entries, the time above the name. Before the first answer the key shows
*…*; while the system does not answer it shows a red *–* with *error*, the reason in the tile's
`language` (for example *no answer*, *access denied* or *entry "apps/server/argocd/api-tessera/TOKEN"
missing*) and since when, as the tile on the wallpaper does.

A key without a tile says *Choose a tile in the settings*. The plugin's own words follow the
language of Windows (German or English); the tile's texts follow its `language`.

## Pressing a key

* **Short press** (under half a second): opens the key's **own link**, else the tile's page
  (its `link`, else its `url` for crontab-ui, backup-ui, Gatus, Argo CD and Komodo), in the
  default browser. A key without a page shows the warning triangle.
* **Long press** (half a second or longer): asks the tile's system again at once and confirms
  with the check mark. A key without a tile shows the warning triangle.

## How often the systems are asked

Only the tiles of keys that are visible are asked: tiles on another page or in a folder that is
closed are not. Each distinct system is asked once per `refresh` of its tile (default 15
seconds), even when several keys show it. A long press asks at once, but never two requests of
the same tile at the same time. With no visible key the plugin asks nothing. After the computer
wakes up, the keys are drawn again.

Turning to another page and back does not start a tile afresh: the key shows the last answer at
once (with *since* of an error kept), a request that is still running is not sent a second time,
and the system is asked again at its usual turn. A tile that has been out of sight for ten
minutes is forgotten and asked at once when it comes back.

## Credentials

The plugin reads credentials exactly like Tessera
([wallpapers.md](wallpapers.md#widgets-homelab-status-tiles), paragraph *Credentials*): only from
the Windows Credential Manager of the signed-in user (and from environment variables for
`env:`), never from Vault. An empty credential field reads the kind's standard entry, for example
`apps/server/argocd/api-tessera/TOKEN`; a `vault:` reference reads the entry named after the
Vault field; `credman:` and `env:` work as in Tessera.

Castellan fills these entries from Vault using the *app lists* of the Latinum applications.
Tessera's own list (`tessera.json`) names only the entries of the tiles on a switched-on
wallpaper, so the plugin keeps a list of its own:
`%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json` (format 1, app
`tessera-streamdeck`, display name *Tessera Stream Deck*), with the entries of **every tile it
offers**, without the update token (the plugin does not update itself). It is written at the
plugin's start and after each change of the configuration, only when its content changes, and
left as it is while the configuration has an error. Fields of two tiles whose entries differ
only in upper and lower case, with different Vault fields, are left out of the list (the
configuration check of Tessera reports them for enabled tiles). The list holds names and Vault
paths, never values.

HTTPS uses the certificates Windows trusts, as Tessera does (paragraph *Certificates* there): a
cluster with its own CA needs that CA among the user's trusted root certificates.

## Security and privacy

* The plugin only reads: it asks the systems the same read-only questions as Tessera's tiles,
  and it changes nothing in Tessera's configuration.
* Secrets never reach a key, the settings page, the Stream Deck application or the log; the
  key settings hold only the tile's name, the column and the own link.
* It connects to the Stream Deck application on `127.0.0.1` (the port the application gives it)
  and to the addresses of the tiles, nothing else.

## Log and problems

The log is in `%LOCALAPPDATA%\Tessera\logs\tessera-streamdeck.<date>.log` (seven days are kept).
Errors of the configuration are also sent to the Stream Deck application's log of the plugin.

* **The list of tiles is empty:** `tessera.toml` has no status tile with a usable `url`, or the
  file cannot be read (the settings page names the error).
* **The settings page says that the plugin does not answer:** the plugin is not running, for
  example because it crashed, was blocked or could not start WinHTTP. The reason is in its log;
  the page keeps asking and shows the tiles as soon as the plugin answers.
* **A key says that an entry is missing:** the entry is not in the Credential Manager. Switch on
  Castellan's automatic sync (or run it once), or store the value by hand in Tessera's settings
  (*System › Credentials*); the entries of tiles that are only on the Stream Deck are in the
  plugin's app list, not in Tessera's.
* **A key stays empty after installation:** check that the Stream Deck application is 6.5 or
  newer, and look into the plugin's log.

## Limits

* Keys only: dials and the touch strip of the Stream Deck + are not used.
* The images are SVG drawings that the Stream Deck application renders, in Segoe UI; values that
  do not fit are made smaller and then cut with *…*.
* The plugin runs on Windows only, like Tessera.

## For developers

The crate [`tessera-streamdeck`](../crates/streamdeck) is the plugin: `args` (the command line
of the Stream Deck application), `protocol` (the events and messages of the Stream Deck SDK 2),
`key` (the key images), `plugin` (the state without I/O), `tiles` (the configuration and the app
list) and `run` (the WebSocket connection and the loop). Fetching is Tessera's own: the tile
source of `tessera-homelab` (`TileThread`, with `refresh` for the long press) with WinHTTP and
the Credential Manager. `tessera-streamdeck --version` prints the version.
