//! Automatic updates: the update thread.
//!
//! Modelled on the updater of the desktop apps of arch-tools: Tessera looks for a new version
//! quietly shortly after the start ([`STARTUP_DELAY_SECS`]) and then every
//! `[update] interval_hours` (default six hours), tells you once per version when it found one
//! (a tray notification and an *Install update* entry in the tray menu; `tesserac update` and the
//! settings application show it too) and installs it only after you confirm:
//!
//! 1. **Check:** `GET` the GitHub API's list of releases ([`RELEASES_API_URL`]) with the ETag of
//!    the last answer (an unchanged list costs a "304 Not Modified", which GitHub does not count
//!    against its limit of requests). [`select_release`] picks the newest release of the channel
//!    that is newer than the running version. Network and API errors are only logged; failures
//!    are retried with a growing delay ([`community::retry_delay`]). The repository is private:
//!    the request carries the token from the credential manager ([`CREDENTIAL`],
//!    [`System::token`], read again for every check and download), without one GitHub answers 404.
//! 2. **Confirm:** from the tray, a dialog shows the version and its release notes ([`System`]);
//!    `tesserac update install` and the settings application ask before they send
//!    [`tessera_ipc::Request::InstallUpdate`].
//! 3. **Download and verify:** the installer (`Tessera-<version>-windows-x64.msi`) and the
//!    release's `SHA256SUMS.txt`, both only files of the release, through their API addresses
//!    (with the token); GitHub answers with a redirect, which the updater follows itself and only
//!    to GitHub's storage ([`is_storage_redirect`]), without the token (`Updater::fetch_asset`).
//!    The installer is used only if its SHA-256 checksum matches. Releases after 0.5.0 carry an
//!    Authenticode signature (the Latinum certificate, docs/installation.md), which the updater
//!    does not check: the checksum guards against damaged and swapped downloads, HTTPS (WinHTTP
//!    with the Windows certificate store) against a forged source.
//! 4. **Install:** `msiexec /i … /passive` (Windows asks for administrator rights). The installer
//!    closes the running Tessera programs, replaces them and starts the window manager again
//!    (see `packaging/wix/Tessera.wxs`). A copy that was not installed with the installer (the
//!    ZIP, a development build) is never replaced: the dialog offers the release page instead.
//!
//! What a check found survives restarts in `update.json` in the data directory, so the tray
//! entry is back at once and a version is announced only once. Every process of the user can
//! write that file, so a release read back from it is used only if it names exactly the files
//! of its tag ([`ReleaseInfo::is_genuine`]); it is checked again before an installation.
//!
//! The installer never inherits the rights of an elevated Tessera: it is started with the
//! user's normal rights, so Windows always asks for administrator rights ([`System::install`]),
//! and an elevated Tessera refuses `install-update` from processes that are not elevated
//! (`Manager::authorize_update`). The thread's decisions are a
//! plain state machine ([`Updater`]) over the [`Http`], [`Clock`] and [`System`] traits, tested
//! without a network.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tessera_config::update::{
    CHECKSUM_FILE, CREDENTIAL, CREDENTIAL_SOURCE, MAX_API_SIZE, MAX_CHECKSUM_SIZE, MAX_INSTALLER_SIZE,
    RELEASES_API_URL, RELEASES_PAGE, REPOSITORY, ReleaseInfo, UpdateActivity, UpdateChannel, UpdateConfig,
    UpdateStatus, Version, expected_sha256, is_storage_redirect, select_release,
};

use crate::community::{self, Clock, Http, HttpRequest, HttpResponse, Schedule, Token};
use crate::store::{self, Durability};

/// Delay of the first check after the daemon started (the network may not be up yet after
/// logging in; arch-tools waits five seconds, a window manager starts earlier).
pub const STARTUP_DELAY_SECS: u64 = 60;
/// Longest time the download of the installer may take.
pub const DOWNLOAD_DEADLINE: Duration = Duration::from_secs(15 * 60);
/// Longest time the download of the checksum file may take.
const CHECKSUM_DEADLINE: Duration = Duration::from_secs(90);
/// `Accept` of the requests to GitHub's API.
const API_JSON: &str = "application/vnd.github+json";
/// `Accept` of the download of a file through the API (answered with a redirect to the file).
const API_FILE: &str = "application/octet-stream";
/// Version of `update.json`.
const STATE_VERSION: u32 = 1;
/// Exit code of `msiexec` when the user cancelled (also at the administrator prompt).
const MSI_CANCELLED: i32 = 1602;
/// Exit code of `msiexec` when Windows must be restarted to finish.
const MSI_RESTART_REQUIRED: i32 = 3010;

/// What the update thread tells the manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateNotice {
    /// The version offered (`None`: none, or no longer).
    pub available: Option<String>,
    /// Announce it (a tray notification): the version was found just now for the first time.
    pub announce: bool,
}

/// What the user chose in the dialog of the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Download and install the update now.
    Install,
    /// Open the release page (a copy that was not installed with the installer).
    OpenPage,
    /// Not now.
    Later,
}

/// The parts of the operating system the updater needs (a fake in tests).
pub trait System: Send {
    /// Whether this copy of Tessera was installed with the installer (only then it is replaced).
    fn installable(&self) -> bool;
    /// Asks whether to install `release` (`installable`: or whether to open its page). Blocks
    /// until the user answered. `current` is the installed version as shown to people, with the
    /// build number of a numbered build (`0.6.0 (build 25)`).
    fn confirm(&mut self, release: &ReleaseInfo, current: &str, installable: bool) -> Choice;
    /// Opens a web page in the default browser.
    fn open_page(&mut self, url: &str);
    /// Runs the installer with the user's normal rights (also when Tessera runs elevated: Windows
    /// asks for administrator rights), writing its log to `log`, and waits for it: returns its
    /// exit code. The file must still have the SHA-256 checksum `sha256` (lower case hex) when
    /// the installer starts, and must not change until it ended. (When the installation
    /// succeeds, the installer usually closes Tessera before this returns.)
    fn install(&mut self, msi: &Path, log: &Path, sha256: &str) -> Result<i32, String>;

    /// The folders for the installer and its log, given the user's download folder: both are
    /// `downloads` normally. A Tessera with administrator rights must not write into folders the
    /// user's processes can change (a junction there would redirect its writes): it keeps the
    /// installer in a folder only administrators can change and leaves the log (written by the
    /// installer with the user's rights) to the user's temporary folder.
    fn folders(&self, downloads: &Path) -> Result<(PathBuf, PathBuf), String> {
        Ok((downloads.to_path_buf(), downloads.to_path_buf()))
    }

    /// The token for the private repository: the password of the generic credential
    /// [`CREDENTIAL`] of the user (`None`: there is none, or it is not a usable token). Read for
    /// every check and download, so that a token stored meanwhile is used without a restart.
    fn token(&self) -> Option<Token> {
        None
    }
}

/// The system of this platform.
#[must_use]
pub fn system() -> Box<dyn System> {
    #[cfg(windows)]
    {
        Box::new(crate::win::update::WinUpdateSystem)
    }
    #[cfg(not(windows))]
    {
        Box::new(Unsupported)
    }
}

/// Updates are only installed on Windows.
#[cfg(not(windows))]
#[derive(Debug)]
struct Unsupported;

#[cfg(not(windows))]
impl System for Unsupported {
    fn installable(&self) -> bool {
        false
    }
    fn confirm(&mut self, _: &ReleaseInfo, _: &str, _: bool) -> Choice {
        Choice::Later
    }
    fn open_page(&mut self, _: &str) {}
    fn install(&mut self, _: &Path, _: &Path, _: &str) -> Result<i32, String> {
        Err("updates are only installed on Windows".into())
    }
}

/// Where the updater keeps its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// What the updater remembers between starts (`update.json`).
    pub state: PathBuf,
    /// The folder the installer is downloaded to.
    pub downloads: PathBuf,
}

impl Paths {
    /// The standard locations in the data directory.
    #[must_use]
    pub fn standard() -> Self {
        Self {
            state: tessera_config::paths::update_state_file(),
            downloads: tessera_config::paths::update_download_dir(),
        }
    }
}

/// What the updater remembers between starts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedState {
    version: u32,
    /// The last successful check.
    last_check: Option<u64>,
    /// The ETag of the last answer and the channel it was selected for.
    etag: Option<String>,
    etag_channel: Option<UpdateChannel>,
    /// The release that check found.
    release: Option<ReleaseInfo>,
    /// The last version announced.
    announced: Option<String>,
}

/// A request to the update thread.
#[derive(Debug)]
enum Cmd {
    Configure(UpdateConfig),
    Check,
    Install(Option<String>),
}

/// The update thread's state machine.
pub struct Updater {
    http: Box<dyn Http>,
    clock: Box<dyn Clock>,
    system: Box<dyn System>,
    paths: Paths,
    config: UpdateConfig,
    current: Version,
    saved: SavedState,
    failures: u32,
    last_failure: Option<u64>,
    not_before: u64,
    status: UpdateStatus,
    shared: Arc<Mutex<UpdateStatus>>,
    notify: Box<dyn FnMut(UpdateNotice) + Send>,
    /// Set by [`Handle`] when it sent an installation request, cleared once it was carried out.
    install_pending: Arc<AtomicBool>,
}

impl std::fmt::Debug for Updater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updater").field("status", &self.status).finish_non_exhaustive()
    }
}

fn lock(shared: &Mutex<UpdateStatus>) -> std::sync::MutexGuard<'_, UpdateStatus> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lower case hex.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `release` is still offered: newer than `current` and of the channel.
fn offered(release: &ReleaseInfo, current: &Version, channel: UpdateChannel) -> bool {
    Version::parse(&release.version).is_ok_and(|v| v > *current)
        && (channel == UpdateChannel::Prerelease || !release.prerelease)
}

/// Whether `status` asks to follow a redirect.
fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// Explains why GitHub's API refused a request for `what` (status 401, 403, 404 or 429),
/// depending on whether a token from the credential manager was sent; `None` for other answers.
fn refused(status: u16, signed_in: bool, what: &str) -> Option<String> {
    Some(match status {
        401 if signed_in => format!(
            "GitHub refused the token in the credential manager ({CREDENTIAL}, status 401): it is invalid or expired"
        ),
        401 => format!(
            "GitHub asks for a sign-in (status 401); store a token with read access in the credential manager as \
             {CREDENTIAL} (Castellan creates it from Vault, {CREDENTIAL_SOURCE})"
        ),
        403 | 429 if signed_in => format!(
            "GitHub refused the request (status {status}); the limit of requests per hour may be reached, or the \
             token in the credential manager ({CREDENTIAL}) may not read {REPOSITORY}"
        ),
        403 | 429 => {
            format!("GitHub refused the request (status {status}); the limit of requests per hour may be reached")
        }
        404 if signed_in => format!(
            "GitHub does not show {what} (status 404): the token in the credential manager ({CREDENTIAL}) has no \
             access to {REPOSITORY}, or the repository was renamed"
        ),
        404 => format!(
            "GitHub does not show {what} (status 404): the repository is private; store a token with read access in \
             the credential manager as {CREDENTIAL} (Castellan creates it from Vault, {CREDENTIAL_SOURCE})"
        ),
        _ => return None,
    })
}

/// The error for a redirect within GitHub's API: the repository was renamed or moved. It is not
/// followed, because the releases at the new address would not match this copy's checks.
fn moved(status: u16) -> String {
    format!(
        "GitHub answered with status {status}: the repository {REPOSITORY} was renamed or moved, so this copy of \
         Tessera cannot update itself; download the current version from {RELEASES_PAGE}"
    )
}

impl Updater {
    /// Creates the updater for the running version `current`, which publishes its status in
    /// `shared`, and reads what it remembers.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        http: Box<dyn Http>,
        clock: Box<dyn Clock>,
        system: Box<dyn System>,
        paths: Paths,
        config: UpdateConfig,
        current: &str,
        shared: Arc<Mutex<UpdateStatus>>,
        notify: Box<dyn FnMut(UpdateNotice) + Send>,
    ) -> Self {
        let parsed = Version::parse(current).unwrap_or(Version { major: 0, minor: 0, patch: 0, pre: Vec::new() });
        let mut saved: SavedState = match store::load_json(&paths.state) {
            Ok(Some(s)) => s,
            Ok(None) => SavedState::default(),
            Err(e) => {
                tracing::debug!(path = %paths.state.display(), error = %e, "update state not read");
                SavedState::default()
            }
        };
        if saved.version != STATE_VERSION {
            saved = SavedState::default();
        }
        // After an update (or a change of the channel) the release found may no longer be newer.
        // A release that names other files than those of its tag was not written by Tessera (or
        // by a version before the API addresses): the list is asked for again without the ETag,
        // or a "304 Not Modified" would offer nothing.
        if let Some(r) = &saved.release
            && (!offered(r, &parsed, config.channel) || !r.is_genuine())
        {
            if !r.is_genuine() {
                tracing::warn!(path = %paths.state.display(), "the release in the update state is not used");
                saved.etag = None;
            }
            saved.release = None;
        }
        let now = clock.now();
        let status = UpdateStatus {
            current: current.to_owned(),
            build: tessera_common::build_number(),
            installable: system.installable(),
            releases_page: RELEASES_PAGE.to_owned(),
            // Read once at the start, so the status does not say "no token" until the first
            // check; every check and download reads it again.
            token: system.token().is_some(),
            ..UpdateStatus::default()
        };
        let mut updater = Self {
            http,
            clock,
            system,
            paths,
            config,
            current: parsed,
            saved,
            failures: 0,
            last_failure: None,
            not_before: now.saturating_add(STARTUP_DELAY_SECS),
            status,
            shared,
            notify,
            install_pending: Arc::default(),
        };
        if let Some(r) = &updater.saved.release {
            (updater.notify)(UpdateNotice { available: Some(r.version.clone()), announce: false });
        }
        updater.publish();
        updater
    }

    fn schedule(&self) -> Schedule {
        Schedule {
            interval_secs: self.config.interval_secs(),
            last_check: self.saved.last_check,
            failures: self.failures,
            last_failure: self.last_failure,
            not_before: self.not_before,
        }
    }

    /// When the next automatic check is due (`None` while they are off).
    #[must_use]
    pub fn next_due(&self, now: u64) -> Option<u64> {
        self.config.enabled.then(|| community::next_check(&self.schedule(), now))
    }

    /// Copies the status to the shared one.
    fn publish(&mut self) {
        let now = self.clock.now();
        self.status.enabled = self.config.enabled;
        self.status.channel = self.config.channel;
        self.status.interval_hours = self.config.interval_hours;
        self.status.available.clone_from(&self.saved.release);
        self.status.last_check = self.saved.last_check;
        self.status.next_check = self.next_due(now);
        *lock(&self.shared) = self.status.clone();
    }

    fn set_activity(&mut self, activity: UpdateActivity) {
        self.status.activity = activity;
        self.publish();
    }

    fn save(&self) {
        let state = SavedState { version: STATE_VERSION, ..self.saved.clone() };
        let result = serde_json::to_vec_pretty(&state)
            .map_err(std::io::Error::other)
            .and_then(|data| store::write_atomic(&self.paths.state, &data, Durability::Process));
        if let Err(e) = result {
            tracing::warn!(path = %self.paths.state.display(), error = %e, "cannot save the update state");
        }
    }

    /// Sets the release offered and tells the manager when it changed.
    fn set_release(&mut self, release: Option<ReleaseInfo>) {
        let before = self.saved.release.as_ref().map(|r| r.version.clone());
        let after = release.as_ref().map(|r| r.version.clone());
        self.saved.release = release;
        if before == after {
            return;
        }
        let announce = after.is_some() && self.saved.announced != after;
        if announce {
            self.saved.announced.clone_from(&after);
        }
        if let Some(v) = &after {
            tracing::info!(version = %v, current = %self.status.current, "a new version of Tessera is available");
        }
        (self.notify)(UpdateNotice { available: after, announce });
    }

    /// Applies a changed `[update]` section.
    pub fn configure(&mut self, config: UpdateConfig) {
        if config.channel != self.config.channel {
            // The list is selected for the new channel at once (after the start delay).
            self.saved.last_check = None;
            self.saved.etag = None;
            let keep = self.saved.release.clone().filter(|r| offered(r, &self.current, config.channel));
            self.set_release(keep);
            self.failures = 0;
            self.last_failure = None;
        }
        self.config = config;
        self.save();
        self.publish();
    }

    /// Asks GitHub for the releases (automatically or on request).
    pub fn check(&mut self) {
        self.set_activity(UpdateActivity::Checking);
        let now = self.clock.now();
        match self.fetch() {
            Ok(release) => {
                self.saved.last_check = Some(now);
                self.failures = 0;
                self.last_failure = None;
                self.status.last_error = None;
                self.set_release(release);
                tracing::debug!(available = ?self.saved.release.as_ref().map(|r| &r.version), "update check done");
            }
            Err(e) => {
                self.failures = self.failures.saturating_add(1);
                self.last_failure = Some(now);
                tracing::info!(error = %e, failures = self.failures, "the check for a new version of Tessera failed");
                self.status.last_error = Some(e);
            }
        }
        self.status.checks += 1;
        self.save();
        self.set_activity(UpdateActivity::Idle);
    }

    /// The token for this check or download (and whether one is used, for the status).
    fn token(&mut self) -> Option<Token> {
        let token = self.system.token();
        self.status.token = token.is_some();
        token
    }

    fn fetch(&mut self) -> Result<Option<ReleaseInfo>, String> {
        let channel = self.config.channel;
        let etag = self.saved.etag.clone().filter(|_| self.saved.etag_channel == Some(channel));
        let token = self.token();
        let signed_in = token.is_some();
        let request = HttpRequest {
            url: RELEASES_API_URL.to_owned(),
            etag,
            max_size: MAX_API_SIZE,
            accept: Some(API_JSON),
            token,
            no_redirects: true,
            ..HttpRequest::default()
        };
        let response = self.http.get(&request)?;
        match response.status {
            200 => {
                let release = select_release(&response.body, channel, &self.current)?;
                self.saved.etag = response.etag;
                self.saved.etag_channel = Some(channel);
                Ok(release)
            }
            304 => Ok(self.saved.release.clone().filter(|r| offered(r, &self.current, channel))),
            status if is_redirect(status) => Err(moved(status)),
            status => Err(refused(status, signed_in, &format!("the releases of {REPOSITORY}"))
                .unwrap_or_else(|| format!("GitHub answered with status {status}"))),
        }
    }

    /// Downloads a file of a release from its API address `url`: with the token and
    /// `Accept: application/octet-stream`, without following redirects. GitHub answers with a
    /// redirect to its storage (or, rarely, with the file); the redirect is followed only to
    /// [`is_storage_redirect`] addresses and without the token (the address is signed), and must
    /// answer with the file itself.
    ///
    /// A refusal by the API (401, 403, 404, 429) is explained like one of the list of releases;
    /// `file` names the file in that message.
    fn fetch_asset(
        &mut self,
        url: &str,
        file: &str,
        max_size: usize,
        deadline: Duration,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<HttpResponse, String> {
        let started = Instant::now();
        let token = self.token();
        let signed_in = token.is_some();
        let request = HttpRequest {
            url: url.to_owned(),
            max_size,
            accept: Some(API_FILE),
            token,
            no_redirects: true,
            ..HttpRequest::default()
        };
        let response = self.http.download(&request, deadline, progress)?;
        if let Some(e) = refused(response.status, signed_in, &format!("{file} of the release")) {
            return Err(e);
        }
        if !is_redirect(response.status) {
            return Ok(response);
        }
        let location = response.location.unwrap_or_default();
        if !is_storage_redirect(&location) {
            let host = tessera_config::community::parse_https_url(&location).map_or(location.clone(), |u| u.host);
            if host == community::TOKEN_HOST {
                return Err(moved(response.status));
            }
            return Err(format!(
                "GitHub sent the download to '{host}', which is not GitHub's storage; nothing was installed"
            ));
        }
        // Both requests share the deadline.
        let left = deadline.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Err(format!("{file} was not downloaded within {} s", deadline.as_secs()));
        }
        let request = HttpRequest { url: location, max_size, no_redirects: true, ..HttpRequest::default() };
        self.http.download(&request, left, progress)
    }

    /// Installs the release offered: after asking (`confirmed` is `None`, from the tray) or
    /// because the user confirmed `confirmed` elsewhere.
    pub fn install(&mut self, confirmed: Option<String>) {
        self.try_install(confirmed);
        self.status.installs += 1;
        self.set_activity(UpdateActivity::Idle);
    }

    fn try_install(&mut self, confirmed: Option<String>) {
        let Some(release) = self.saved.release.clone().filter(ReleaseInfo::is_genuine) else {
            self.status.install_error = Some("no update is available".into());
            self.publish();
            return;
        };
        if let Some(v) = &confirmed
            && *v != release.version
        {
            self.status.install_error = Some(format!("version {v} is not offered (available: {})", release.version));
            self.publish();
            return;
        }
        let installable = self.status.installable;
        if confirmed.is_some() {
            // Confirmed elsewhere: a confirmation sent before an installation that failed or was
            // cancelled does not count for the next one.
            self.status.install_error = None;
        } else {
            self.set_activity(UpdateActivity::Asking);
            let choice = self.system.confirm(&release, &self.status.installed(), installable);
            self.set_activity(UpdateActivity::Idle);
            match choice {
                Choice::Later => return,
                Choice::OpenPage => {
                    self.system.open_page(&release.page);
                    return;
                }
                Choice::Install => {}
            }
        }
        if !installable {
            self.status.install_error = Some(format!(
                "this copy of Tessera was not installed with the installer; download version {} from {}",
                release.version, release.page
            ));
            self.publish();
            return;
        }
        self.status.install_error = None;
        let result = self.download_and_install(&release);
        if let Err(e) = &result {
            tracing::warn!(version = %release.version, error = %e, "the update was not installed");
        }
        self.status.install_error = result.err();
    }

    fn download_and_install(&mut self, release: &ReleaseInfo) -> Result<(), String> {
        self.status.downloaded = 0;
        self.status.total = (release.installer_size > 0).then_some(release.installer_size);
        self.set_activity(UpdateActivity::Downloading);
        let sums = self.fetch_asset(
            &release.checksums_asset,
            CHECKSUM_FILE,
            MAX_CHECKSUM_SIZE,
            CHECKSUM_DEADLINE,
            &mut |_, _| {},
        )?;
        if sums.status != 200 {
            return Err(format!("{CHECKSUM_FILE} could not be downloaded (status {})", sums.status));
        }
        let expected = expected_sha256(&String::from_utf8_lossy(&sums.body), &release.installer)
            .ok_or_else(|| format!("{CHECKSUM_FILE} lists no checksum for {}", release.installer))?;
        let shared = Arc::clone(&self.shared);
        let url = release.installer_asset.clone();
        let msi =
            self.fetch_asset(&url, &release.installer, MAX_INSTALLER_SIZE, DOWNLOAD_DEADLINE, &mut |done, total| {
                let mut s = lock(&shared);
                s.downloaded = done;
                if total.is_some() {
                    s.total = total;
                }
            })?;
        if msi.status != 200 {
            return Err(format!("the installer could not be downloaded (status {})", msi.status));
        }
        self.status.downloaded = msi.body.len() as u64;
        if release.installer_size > 0 && msi.body.len() as u64 != release.installer_size {
            return Err(format!(
                "the installer has {} bytes instead of {}; it was not installed",
                msi.body.len(),
                release.installer_size
            ));
        }
        let actual = hex(&Sha256::digest(&msi.body));
        if actual != expected {
            return Err(format!(
                "the installer does not match its checksum in {CHECKSUM_FILE} (expected {expected}, got {actual}); it \
                 was not installed"
            ));
        }
        let (dir, log_dir) = self.system.folders(&self.paths.downloads)?;
        let path = write_installer(&dir, &release.installer, &msi.body, log_dir == dir)?;
        let log = log_dir.join(format!("install-{}.log", release.version));
        self.set_activity(UpdateActivity::Installing);
        tracing::info!(version = %release.version, installer = %path.display(), "installing the update");
        match self.system.install(&path, &log, &expected)? {
            0 => {
                tracing::info!(version = %release.version, "the update was installed");
                Ok(())
            }
            MSI_RESTART_REQUIRED => {
                tracing::info!(version = %release.version, "the update was installed; Windows must be restarted");
                Ok(())
            }
            MSI_CANCELLED => Err("the installation was cancelled".into()),
            code => Err(format!("the installer failed with exit code {code}; see {}", log.display())),
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Configure(config) => self.configure(config),
            Cmd::Check => self.check(),
            Cmd::Install(confirmed) => {
                self.install(confirmed);
                self.install_pending.store(false, Ordering::SeqCst);
            }
        }
    }

    fn run(mut self, commands: &Receiver<Cmd>) {
        loop {
            let now = self.clock.now();
            let wait = match self.next_due(now) {
                Some(due) if due <= now => {
                    self.check();
                    continue;
                }
                Some(due) => Duration::from_secs(due - now).min(self.clock.max_sleep()),
                None => self.clock.max_sleep(),
            };
            match commands.recv_timeout(wait) {
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// Writes the verified installer to `dir`, removing older installers (and older logs with
/// `logs`: they are kept in the same folder).
fn write_installer(dir: &Path, name: &str, data: &[u8], logs: bool) -> Result<PathBuf, String> {
    if name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err(format!("'{name}' is not a file name"));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            let old = (file.starts_with("Tessera-") && file.ends_with(".msi"))
                || (logs && file.starts_with("install-") && file.ends_with(".log"));
            if old {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let path = dir.join(name);
    std::fs::write(&path, data).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// The manager's handle on the update thread. Dropping it ends the thread at its next wake-up
/// (it is not joined: it may be waiting for the installer, which closes Tessera).
#[derive(Debug)]
pub struct Handle {
    commands: Sender<Cmd>,
    shared: Arc<Mutex<UpdateStatus>>,
    /// An installation request was sent and not yet carried out (one at a time).
    install_pending: Arc<AtomicBool>,
}

impl Handle {
    /// The current status.
    #[must_use]
    pub fn status(&self) -> UpdateStatus {
        lock(&self.shared).clone()
    }

    /// Applies a changed `[update]` section.
    pub fn configure(&self, config: UpdateConfig) {
        let _ = self.commands.send(Cmd::Configure(config));
    }

    fn send(&self, cmd: Cmd) -> Result<(), String> {
        self.commands.send(cmd).map_err(|_| "the updater is not running".to_owned())
    }

    fn idle(&self) -> Result<UpdateStatus, String> {
        if self.install_pending.load(Ordering::SeqCst) {
            return Err("an update is being installed".into());
        }
        let status = self.status();
        match status.activity {
            UpdateActivity::Asking => Err("the update dialog is open".into()),
            UpdateActivity::Downloading | UpdateActivity::Installing => Err("an update is being installed".into()),
            UpdateActivity::Idle | UpdateActivity::Checking => Ok(status),
        }
    }

    /// Looks for a new version now (`tesserac update check`, the settings application).
    pub fn check(&self) -> Result<(), String> {
        self.idle()?;
        self.send(Cmd::Check)
    }

    /// Sends an installation request unless one is on its way.
    fn send_install(&self, confirmed: Option<String>) -> Result<(), String> {
        if self.install_pending.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return Err("an update is being installed".into());
        }
        let sent = self.send(Cmd::Install(confirmed));
        if sent.is_err() {
            self.install_pending.store(false, Ordering::SeqCst);
        }
        sent
    }

    /// Asks (the tray) whether to install the release offered.
    pub fn ask(&self) -> Result<(), String> {
        if self.idle()?.available.is_none() {
            return Err("no update is available".into());
        }
        self.send_install(None)
    }

    /// Installs `version`, which the user confirmed (`tesserac update install`, the settings
    /// application). Returns what happens next.
    pub fn install(&self, version: &str) -> Result<String, String> {
        let status = self.idle()?;
        let Some(release) = status.available else {
            return Err("no update is available (`tesserac update check` looks for one)".into());
        };
        if release.version != version {
            return Err(format!("version {version} is not offered (available: {})", release.version));
        }
        if !status.installable {
            return Err(format!(
                "this copy of Tessera was not installed with the installer; download version {} from {}",
                release.version, release.page
            ));
        }
        self.send_install(Some(version.to_owned()))?;
        Ok(format!("downloading Tessera {version}; the installer starts once it is verified"))
    }
}

/// Starts the update thread.
#[allow(clippy::too_many_arguments)]
pub fn spawn(
    http: Box<dyn Http>,
    clock: Box<dyn Clock>,
    system: Box<dyn System>,
    paths: Paths,
    config: UpdateConfig,
    current: &str,
    notify: Box<dyn FnMut(UpdateNotice) + Send>,
) -> std::io::Result<Handle> {
    let (commands, receiver) = crossbeam_channel::unbounded();
    let current = current.to_owned();
    let shared: Arc<Mutex<UpdateStatus>> = Arc::default();
    let thread_shared = Arc::clone(&shared);
    let install_pending: Arc<AtomicBool> = Arc::default();
    let thread_pending = Arc::clone(&install_pending);
    std::thread::Builder::new().name("tessera-updater".into()).spawn(move || {
        let run = AssertUnwindSafe(|| {
            let mut updater = Updater::new(http, clock, system, paths, config, &current, thread_shared, notify);
            updater.install_pending = thread_pending;
            updater.run(&receiver);
        });
        if catch_unwind(run).is_err() {
            tracing::error!("the updater stopped after an internal error");
        }
    })?;
    Ok(Handle { commands, shared, install_pending })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod review_p7a7;
