//! Automatic updates: the `[update]` section and what the daemon, `tesserac` and the settings
//! application share about it.
//!
//! The daemon looks for a newer GitHub release of Tessera shortly after it started and then every
//! `interval_hours` (see `docs/configuration.md`, `[update]`). This module holds the parts that do
//! not need the network: the configuration, version numbers and their order, which release of the
//! GitHub API's list is offered ([`select_release`]), the checksum file ([`expected_sha256`]) and
//! the status the daemon reports over IPC ([`UpdateStatus`]).
//!
//! The repository is private: GitHub answers requests without sign-in with 404. The daemon
//! therefore sends a token with read access from the credential manager ([`CREDENTIAL`]) to
//! `api.github.com`, and downloads the files of a release through the API ([`ASSET_API_PREFIX`],
//! answered with a redirect to GitHub's storage, [`is_storage_redirect`]), not through the
//! release page.

use std::cmp::Ordering;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The GitHub repository the releases come from.
pub const REPOSITORY: &str = "axelcypher/tessera-wm";
/// The GitHub API address of the releases (newest first).
pub const RELEASES_API_URL: &str = "https://api.github.com/repos/axelcypher/tessera-wm/releases?per_page=30";
/// The web page of the releases (for manual downloads).
pub const RELEASES_PAGE: &str = "https://github.com/axelcypher/tessera-wm/releases";
/// Every download address must start with this (an asset of a release of [`REPOSITORY`]).
pub const DOWNLOAD_PREFIX: &str = "https://github.com/axelcypher/tessera-wm/releases/download/";
/// The page of a release starts with this.
pub const RELEASE_PAGE_PREFIX: &str = "https://github.com/axelcypher/tessera-wm/releases/";
/// The API address of a file of a release is this followed by its number (`GET` with
/// `Accept: application/octet-stream` answers with a redirect to the file).
pub const ASSET_API_PREFIX: &str = "https://api.github.com/repos/axelcypher/tessera-wm/releases/assets/";
/// The hosts GitHub redirects the download of a file of a release to.
pub const STORAGE_HOSTS: [&str; 3] =
    ["objects.githubusercontent.com", "release-assets.githubusercontent.com", "github-releases.githubusercontent.com"];
/// The entry of the Windows credential manager whose password is the token for the private
/// repository (a generic credential, shared by the Latinum applications; the user name does not
/// matter). The one entry outside the naming rule of the Latinum applications: Castellan fills it
/// from [`CREDENTIAL_SOURCE`] in Vault.
pub const CREDENTIAL: &str = "latinum/github/releases";
/// Where Castellan takes the token from: the field in Vault (`<mount>/<path>#<FIELD>`).
pub const CREDENTIAL_SOURCE: &str = "apps/extern/github/latinum-releases-read#TOKEN";
/// How to store the token by hand (shown where it is missing), with the user name of the shared
/// rule (`latinum`). Without a value after `/pass`, `cmdkey` asks for the token, so it is neither
/// on the command line nor in the shell's history.
pub const CREDENTIAL_COMMAND: &str = "cmdkey /generic:latinum/github/releases /user:latinum /pass";
/// The checksum file of a release.
pub const CHECKSUM_FILE: &str = "SHA256SUMS.txt";
/// Shortest accepted `interval_hours`.
pub const MIN_INTERVAL_HOURS: u32 = 1;
/// Longest accepted `interval_hours` (30 days).
pub const MAX_INTERVAL_HOURS: u32 = 720;
/// Largest answer of the releases API accepted.
pub const MAX_API_SIZE: usize = 4 * 1024 * 1024;
/// Largest checksum file accepted.
pub const MAX_CHECKSUM_SIZE: usize = 64 * 1024;
/// Largest installer accepted (the 0.1.0 installer has 17 MiB).
pub const MAX_INSTALLER_SIZE: usize = 512 * 1024 * 1024;
/// Release notes longer than this are cut (they are shown in a dialog).
pub const MAX_NOTES_LEN: usize = 8 * 1024;

/// Which releases are offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateChannel {
    /// Releases only.
    #[default]
    Stable,
    /// Releases and release candidates (prereleases such as `0.3.0-rc.1`). Test builds are never
    /// offered.
    Prerelease,
}

impl fmt::Display for UpdateChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stable => "stable",
            Self::Prerelease => "prerelease",
        })
    }
}

/// The `[update]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateConfig {
    /// Look for a new version of Tessera shortly after the start and then every `interval_hours`
    /// (an HTTPS request to api.github.com). A new version is announced in the tray and installed
    /// only after you confirm. `tesserac update check` and the settings look on request also when
    /// this is off.
    pub enabled: bool,
    /// Which releases are offered: `stable` (releases only) or `prerelease` (also release
    /// candidates). Test builds are never offered.
    pub channel: UpdateChannel,
    /// Hours between checks (1 to 720).
    #[schemars(range(min = 1, max = 720))]
    pub interval_hours: u32,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self { enabled: true, channel: UpdateChannel::Stable, interval_hours: 6 }
    }
}

impl UpdateConfig {
    /// The check interval in seconds, clamped to the accepted range.
    #[must_use]
    pub fn interval_secs(&self) -> u64 {
        u64::from(self.interval_hours.clamp(MIN_INTERVAL_HOURS, MAX_INTERVAL_HOURS)) * 3600
    }
}

/// A version number `major.minor.patch[-prerelease][+build]` (semantic versioning; build
/// metadata is ignored, a leading `v` is accepted).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Version {
    /// Major version.
    pub major: u64,
    /// Minor version.
    pub minor: u64,
    /// Patch version.
    pub patch: u64,
    /// The prerelease identifiers (`rc.1` → `["rc", "1"]`; empty for a release).
    pub pre: Vec<String>,
}

impl Version {
    /// Parses `1.2.3`, `v1.2.3-rc.1` or `1.2.3+build`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let invalid = || format!("'{text}' is not a version number (major.minor.patch)");
        let t = text.trim();
        let t = t.strip_prefix('v').unwrap_or(t);
        let t = t.split_once('+').map_or(t, |(v, _)| v);
        let (core, pre) = t.split_once('-').map_or((t, None), |(c, p)| (c, Some(p)));
        let mut parts = core.split('.');
        let mut number = || -> Result<u64, String> {
            let p = parts.next().ok_or_else(invalid)?;
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) || (p.len() > 1 && p.starts_with('0')) {
                return Err(invalid());
            }
            p.parse().map_err(|_| invalid())
        };
        let (major, minor, patch) = (number()?, number()?, number()?);
        if parts.next().is_some() {
            return Err(invalid());
        }
        let pre: Vec<String> = match pre {
            None => Vec::new(),
            Some(p) => {
                let ids: Vec<String> = p.split('.').map(str::to_owned).collect();
                if ids.iter().any(|i| i.is_empty() || !i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
                    return Err(invalid());
                }
                ids
            }
        };
        Ok(Self { major, minor, patch, pre })
    }

    /// Whether this is a prerelease (`1.2.3-rc.1`).
    #[must_use]
    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

/// Order of two prerelease identifiers: numbers numerically and below text, text by ASCII.
fn compare_identifier(a: &str, b: &str) -> Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(x), Ok(y)) => x.cmp(&y),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

impl Ord for Version {
    /// Semantic versioning precedence: a prerelease is older than its release.
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let o = compare_identifier(a, b);
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The name of the installer of a version (`Tessera-0.2.0-windows-x64.msi`).
#[must_use]
pub fn installer_name(version: &str) -> String {
    format!("Tessera-{version}-windows-x64.msi")
}

/// The download address of the file `file` of the release tagged `tag`.
#[must_use]
pub fn download_url(tag: &str, file: &str) -> String {
    format!("{DOWNLOAD_PREFIX}{tag}/{file}")
}

/// Whether `url` is the API address of a file of a release of [`REPOSITORY`]
/// ([`ASSET_API_PREFIX`] and a number).
#[must_use]
pub fn is_asset_api_url(url: &str) -> bool {
    url.strip_prefix(ASSET_API_PREFIX)
        .is_some_and(|id| (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `url` is an address GitHub may redirect the download of a file of a release to:
/// `https://` on one of the [`STORAGE_HOSTS`], port 443, without a user name.
#[must_use]
pub fn is_storage_redirect(url: &str) -> bool {
    crate::community::parse_https_url(url).is_ok_and(|u| u.port == 443 && STORAGE_HOSTS.contains(&u.host.as_str()))
}

/// A release that is newer than the running version.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReleaseInfo {
    /// The version (`0.2.0`).
    pub version: String,
    /// The tag (`v0.2.0`).
    pub tag: String,
    /// The title of the release.
    pub name: String,
    /// The release notes (Markdown, cut to [`MAX_NOTES_LEN`]).
    pub notes: String,
    /// The release's web page.
    pub page: String,
    /// When it was published (ISO 8601, as GitHub reports it).
    pub published_at: Option<String>,
    /// Whether GitHub marks it as a prerelease.
    pub prerelease: bool,
    /// The installer's file name.
    pub installer: String,
    /// Its download address.
    pub installer_url: String,
    /// Its size in bytes, as GitHub reports it.
    pub installer_size: u64,
    /// The download address of [`CHECKSUM_FILE`].
    pub checksums_url: String,
    /// The installer's API address ([`ASSET_API_PREFIX`]): the updater downloads from there.
    pub installer_asset: String,
    /// The API address of [`CHECKSUM_FILE`].
    pub checksums_asset: String,
}

impl ReleaseInfo {
    /// Whether the release names exactly what [`select_release`] accepts: a normalized version,
    /// its tag `v<version>`, the installer [`installer_name`] and both files at
    /// [`download_url`] of that tag and at two different API addresses of the repository's files
    /// ([`is_asset_api_url`]), and a page of the repository. A release read back from the
    /// updater's state file (which every process of the user can write) is used only then.
    ///
    /// The API addresses are numbers and cannot be tied to the tag here; the checksum file binds
    /// them: it must list a checksum for exactly this installer's name, and the installer must
    /// match it, so another file of the repository's releases is not installed in its place.
    #[must_use]
    pub fn is_genuine(&self) -> bool {
        Version::parse(&self.version).is_ok_and(|v| v.to_string() == self.version)
            && self.tag == format!("v{}", self.version)
            && self.installer == installer_name(&self.version)
            && self.installer_url == download_url(&self.tag, &self.installer)
            && self.checksums_url == download_url(&self.tag, CHECKSUM_FILE)
            && is_asset_api_url(&self.installer_asset)
            && is_asset_api_url(&self.checksums_asset)
            && self.installer_asset != self.checksums_asset
            && (self.page == RELEASES_PAGE || self.page.starts_with(RELEASE_PAGE_PREFIX))
            && !self.page.chars().any(|c| c.is_whitespace() || c == '"')
    }
}

/// A release in the GitHub API's answer (only the fields Tessera reads).
#[derive(Debug, Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Debug, Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    /// The API address (downloads with a token go there).
    #[serde(default)]
    url: String,
    #[serde(default)]
    size: u64,
}

/// Cuts `text` to at most `max` bytes at a character boundary.
fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// The newest release of the GitHub API's list (`GET /repos/{repo}/releases`) that the channel
/// offers and that is newer than `current`, or `None`.
///
/// Drafts are skipped; the stable channel skips releases GitHub marks as prereleases and versions
/// with a prerelease label. A release counts only with its tag `v<version>`, the installer
/// [`installer_name`] and [`CHECKSUM_FILE`], both downloaded from [`DOWNLOAD_PREFIX`] and with
/// an API address of the repository ([`is_asset_api_url`]; a release whose files are still being
/// uploaded is offered at the next check).
pub fn select_release(json: &[u8], channel: UpdateChannel, current: &Version) -> Result<Option<ReleaseInfo>, String> {
    let releases: Vec<ApiRelease> =
        serde_json::from_slice(json).map_err(|e| format!("unexpected answer from GitHub: {e}"))?;
    let mut best: Option<(Version, ReleaseInfo)> = None;
    for r in releases {
        if r.draft {
            continue;
        }
        let Some(text) = r.tag_name.strip_prefix('v') else { continue };
        let Ok(version) = Version::parse(text) else { continue };
        if channel == UpdateChannel::Stable && (r.prerelease || version.is_prerelease()) {
            continue;
        }
        if version <= *current || best.as_ref().is_some_and(|(b, _)| version <= *b) {
            continue;
        }
        let name = version.to_string();
        let installer = installer_name(&name);
        let asset = |file: &str| {
            let url = download_url(&r.tag_name, file);
            r.assets.iter().find(|a| a.name == file && a.browser_download_url == url && is_asset_api_url(&a.url))
        };
        let (Some(msi), Some(sums)) = (asset(&installer), asset(CHECKSUM_FILE)) else { continue };
        let info = ReleaseInfo {
            version: name,
            tag: r.tag_name.clone(),
            name: r.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("Tessera {version}")),
            notes: cut(r.body.as_deref().unwrap_or("").trim(), MAX_NOTES_LEN),
            page: if r.html_url.starts_with(RELEASE_PAGE_PREFIX)
                && !r.html_url.chars().any(|c| c.is_whitespace() || c == '"')
            {
                r.html_url.clone()
            } else {
                RELEASES_PAGE.to_owned()
            },
            published_at: r.published_at.clone(),
            prerelease: r.prerelease || version.is_prerelease(),
            installer,
            installer_url: msi.browser_download_url.clone(),
            installer_size: msi.size,
            checksums_url: sums.browser_download_url.clone(),
            installer_asset: msi.url.clone(),
            checksums_asset: sums.url.clone(),
        };
        best = Some((version, info));
    }
    Ok(best.map(|(_, info)| info))
}

/// The SHA-256 checksum `SHA256SUMS.txt` lists for `file` (lower case hex), or `None`.
///
/// The format is `sha256sum`'s: `<64 hex digits> <space><space or *><file name>` per line.
#[must_use]
pub fn expected_sha256(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, rest) = line.trim().split_once(char::is_whitespace)?;
        let name = rest.trim_start().trim_start_matches('*').trim();
        (name == file && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// What the updater is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateActivity {
    /// Nothing (waiting for the next check).
    #[default]
    Idle,
    /// Asking GitHub for the releases.
    Checking,
    /// Asking you whether to install (the dialog of the tray is open).
    Asking,
    /// Downloading and verifying the installer.
    Downloading,
    /// The installer runs (Tessera is closed and started again by it).
    Installing,
}

/// The updater's status (`tesserac update status --json`, the settings application).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateStatus {
    /// The running version.
    pub current: String,
    /// The build number of the running version (the fourth field of its file version, which
    /// tells test builds of one version apart); `None` for a local build.
    pub build: Option<u16>,
    /// `[update] enabled`.
    pub enabled: bool,
    /// The machine policy sets `[update] enabled`.
    pub locked: bool,
    /// `[update] channel`.
    pub channel: UpdateChannel,
    /// `[update] interval_hours`.
    pub interval_hours: u32,
    /// What the updater is doing.
    pub activity: UpdateActivity,
    /// The newest release that is newer than the running version (from the last successful
    /// check).
    pub available: Option<ReleaseInfo>,
    /// When the last check succeeded (Unix time).
    pub last_check: Option<u64>,
    /// When the next automatic check is due (Unix time; `None` while they are off).
    pub next_check: Option<u64>,
    /// Why the last check failed (cleared by the next successful one).
    pub last_error: Option<String>,
    /// Why the last installation failed or was cancelled.
    pub install_error: Option<String>,
    /// Bytes of the installer downloaded so far.
    pub downloaded: u64,
    /// The installer's size, once known.
    pub total: Option<u64>,
    /// Whether this copy was installed with the installer (only then Tessera can install an
    /// update itself; otherwise it offers the release page).
    pub installable: bool,
    /// Tessera runs elevated: it installs updates only for elevated clients and from the tray.
    pub elevated: bool,
    /// Checks finished since the daemon started (successful or not).
    pub checks: u64,
    /// Installation requests finished since the daemon started (installed, failed, cancelled or
    /// refused; `install_error` says which).
    pub installs: u64,
    /// The web page of the releases.
    pub releases_page: String,
    /// The last check or download sent the token from the credential manager ([`CREDENTIAL`]);
    /// `false` also before the first check.
    pub token: bool,
}

impl UpdateStatus {
    /// The running version as shown to people: [`current`](Self::current) and, for a numbered
    /// build, its build number (`0.6.0 (build 25)`).
    #[must_use]
    pub fn installed(&self) -> String {
        match self.build {
            Some(b) => format!("{} (build {b})", self.current),
            None => self.current.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_installed_version_names_the_build() {
        let mut s = UpdateStatus { current: "0.6.0".into(), ..UpdateStatus::default() };
        assert_eq!(s.installed(), "0.6.0");
        s.build = Some(25);
        assert_eq!(s.installed(), "0.6.0 (build 25)");
        // An older client (or daemon) without the field reads it as none.
        let old: UpdateStatus = serde_json::from_str(r#"{"current":"0.6.0"}"#).unwrap_or_default();
        assert_eq!((old.current.as_str(), old.build), ("0.6.0", None));
    }

    fn v(t: &str) -> Version {
        match Version::parse(t) {
            Ok(v) => v,
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn versions_parse_and_print() {
        assert_eq!(v("1.2.3"), Version { major: 1, minor: 2, patch: 3, pre: vec![] });
        assert_eq!(v("v0.2.0-rc.1").to_string(), "0.2.0-rc.1");
        assert_eq!(v("1.0.0+build.5").to_string(), "1.0.0");
        for bad in ["", "1", "1.2", "1.2.3.4", "01.2.3", "1.2.x", "1.2.3-", "1.2.3-a..b", "-1.2.3", "1.2.3-ä"] {
            assert!(Version::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn versions_follow_semver_precedence() {
        let order = [
            "0.1.0",
            "0.1.1",
            "0.2.0-alpha",
            "0.2.0-alpha.1",
            "0.2.0-alpha.beta",
            "0.2.0-beta",
            "0.2.0-beta.2",
            "0.2.0-beta.11",
            "0.2.0-rc.1",
            "0.2.0",
            "0.10.0",
            "1.0.0",
        ];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
        assert_eq!(v("1.0.0+a").cmp(&v("1.0.0+b")), Ordering::Equal);
    }

    fn release(tag: &str, prerelease: bool, draft: bool, assets: bool) -> serde_json::Value {
        let version = tag.trim_start_matches('v');
        let base = format!("{DOWNLOAD_PREFIX}{tag}/");
        let assets = if assets {
            serde_json::json!([
                {"name": installer_name(version), "browser_download_url": format!("{base}{}", installer_name(version)),
                 "url": format!("{ASSET_API_PREFIX}101"), "size": 100},
                {"name": "SHA256SUMS.txt", "browser_download_url": format!("{base}SHA256SUMS.txt"),
                 "url": format!("{ASSET_API_PREFIX}102"), "size": 2},
            ])
        } else {
            serde_json::json!([])
        };
        serde_json::json!({
            "tag_name": tag, "name": format!("Tessera {version}"), "body": "Notes", "draft": draft,
            "prerelease": prerelease, "html_url": format!("https://github.com/{REPOSITORY}/releases/tag/{tag}"),
            "published_at": "2026-11-20T10:00:00Z", "assets": assets,
        })
    }

    fn select(list: &[serde_json::Value], channel: UpdateChannel, current: &str) -> Option<String> {
        let json = serde_json::to_vec(list).unwrap_or_default();
        match select_release(&json, channel, &v(current)) {
            Ok(r) => r.map(|r| r.version),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn the_newest_release_of_the_channel_is_offered() {
        let list = [
            release("v0.3.0-rc.1", true, false, true),
            release("v0.2.1", false, false, true),
            release("v0.2.0", false, false, true),
            release("v0.4.0", false, true, true),       // a draft
            release("v0.3.5", false, false, false),     // files missing
            release("nightly", true, false, true),      // not a version tag
            release("v0.3.1-beta", false, false, true), // a prerelease label without the flag
        ];
        assert_eq!(select(&list, UpdateChannel::Stable, "0.2.0").as_deref(), Some("0.2.1"));
        assert_eq!(select(&list, UpdateChannel::Prerelease, "0.2.0").as_deref(), Some("0.3.1-beta"));
        assert_eq!(select(&list, UpdateChannel::Stable, "0.2.1"), None);
        assert_eq!(select(&list, UpdateChannel::Stable, "0.9.0"), None);
        // The release of a prerelease that runs is newer.
        assert_eq!(
            select(&[release("v0.3.0", false, false, true)], UpdateChannel::Stable, "0.3.0-rc.1").as_deref(),
            Some("0.3.0")
        );
    }

    #[test]
    fn foreign_download_addresses_are_ignored() {
        let mut r = release("v0.2.1", false, false, true);
        r["assets"][0]["browser_download_url"] = "https://example.com/Tessera-0.2.1-windows-x64.msi".into();
        assert_eq!(select(&[r], UpdateChannel::Stable, "0.2.0"), None);
    }

    #[test]
    fn only_genuine_releases_are_trusted() {
        let r = release("v0.2.1", false, false, true);
        let json = serde_json::to_vec(&[r]).unwrap_or_default();
        let Ok(Some(info)) = select_release(&json, UpdateChannel::Stable, &v("0.2.0")) else { panic!("offered") };
        assert!(info.is_genuine());
        let bad: [fn(&mut ReleaseInfo); 11] = [
            |r| r.installer_asset = "https://api.github.com/repos/someone/else/releases/assets/101".into(),
            |r| r.checksums_asset = format!("{ASSET_API_PREFIX}102/../103"),
            |r| r.installer_asset = String::new(),
            |r| r.checksums_asset = r.installer_asset.clone(),
            |r| r.installer = "..\\evil.msi".into(),
            |r| r.installer_url = "https://evil.example/Tessera-0.2.1-windows-x64.msi".into(),
            |r| r.checksums_url = format!("{DOWNLOAD_PREFIX}v9.9.9/SHA256SUMS.txt"),
            |r| r.tag = "v0.2.2".into(),
            |r| r.version = "0.2.1+x".into(),
            |r| r.page = "file:///C:/Windows/System32/cmd.exe".into(),
            |r| r.page = format!("{RELEASE_PAGE_PREFIX}tag/v0.2.1 \"x"),
        ];
        for change in bad {
            let mut r = info.clone();
            change(&mut r);
            assert!(!r.is_genuine(), "{r:?}");
        }
        // An asset of another tag is not accepted for this release.
        let mut r = release("v0.2.1", false, false, true);
        r["assets"][0]["browser_download_url"] =
            format!("{DOWNLOAD_PREFIX}v0.1.0/Tessera-0.2.1-windows-x64.msi").into();
        assert_eq!(select(&[r], UpdateChannel::Stable, "0.2.0"), None);
    }

    #[test]
    fn files_need_an_api_address_of_the_repository() {
        for url in ["", "https://api.github.com/repos/someone/else/releases/assets/101", "https://evil.example/101"] {
            let mut r = release("v0.2.1", false, false, true);
            r["assets"][0]["url"] = url.into();
            assert_eq!(select(&[r], UpdateChannel::Stable, "0.2.0"), None, "{url}");
        }
        assert!(is_asset_api_url(&format!("{ASSET_API_PREFIX}723800916")));
        for bad in ["", "x", "1/2", "12a", "-1", &"9".repeat(21)] {
            assert!(!is_asset_api_url(&format!("{ASSET_API_PREFIX}{bad}")), "{bad}");
        }
        assert!(!is_asset_api_url("http://api.github.com/repos/axelcypher/tessera-wm/releases/assets/1"));
    }

    #[test]
    fn downloads_are_only_redirected_to_githubs_storage() {
        for good in [
            "https://objects.githubusercontent.com/github-production-release-asset/1?X-Amz-Signature=a",
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sp=r&sig=b",
            "https://github-releases.githubusercontent.com/1/2",
            "https://objects.githubusercontent.com:443/x",
        ] {
            assert!(is_storage_redirect(good), "{good}");
        }
        for bad in [
            "http://objects.githubusercontent.com/x",
            "https://objects.githubusercontent.com.evil.example/x",
            "https://evil.example/objects.githubusercontent.com",
            "https://user@objects.githubusercontent.com/x",
            "https://objects.githubusercontent.com:8443/x",
            "https://api.github.com/x",
            "/relative",
            "",
        ] {
            assert!(!is_storage_redirect(bad), "{bad}");
        }
    }

    #[test]
    fn release_details_are_kept() {
        let mut r = release("v0.2.1", false, false, true);
        r["body"] = "x".repeat(MAX_NOTES_LEN + 10).into();
        let json = serde_json::to_vec(&[r]).unwrap_or_default();
        let Ok(Some(info)) = select_release(&json, UpdateChannel::Stable, &v("0.2.0")) else { panic!("offered") };
        assert_eq!(info.tag, "v0.2.1");
        assert_eq!(info.installer, "Tessera-0.2.1-windows-x64.msi");
        assert!(info.installer_url.ends_with("/v0.2.1/Tessera-0.2.1-windows-x64.msi"));
        assert!(info.checksums_url.ends_with("/v0.2.1/SHA256SUMS.txt"));
        assert_eq!(info.installer_asset, format!("{ASSET_API_PREFIX}101"));
        assert_eq!(info.checksums_asset, format!("{ASSET_API_PREFIX}102"));
        assert_eq!(info.installer_size, 100);
        assert!(info.notes.len() <= MAX_NOTES_LEN + '…'.len_utf8());
        assert!(
            select_release(b"{\"message\":\"API rate limit exceeded\"}", UpdateChannel::Stable, &v("0.2.0")).is_err()
        );
    }

    #[test]
    fn checksums_are_found_by_file_name() {
        let hash = "A".repeat(64);
        let sums = format!(
            "{} *Tessera-0.2.1-windows-x64.zip\n{hash}  Tessera-0.2.1-windows-x64.msi\nbad Tessera-0.2.2.msi\n",
            "b".repeat(64)
        );
        assert_eq!(expected_sha256(&sums, "Tessera-0.2.1-windows-x64.msi"), Some("a".repeat(64)));
        assert_eq!(expected_sha256(&sums, "Tessera-0.2.1-windows-x64.zip"), Some("b".repeat(64)));
        assert_eq!(expected_sha256(&sums, "Tessera-0.2.2.msi"), None);
        assert_eq!(expected_sha256(&sums, "missing.msi"), None);
    }

    #[test]
    fn the_interval_is_clamped() {
        assert_eq!(UpdateConfig { interval_hours: 0, ..UpdateConfig::default() }.interval_secs(), 3600);
        assert_eq!(UpdateConfig::default().interval_secs(), 6 * 3600);
    }
}
