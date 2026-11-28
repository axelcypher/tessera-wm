# Releasing

How a Tessera release is made, for maintainers. Users find the downloads and how to install
them in [installation.md](installation.md).

## Branches

* **`main`** is the default branch and the release channel. Every release is a tag `v<version>`
  on a commit of `main`. Nothing is pushed to `main` directly.
* **`dev`** is the development branch. It reaches `main` through a pull request `dev` → `main`
  once the changes passed their review; the owner of the repository merges it.
* Dependabot opens its update pull requests against `dev` (`.github/dependabot.yml`).

The CI workflow (`.github/workflows/ci.yml`) runs on every push to `main` and `dev` and on
every pull request, also on one from a branch of this repository: the pull request `dev` →
`main` is checked as merged into `main`, with all jobs.

## Making a release

1. On `dev`: set the version in `Cargo.toml` (`[workspace.package] version`, e.g. `0.2.0` or
   `0.2.0-rc.1`), run `cargo check --workspace` so that `Cargo.lock` follows, and turn the
   *Unreleased* section of `CHANGELOG.md` into the section of the version.
2. Optional dry run: start the workflow *Release* manually on `dev` (*Actions → Release → Run
   workflow*). It builds and tests everything and keeps the zip, the MSI and the checksums as an
   artifact of the run, without publishing anything.
3. Open the pull request `dev` → `main`; once CI passed and it is merged, tag the merge commit
   on `main` and push the tag:

   ```powershell
   git fetch origin
   git tag -a v0.2.0 -m "Tessera 0.2.0" origin/main
   git push origin v0.2.0
   ```

4. The pushed tag runs `.github/workflows/release.yml`. It checks that the tag is on `main` and
   matches the version in `Cargo.toml`, runs the tests, builds the programs, checks their
   version resources, generates `THIRD-PARTY-NOTICES.html`, packs the zip and the MSI, writes
   `SHA256SUMS.txt` and publishes a GitHub release (a prerelease when the version has a suffix
   such as `-rc.1`) with notes generated from the merged pull requests. For a public
   repository it also attests the build provenance of the zip and the MSI
   ([below](#build-provenance)).

Tessera's updater (`[update]`, see [configuration.md](configuration.md#update)) needs the
repository to be public (it asks GitHub without credentials; a private repository answers 404)
and relies on this:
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
| MSI version, *FileVersion* of the programs | `0.2.0.<run number>` (Windows Installer versions are numeric; the fourth field only tells builds apart) |
| Tray (tooltip, menu and update dialog), `--version`, `tesserac ping` and `update status`, the title bar, status badge and Updates page of the settings app | `0.2.0-rc.1 (build <run number>)`; a local build shows `0.2.0-rc.1` |

The build number comes from the environment variable `TESSERA_BUILD_NUMBER`
(`crates/build` for the file version, `tessera-common` for the text); local builds have 0.

### Test builds

Every test build that is handed out gets a version of its own: before building it, raise the
patch version in `Cargo.toml` (`0.6.0` → `0.6.1` → `0.6.2` …, then `cargo check --workspace`
for `Cargo.lock`) and commit that on the branch the build comes from. A version that was built
and handed out once is never built again, so the tray, the settings app and the installer always
show which build runs. The changelog keeps collecting under *Unreleased*; a release takes the
version `Cargo.toml` has then (or raises it once more).

## Code signing

The release is **not signed** yet. `packaging/sign.ps1` signs the executables (before they go
into the MSI) and then the MSI with `signtool`, with an RFC 3161 timestamp, and verifies the
result; the release workflow calls it when the secrets `WINDOWS_CERT_PFX` and
`WINDOWS_CERT_PASSWORD` exist. That only works with a certificate whose private key can be
exported as a `.pfx` file, i.e. one of an internal CA (useful inside an organisation that trusts
that CA, e.g. for AppLocker or WDAC publisher rules). Publicly trusted code signing certificates
(OV and EV) have been issued since June 2023 only with the key in a hardware security module:
a USB token, which a hosted CI runner cannot use, or a cloud signing service.

An official signed release therefore needs one of these services. What each takes:

| | What is needed | Publisher shown by Windows |
|---|---|---|
| **Azure Artifact Signing** (formerly *Trusted Signing*) | An Azure subscription with an Artifact Signing account, a validated identity (organisation, or an individual where offered; check the current eligibility) and a certificate profile. CI signs with `signtool sign /dlib Azure.CodeSigning.Dlib.dll /dmdf metadata.json` (endpoint, account, profile) or Microsoft's GitHub action, and logs in to Azure without a stored password through OpenID Connect (`azure/login` with a federated credential for this repository; `permissions: id-token: write`). That identity needs the service's *Certificate Profile Signer* role on the account. Monthly fee. | The validated name |
| **SignPath** (free for open source projects through the SignPath Foundation, if the project is accepted) | A SignPath organisation, project and signing policy; the workflow uploads the unsigned files as a GitHub artifact and submits a signing request with SignPath's GitHub action (secret: an API token); SignPath checks that the files come from this repository's workflow and returns them signed. | *SignPath Foundation* (the certificate belongs to the foundation, not to the project) |
| **A CA's cloud HSM** (e.g. DigiCert KeyLocker, SSL.com eSigner) | An OV or EV certificate of that CA in its cloud HSM, the CA's client tool or key storage provider on the runner, and its credentials as secrets. Yearly certificate fee. | The validated name |

Whichever service is used, the workflow has to keep the order it has now — sign the
executables, build the MSI from them, sign the MSI, compute the checksums last — and should run
the signing only for a pushed tag on `main`, with the credentials in a GitHub *environment*
that requires an approval. `packaging/sign.ps1` would get a second mode for the service (the
`.pfx` mode stays for internal certificates); the documentation then has to name the publisher
in [installation.md](installation.md#verifying-a-download).

## Build provenance

Independent of a certificate, the release workflow attests the build provenance of the zip and
the MSI (job `attest`, `actions/attest-build-provenance`, since its version 4 a wrapper around
`actions/attest`): a statement, signed through Sigstore with the OpenID Connect token of the
workflow run, that names the repository, the workflow, the tag and the commit the file was
built from. Anyone can check a downloaded file with the GitHub CLI:

```powershell
gh attestation verify Tessera-0.2.0-windows-x64.msi --repo axelcypher/windowmanager `
    --signer-workflow axelcypher/windowmanager/.github/workflows/release.yml `
    --source-ref refs/tags/v0.2.0
```

`--signer-workflow` and `--source-ref` make the command check the workflow and the tag; with
`--repo` alone it only checks that a workflow of this repository made the attestation (any
workflow with `id-token: write` and `attestations: write`, also on a branch, could). Unlike
the checksums, which come from the same release page as the files, this detects a file that
was not built by this repository's release workflow from that tag. Windows does not evaluate it:
SmartScreen, AppLocker and WDAC still see an unsigned file.

* **Only for public repositories:** GitHub offers attestations for private repositories only
  with GitHub Enterprise Cloud. While the repository is private, the job is skipped
  (`github.event.repository.private == false`), and releases have no attestation; once it is
  public, every pushed release tag gets one, with nothing to configure.
* **The release does not depend on it:** the job runs next to `publish` (both after `package`),
  with its own permissions (`id-token: write`, `attestations: write`; no other job has them). If
  it fails, the release is published anyway and the run shows the failed job; rerun that job.
  A manual run (the dry run) attests nothing.
