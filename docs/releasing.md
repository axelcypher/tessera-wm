# Releasing

How a Tessera release is made, for maintainers. Users find the downloads and how to install
them in [installation.md](installation.md).

## Branches

* **`main`** is the default branch and the release channel. Every commit of `main` is a release
  with the tag `v<version>`. `main` takes changes only through the release pull request from
  `dev`, merged as a **merge commit** (never squash or rebase, or the histories of the two
  branches drift apart). Nothing is pushed to `main` directly.
* **`dev`** is the development branch. Every feature, fix and Dependabot pull request goes to
  `dev` (`.github/dependabot.yml`); nothing is pushed to `dev` directly either.
* Pull requests are merged once their review has a passing grade and CI is green (automerge:
  the session that made the change merges it, or GitHub's auto-merge once it is enabled for the
  repository). This includes the release pull request `dev` → `main`: Claude opens and merges
  it by the [release rule](#when-to-release); the owner of the repository no longer merges it.

The CI workflow (`.github/workflows/ci.yml`) runs on every push to `main` and `dev`, on every
pull request, also on one from a branch of this repository (the pull request `dev` → `main` is
checked as merged into `main`, with all jobs), and when started by hand. For a pull request into
`main` its job *Release check* also checks the release: the pull request comes from `dev`, the
version in `Cargo.toml` is valid and followed by `Cargo.lock`, it is greater than the greatest
tag `v*` (semantic versioning, prereleases included) and not tagged yet, and `CHANGELOG.md` has
its section `## [<version>]`. For every other run the job is skipped.

## Build numbers

`dev` carries the version of the last release or of the last test builds; test builds do not
change it, and a release always raises it ([below](#which-version)). Builds of one version
differ in the build number N, the fourth field of the file version and the MSI version (see
[Version numbers](#version-numbers)):

* N is the number of commits, `git rev-list --count <commit>` (the workflows check out the whole
  history, `fetch-depth: 0`).
* For a test build, `<commit>` is `HEAD`.
* For a release on `main`, `<commit>` is `HEAD^2` when `HEAD` is a merge commit (the commit of
  `dev` the release was merged from), otherwise `HEAD`. A release therefore has the number of
  the test build of the same code, and later test builds have greater numbers. The same holds
  for a tag pushed by hand and a dry run on `main`.
* Local builds without `TESSERA_BUILD_NUMBER` have 0. A script that builds test builds locally
  uses the same count (`git rev-list --count HEAD`), not a counter of its own.
* N has to fit the fourth field of a file version (at most 65535); the workflows stop otherwise.

`.github/scripts/release.sh` computes version and build number for the workflows and holds the
release checks of CI and of the release workflow.

The updater compares versions only (`X.Y.Z[-rc.N]`), never build numbers: a test build
`0.6.0` with any build number is not offered the release `0.6.0` (the same version), but it is
offered the next one. Test builds themselves are never offered by the updater.

## Test builds

Every push to `dev` builds a test build (`.github/workflows/testbuild.yml`), and the workflow
*Testbuild* can be started by hand on any branch (*Actions → Testbuild → Run workflow*). It
builds the programs with the build number, checks their version resources and packs the same
files as a release (`.github/workflows/package.yml`, shared with the release workflow), with
the version and the build number in their names, so that they can lie side by side in one flat
folder:

* `Tessera-<version>.<N>-windows-x64.zip`, e.g. `Tessera-0.6.0.712-windows-x64.zip`
* `Tessera-<version>.<N>-windows-x64.msi`
* `Tessera-StreamDeck-<version>.<N>-windows-x64.streamDeckPlugin`, the
  [Stream Deck plugin](streamdeck.md)
* `Tessera-<version>.<N>-SHA256SUMS.txt`

They are kept as an artifact of the run for 14 days. When the job runs on helen (a self-hosted
runner, `vars.CI_RUNNER` = `helen`), it also copies them into the build folder, the repository
variable `TESTBUILD_DIR` (default `F:\Repositories\Builds`); if that folder does not exist, the
run only notes it. The tests are not run again (CI tests the same commit), and nothing built is
started. Test builds are never published.

## When to release

Claude decides by this rule, without asking the owner of the repository.

**Prerequisites** (all of them):

* CI on `dev` is green, and every change since the last release has its review with a grade.
* A test build of the current state of `dev` is in the build folder, and the owner has no open
  objection to it.
* No half-finished feature is on `dev` (otherwise wait, or make it switchable).

**Occasion** (at least one):

* A bug reported by the owner is fixed and confirmed in the test build: patch release at once.
* A security vulnerability is fixed: patch release at once.
* A feature is complete on `dev` and confirmed in the test build.
* Unreleased changes have been on `dev` for at least 7 days (collective release).

"Confirmed" means: the owner explicitly approved the test build, or 48 hours have passed since
the notice of the test build without an objection.

### Which version

* Patch (`X.Y.Z+1`): bug fixes, small improvements without new settings, dependency updates.
* Minor (`X.Y+1.0`): new features, new settings or configuration keys, changed behaviour.
* Major: only by decision of the owner.
* Prerelease `X.Y.Z-rc.N` before a risky release (updater, installer, data migration): it is
  offered only on the update channel `prerelease`; the final `X.Y.Z` follows after confirmation.
* A release always raises the version. A version that was released already, or that test builds
  carried before the version pull request, is never released again (`0.6.0`, for example, was
  carried by test builds: the next release is greater).

## Making a release

1. Pull request `release/vX.Y.Z` → `dev`: set the version in `Cargo.toml`
   (`[workspace.package] version`, e.g. `0.7.0` or `0.7.0-rc.1`), run `cargo check --workspace`
   so that `Cargo.lock` follows, and turn the *Unreleased* section of `CHANGELOG.md` into the
   section `## [X.Y.Z] - YYYY-MM-DD` ([below](#release-notes)). Review with a grade, CI green,
   merge.
2. Pull request `dev` → `main` titled "Release X.Y.Z": once CI including the release check is
   green, merge it as a merge commit.
3. The push to `main` runs `.github/workflows/release.yml`, which builds, tags and publishes
   (below); the updater of the installations finds the release there.

Nothing else is merged into `dev` between steps 1 and 2. Hotfixes take the same way (fix pull
request → `dev` → release).

The release workflow runs on every push to `main`. It reads the version from `Cargo.toml`; if
the tag `v<version>` exists already, the run ends with a notice. Otherwise it checks once more
that the version is greater than every tag and has its changelog section, runs the tests, builds
the programs with the build number, checks their version resources, generates
`THIRD-PARTY-NOTICES.html`, packs the zip, the MSI and the Stream Deck plugin and writes
`SHA256SUMS.txt`
(`.github/workflows/package.yml`), then sets the tag `v<version>` on the pushed commit and
publishes a GitHub release (a prerelease when the version has a suffix such as `-rc.1`) whose text
is the section `## [<version>]` of `CHANGELOG.md` ([below](#release-notes)). For a public
repository it also attests the
build provenance of the zip, the MSI and the plugin ([below](#build-provenance)). A tag set with the
workflow's `GITHUB_TOKEN` starts no further workflow, so this run publishes by itself.

Two manual ways remain:

* **Tag pushed by hand:** a tag `v<version>` pushed to a commit of `main` runs the same build
  and release. The workflow checks that the tag is on `main` and matches the version in
  `Cargo.toml`; if that release exists already, it publishes nothing.

  ```powershell
  git fetch origin
  git tag -a v0.7.0 -m "Tessera 0.7.0" origin/main
  git push origin v0.7.0
  ```

* **Dry run:** the workflow *Release* started by hand on any branch or tag (*Actions → Release →
  Run workflow*) builds and tests everything and keeps the zip, the MSI, the Stream Deck
  plugin and `SHA256SUMS.txt` with the release names as an artifact of the run, without
  publishing anything.

Runs that may publish wait for each other (one concurrency group), so a version is published
once even when the push to `main` and a tag pushed by hand meet.

### Release notes

The text of a GitHub release is always the section `## [X.Y.Z]` of `CHANGELOG.md`, the same in
every Latinum app; GitHub's generated lists of pull requests are not used. The changelog follows
[Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/), in English: `## [Unreleased]` at
the top, each release as `## [X.Y.Z] - YYYY-MM-DD` (a plain hyphen), below it only the
subsections `### Added`, `### Changed`, `### Deprecated`, `### Removed`, `### Fixed` and
`### Security` in this order (empty ones left out), with `- ` bullets. Configuration changes are
bullets starting with `**Configuration:**`, first in their subsection; they name keys that were
added, renamed or removed, changed defaults, and what happens when going back to the previous
version ([installation.md](installation.md#configuration-across-versions)). Tessera's updater
shows this text in its dialog.

The release job publishes with the shared step `github-release` of `axelcypher/ci-workflows`
(`.github/actions/github-release@v1`): it takes the section, fails before publishing anything
if the section is missing or empty, sets the tag on the built commit (a tag pushed by hand must
name it), marks a version with a suffix as a prerelease, and a second run only adds missing
files. To see the text of a release before it is made, run `release.sh notes X.Y.Z CHANGELOG.md`
from that step's folder in a checkout of `ci-workflows`.

Tessera's updater (`[update]`, see [configuration.md](configuration.md#update)) reads the
private repository with a token with read access from the user's credential manager
(`latinum/github/releases`, see [installation.md](installation.md#automatic-updates)), downloads
the files through their API addresses and relies on this:
it offers the newest release whose tag is `v<version>` and that has the files
`Tessera-<version>-windows-x64.msi` and `SHA256SUMS.txt`, and it compares versions by semantic
versioning. Raise the version for every release (never publish a new build under a version
that was released already: installations that have it are not offered the rebuild), and mark
release candidates as prereleases with a suffix such as `-rc.1` (offered only on the
`prerelease` channel). A release whose files are still being uploaded is offered at the next
check.

### Version numbers

| Where | Value |
|---|---|
| Tag, `Cargo.toml`, *ProductVersion* of the programs, the updater's comparison | `0.2.0-rc.1` |
| MSI version, *FileVersion* of the programs | `0.2.0.<build number>` (Windows Installer versions are numeric; the fourth field only tells builds apart) |
| Tray (tooltip, menu and update dialog), `--version`, `tesserac ping` and `update status`, the title bar, status badge and Updates page of the settings app | `0.2.0-rc.1 (build <build number>)`; a local build shows `0.2.0-rc.1` |

The build number comes from the environment variable `TESSERA_BUILD_NUMBER`
(`crates/build` for the file version, `tessera-common` for the text); local builds have 0.

## Code signing

Test builds and releases are signed with the self-issued **Latinum** code signing certificate
(subject `CN=Latinum`, thumbprint `ACBC5CA496DA5A78048D7257EFC973874D5233E3`, RSA 3072, valid until
2036-11-29). All Latinum apps (Tessera, Castellan, Cavea, Scry, Fenestra) share it, so a user who
trusts it once trusts all of them ([installation.md](installation.md#verifying-a-download)). It
was created on the maintainer's PC on 2026-12-02; the private key exists only there, in the
maintainer's backup and in the repository secrets:

| Secret | Content |
|---|---|
| `LATINUM_SIGN_PFX_BASE64` | The certificate with its private key (`.pfx`), base64 encoded |
| `LATINUM_SIGN_PASSWORD` | The password of the `.pfx` |

`packaging/sign.ps1` signs the executables (before they go into the MSI) and then the MSI with
`signtool` (SHA-256, RFC 3161 timestamp from `SIGNING_TIMESTAMP_URL`, default DigiCert's; a
timestamp server that does not answer gets two more tries, then the build fails). It accepts only
the Latinum certificate: its public part is checked in as `packaging/latinum-codesign.cer`, a
`.pfx` with another certificate fails the build, and so does an `installation.md` that does not
name the thumbprint of that file; every pull request checks the certificate, both documents and
the secrets the callers pass in CI (`.github/scripts/check-signing.sh`). Windows does not trust
the self-issued certificate on the runner, so `signtool verify /pa` would fail; the script checks
every file with `Get-AuthenticodeSignature` instead (signed by exactly that certificate, status
`Valid` or `UnknownError` for an untrusted root, with a timestamp). The `.pfx` is written to the job's temporary
folder only for the call and removed again; the password reaches `signtool` on its command
line, where other processes of the runner could see it for the duration of the call.

`package.yml` signs in both channels when both secrets exist. A test build without them is
built unsigned with a warning; a release without them fails before the build.
Renewing the certificate means: new secrets in every Latinum repository, the new
`packaging/latinum-codesign.cer`, the new thumbprint here and in
[installation.md](installation.md#verifying-a-download) (and the same in the other apps), and a
note in the changelog.

### A publicly trusted certificate

The Latinum certificate keeps SmartScreen warning and Windows naming an unknown publisher on PCs
that do not trust it. Publicly trusted code signing certificates (OV and EV) have been issued
since June 2023 only with the key in a hardware security module: a USB token, which a hosted CI
runner cannot use, or a cloud signing service. A release Windows trusts out of the box therefore
needs one of these services. What each takes:

| | What is needed | Publisher shown by Windows |
|---|---|---|
| **Azure Artifact Signing** (formerly *Trusted Signing*) | An Azure subscription with an Artifact Signing account, a validated identity (organisation, or an individual where offered; check the current eligibility) and a certificate profile. CI signs with `signtool sign /dlib Azure.CodeSigning.Dlib.dll /dmdf metadata.json` (endpoint, account, profile) or Microsoft's GitHub action, and logs in to Azure without a stored password through OpenID Connect (`azure/login` with a federated credential for this repository; `permissions: id-token: write`). That identity needs the service's *Certificate Profile Signer* role on the account. Monthly fee. | The validated name |
| **SignPath** (free for open source projects through the SignPath Foundation, if the project is accepted) | A SignPath organisation, project and signing policy; the workflow uploads the unsigned files as a GitHub artifact and submits a signing request with SignPath's GitHub action (secret: an API token); SignPath checks that the files come from this repository's workflow and returns them signed. | *SignPath Foundation* (the certificate belongs to the foundation, not to the project) |
| **A CA's cloud HSM** (e.g. DigiCert KeyLocker, SSL.com eSigner) | An OV or EV certificate of that CA in its cloud HSM, the CA's client tool or key storage provider on the runner, and its credentials as secrets. Yearly certificate fee. | The validated name |

Whichever service is used, the workflow has to keep the order it has now — sign the
executables, build the MSI from them, sign the MSI, compute the checksums last — and should run
the signing only for a release run on `main`, with the credentials in a GitHub *environment*
that requires an approval. `packaging/sign.ps1` would get a second mode for the service; the
documentation then has to name the publisher in
[installation.md](installation.md#verifying-a-download).

## Build provenance

Independent of a certificate, the release workflow attests the build provenance of the zip, the
MSI and the Stream Deck plugin (job `attest`, `actions/attest-build-provenance`, since its version 4 a wrapper around
`actions/attest`): a statement, signed through Sigstore with the OpenID Connect token of the
workflow run, that names the repository, the workflow, the ref and the commit the file was
built from. Anyone can check a downloaded file with the GitHub CLI:

```powershell
gh attestation verify Tessera-0.2.0-windows-x64.msi --repo axelcypher/windowmanager `
    --signer-workflow axelcypher/windowmanager/.github/workflows/release.yml `
    --source-ref refs/heads/main
```

A release published by the run of the push to `main` names `refs/heads/main`; one from a tag
pushed by hand names the tag (`--source-ref refs/tags/v0.2.0`).

`--signer-workflow` and `--source-ref` make the command check the workflow and the ref; with
`--repo` alone it only checks that a workflow of this repository made the attestation (any
workflow with `id-token: write` and `attestations: write`, also on a branch, could). Unlike
the checksums, which come from the same release page as the files, this detects a file that
was not built by this repository's release workflow from that ref. Windows does not evaluate it:
SmartScreen, AppLocker and WDAC only see the Authenticode signature.

* **Only for public repositories:** GitHub offers attestations for private repositories only
  with GitHub Enterprise Cloud. While the repository is private, the job is skipped
  (`github.event.repository.private == false`), and releases have no attestation; once it is
  public, every published release gets one, with nothing to configure.
* **The release does not depend on it:** the job runs next to `publish` (both after `package`),
  with its own permissions (`id-token: write`, `attestations: write`; no other job has them). If
  it fails, the release is published anyway and the run shows the failed job; rerun that job.
  A manual run (the dry run) attests nothing.
