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

## Verifying releases

How to check the checksums and the signature status of a download is described in
[docs/installation.md](docs/installation.md#verifying-a-download).
