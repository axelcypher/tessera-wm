# Security policy

## Supported versions

Security fixes are made for the latest release. Older releases are not updated; upgrade instead
(see [docs/installation.md](docs/installation.md#upgrade)).

## Reporting a vulnerability

Please do **not** open a public issue for a vulnerability. Report it privately through the
repository's *Security* tab → *Report a vulnerability* (GitHub private vulnerability reporting).
If that is not available to you, open an issue that only asks for a private contact, without
details.

Include the version (`tesserac --version`), the Windows version, what an attacker can do and
the steps to reproduce it. Once a fix is released, the advisory and `CHANGELOG.md` (section
*Security*) describe the problem and credit you, unless you prefer otherwise.

## What counts

Tessera runs with the rights of the signed-in user, and optionally elevated. Relevant are for
example:

* another user or an unelevated process controlling Tessera through its named pipe, or an
  elevated Tessera starting programs on behalf of an unelevated process
  ([docs/ipc.md](docs/ipc.md), [docs/installation.md](docs/installation.md#running-elevated));
* users getting around the machine policy (`C:\ProgramData\Tessera\policy.toml`,
  [docs/configuration.md](docs/configuration.md#machine-defaults-and-policy));
* wallpaper or effect packages escaping their limits ([docs/wallpapers.md](docs/wallpapers.md));
* vulnerabilities in the libraries Tessera ships (they are checked with `cargo deny` in CI).

## Credentials

The configuration never holds a secret. Status tiles and the updater read their credentials
from the Windows Credential Manager of the signed-in user (or an environment variable named by
`env:`); Tessera never asks Vault, never logs a value and never shows one. Which entries it
reads is written to its app list for Castellan, `%LOCALAPPDATA%\Latinum\credentials\tessera.json`
([docs/wallpapers.md](docs/wallpapers.md#widgets-homelab-status-tiles)).

The [Stream Deck plugin](docs/streamdeck.md) (`tessera-streamdeck.exe`) is a second program that
reads entries the same way, for the tiles set up on its keys (it reads nothing of Tessera), and
keeps its own app list, `%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json` (app
`tessera-streamdeck`, without the update token). The settings of its keys and the tiles
confirmed in its global settings are stored by the Stream Deck application and hold only
references (`credman:`, `env:`, `vault:`) and user names: a value typed into a credential field
is refused and never stored by the plugin.

The settings of a key travel with a Stream Deck profile, and a profile can come from someone
else. Such a key could name the standard entries together with an address that collects what it
is sent. So the plugin asks a system, sends it credentials and lists its entries for Castellan
only for a tile confirmed on this computer: the address was entered on the key's settings page,
or the page named the host and the credentials that would go there and the user pressed
*Confirm* ([docs/streamdeck.md](docs/streamdeck.md#confirming-a-tile-on-this-computer)). The confirmed
tiles are kept in the plugin's global settings, which are not part of a profile. Changing the
kind, the address or a credential field makes a new tile that needs its own confirmation. What
follows holds for both lists.

The app list is a request, not a permission. Anyone who can change it already runs as the same
user, and can read that user's Credential Manager and `%LOCALAPPDATA%` directly: the list gives
them nothing they did not have. What Castellan copies from Vault stays limited by the Vault
policy of Castellan's role, which is the real boundary; a forged list can at most make Castellan
copy a field that this policy already lets the user read. The list holds names and Vault paths
only, never values. Settings stores a value by hand only under a name of the current list (the
check is in the code that writes), as a generic credential of the user.

## Verifying releases

How to check the checksums and the signature status of a download is described in
[docs/installation.md](docs/installation.md#verifying-a-download).
