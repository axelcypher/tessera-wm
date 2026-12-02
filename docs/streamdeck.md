# Stream Deck plugin

The Stream Deck plugin shows homelab status tiles on the keys of an Elgato Stream Deck: one tile
per key, of the same kinds and with the same figures, colours and texts as Tessera's
[homelab status tiles](wallpapers.md#widgets-homelab-status-tiles). A short press opens the
system in the browser, a long press asks it again at once.

The plugin stands on its own: it reads nothing of Tessera (no `tessera.toml`), and Tessera does
not have to be installed or running. Each key is set up in the Stream Deck application (which
system, its address, a name, the credential references). The plugin is a program of its own
(`tessera-streamdeck.exe`), started by the Stream Deck application; it asks the systems itself,
with the code of Tessera's tiles and the credentials of the Windows Credential Manager.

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

## Setting up a key

1. Drag **Homelab-Kachel** from the category **Tessera** onto a key.
2. Set it up in the settings below the keys:

| setting | meaning |
|---|---|
| **Kind** | the system: Kubernetes, Glances, crontab-ui, backup-ui, Gatus, Argo CD or Komodo (the `kind` of Tessera's tiles) |
| **Address** | its address, `https://…` or `http://…`, without a user name (the `url` of Tessera's tiles, for example `https://k3s.example.internal:6443` or `http://docker.example.internal:61208`) |
| **Name** | the name at the bottom of the key (optional, at most 40 characters; empty: the kind's name such as *Gatus*). For Kubernetes it also names the standard entries |
| **Column** | which column of the tile the key shows: *1* or *2*. A tile with one column shows it in both cases (a Glances host with its disks in the second column, Kubernetes with Longhorn) |
| **Own link** | an address the short press opens instead of the tile's own (optional; `https://…` or `http://…`) |
| **Credentials** | *Token*, *User name* and *Password*, for Komodo *API key* and *API secret*: empty reads the standard entry (see [Credentials](#credentials)); otherwise a reference `credman:<name>`, `env:<NAME>` or `vault:<mount>/<path>#<FIELD>`, never the secret itself. The user name is plain text |
| **Advanced** | *Fetch every* (seconds, 5 to 3600, default 15), *Warn from* and *Critical from* (per cent, default 85 and 95), *Language* of the tile's texts (like Windows, German or English), for Kubernetes *Show Longhorn* (default on), for Glances the *Mount points* to show (comma separated; empty: all) |

These are the keys of a tile in `tessera.toml` with the same defaults and limits, so a key looks
and behaves like the tile on Tessera's wallpaper. The settings page asks the plugin what the
settings mean and shows it below the fields: what is missing or wrong (the field is marked),
the name the key shows and the entries of the Credential Manager that Castellan fills for it.
The key itself says the same in short (*no address*, *invalid credential*, …).

The settings belong to the key and are stored by the Stream Deck application (in its profiles,
so they move with a profile that is exported or imported); the plugin keeps no files of its own
except its log and its [app list](#credentials).

## What a key shows

A key is 144 × 144 pixels and shows one column of the tile: its first two rows, each with the
value, the grey tag (the mount, *synced*, …) and the thin bar under figures with a share. Values
and bars turn yellow at `warn_at` and red at `critical_at`, exactly as on the wallpaper. At the
bottom are the icon of the system and the tile's name. A tile that lists entries (crontab-ui)
shows its first two entries, the time above the name. Before the first answer the key shows
*…*; while the system does not answer it shows a red *–* with *error*, the reason in the tile's
`language` (for example *no answer*, *access denied* or *entry "apps/server/argocd/api-tessera/TOKEN"
missing*) and since when, as the tile on the wallpaper does.

A key that is not set up yet says *Set up in the settings*; one set up wrong shows its name and
what is wrong. The plugin's own words follow the language of Windows (German or English); the
tile's texts follow the key's *Language*.

## Pressing a key

* **Short press** (under half a second): opens the key's **own link**, else the tile's page
  (its `link`, else its `url` for crontab-ui, backup-ui, Gatus, Argo CD and Komodo), in the
  default browser. A key without a page shows the warning triangle.
* **Long press** (half a second or longer): asks the tile's system again at once and confirms
  with the check mark. A key without a tile shows the warning triangle.

## How often the systems are asked

Only the tiles of keys that are visible are asked: tiles on another page or in a folder that is
closed are not. Each distinct tile is asked once per *Fetch every* (default 15 seconds), even
when several keys show it with the same settings. A long press asks at once, but never two requests of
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
`env:`), never from Vault itself. An empty credential field reads the kind's standard entry, for
example `apps/server/argocd/api-tessera/TOKEN` (for Kubernetes named after the key's name:
`apps/server/<name>/api-tessera/TOKEN`); a `vault:` reference reads the entry named after the
Vault field; `credman:` and `env:` work as in Tessera. Anything else in a credential field (a
token typed in, for example) is refused: the key says *invalid credential* and asks nothing, and
the value is not stored among the tiles the plugin remembers.

Castellan fills these entries from Vault using the *app lists* of the Latinum applications. The
plugin keeps a list of its own: `%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json`
(format 1, app `tessera-streamdeck`, display name *Tessera Stream Deck*), with the entries of the
tiles set up on its keys, without the update token (the plugin does not update itself).

The Stream Deck application tells the plugin about a key only while it is visible. So that the
list also names the keys of pages and folders that are not open, the plugin remembers every
tile it has seen on a key, with the day it saw it last, in its global settings (stored by the
Stream Deck application with its profiles): only the kind, the address, the name and the
credential fields (references and a user name, never a value). A tile that no key showed for
30 days (its key was removed or set up differently) is forgotten; at most 100 tiles are kept.
The list is written once the remembered tiles have been read at the plugin's start and whenever
a key brings a new tile, only when its content changes. Fields of two tiles whose entries
differ only in upper and lower case, with different Vault fields, are left out of the list. The
list holds names and Vault paths, never values.

HTTPS uses the certificates Windows trusts, as Tessera does (paragraph *Certificates* there): a
cluster with its own CA needs that CA among the user's trusted root certificates.

## Security and privacy

* The plugin only reads: it asks the systems the same read-only questions as Tessera's tiles,
  and it changes nothing anywhere.
* Secrets never reach a key, the settings page, the Stream Deck application or the log: the key
  settings and the remembered tiles hold only references to credentials (`credman:`, `env:`,
  `vault:`), and the settings page learns only entry names and purposes.
* It connects to the Stream Deck application on `127.0.0.1` (the port the application gives it)
  and to the addresses of the tiles, nothing else.

## Log and problems

The log is in `%LOCALAPPDATA%\Tessera\logs\tessera-streamdeck.<date>.log` (seven days are kept).
It names the start, the connection to the Stream Deck application, the first event it sends,
the keys coming and going, each request of a settings page, the writing of the app list, the
end and a crash with its place.

* **The settings page says that the plugin does not answer:** the plugin is not running, for
  example because it crashed, was blocked or could not start WinHTTP. The reason is in its log;
  the page keeps asking and shows the answer as soon as the plugin answers. A log without the
  line *first event of the Stream Deck application* means that the application never spoke to
  the plugin.
* **A key says that an entry is missing:** the entry is not in the Credential Manager. Switch on
  Castellan's automatic sync (or run it once): the entries of the keys are in the plugin's app
  list. The settings page names them.
* **A key says *invalid address*:** the address does not start with `https://` or `http://`, or
  has a user name in it.
* **A key stays empty after installation:** check that the Stream Deck application is 6.5 or
  newer, and look into the plugin's log.

## Limits

* Keys only: dials and the touch strip of the Stream Deck + are not used.
* The images are SVG drawings that the Stream Deck application renders, in Segoe UI; values that
  do not fit are made smaller and then cut with *…*.
* The plugin runs on Windows only, like Tessera.

## For developers

The crate [`tessera-streamdeck`](../crates/streamdeck) is the plugin: `args` (the command line
of the Stream Deck application), `protocol` (the events and messages of the Stream Deck SDK 2 and
the settings of a key), `setup` (the tile the settings describe, with Tessera's defaults),
`known` (the tiles seen on keys, in the global settings), `applist` (the app list for
Castellan), `key` (the key images), `plugin` (the state without I/O) and `run` (the WebSocket
connection and the loop). The settings page is `plugin/pi` (`pi.js`, tested with node by
`tests/pi_page.rs`). The code lives in Tessera's repository because it shares the fetching and
drawing of the tiles; at run time it needs nothing of Tessera. Fetching is Tessera's own: the tile
source of `tessera-homelab` (`TileThread`, with `refresh` for the long press) with WinHTTP and
the Credential Manager. `tessera-streamdeck --version` prints the version.
