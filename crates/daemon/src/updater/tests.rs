use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use tessera_config::update::{ASSET_API_PREFIX, DOWNLOAD_PREFIX, installer_name};

use super::*;
use crate::community::HttpResponse;

const START: u64 = 1_800_000_000;

#[derive(Default)]
struct Net {
    responses: HashMap<String, Result<HttpResponse, String>>,
    requests: Vec<HttpRequest>,
}

#[derive(Clone, Default)]
struct FakeHttp(Arc<Mutex<Net>>);

impl FakeHttp {
    fn answer(&self, url: &str, status: u16, body: &[u8], etag: Option<&str>) {
        let response =
            HttpResponse { status, etag: etag.map(str::to_owned), body: body.to_vec(), ..HttpResponse::default() };
        self.0.lock().unwrap().responses.insert(url.to_owned(), Ok(response));
    }
    fn redirect(&self, url: &str, location: &str) {
        let response = HttpResponse { status: 302, location: Some(location.to_owned()), ..HttpResponse::default() };
        self.0.lock().unwrap().responses.insert(url.to_owned(), Ok(response));
    }
    fn fail(&self, url: &str, error: &str) {
        self.0.lock().unwrap().responses.insert(url.to_owned(), Err(error.to_owned()));
    }
    fn requests(&self) -> Vec<HttpRequest> {
        self.0.lock().unwrap().requests.clone()
    }
}

impl Http for FakeHttp {
    fn get(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let mut net = self.0.lock().unwrap();
        net.requests.push(request.clone());
        net.responses.get(&request.url).cloned().unwrap_or_else(|| Err(format!("no answer for {}", request.url)))
    }

    fn download(
        &mut self,
        request: &HttpRequest,
        _deadline: Duration,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<HttpResponse, String> {
        let response = self.get(request)?;
        progress(response.body.len() as u64, Some(response.body.len() as u64));
        Ok(response)
    }
}

#[derive(Clone)]
struct FakeClock(Arc<AtomicU64>);

impl FakeClock {
    fn advance(&self, secs: u64) {
        self.0.fetch_add(secs, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct Os {
    installable: bool,
    choice: Option<Choice>,
    asked: Vec<String>,
    pages: Vec<String>,
    installs: Vec<(PathBuf, PathBuf, Vec<u8>)>,
    exit_code: i32,
    /// What `folders` answers (`None`: the user's download folder for both).
    folders: Option<Result<(PathBuf, PathBuf), String>>,
    /// The token in the credential manager.
    token: Option<String>,
}

#[derive(Clone, Default)]
struct FakeSystem(Arc<Mutex<Os>>);

impl System for FakeSystem {
    fn installable(&self) -> bool {
        self.0.lock().unwrap().installable
    }
    fn confirm(&mut self, release: &ReleaseInfo, _current: &str, _installable: bool) -> Choice {
        let mut os = self.0.lock().unwrap();
        os.asked.push(release.version.clone());
        os.choice.unwrap_or(Choice::Later)
    }
    fn open_page(&mut self, url: &str) {
        self.0.lock().unwrap().pages.push(url.to_owned());
    }
    fn folders(&self, downloads: &Path) -> Result<(PathBuf, PathBuf), String> {
        match &self.0.lock().unwrap().folders {
            Some(f) => f.clone(),
            None => Ok((downloads.to_path_buf(), downloads.to_path_buf())),
        }
    }
    fn token(&self) -> Option<Token> {
        self.0.lock().unwrap().token.as_deref().and_then(Token::parse)
    }
    fn install(&mut self, msi: &Path, log: &Path, sha256: &str) -> Result<i32, String> {
        assert_eq!(hex(&Sha256::digest(std::fs::read(msi).unwrap())), sha256, "the checksum checked");
        let data = std::fs::read(msi).unwrap();
        let mut os = self.0.lock().unwrap();
        os.installs.push((msi.to_owned(), log.to_owned(), data));
        Ok(os.exit_code)
    }
}

struct Env {
    dir: PathBuf,
    http: FakeHttp,
    clock: FakeClock,
    system: FakeSystem,
    notices: Arc<Mutex<Vec<UpdateNotice>>>,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-updater-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let system = FakeSystem::default();
        system.0.lock().unwrap().installable = true;
        Self {
            dir,
            http: FakeHttp::default(),
            clock: FakeClock(Arc::new(AtomicU64::new(START))),
            system,
            notices: Arc::default(),
        }
    }

    fn paths(&self) -> Paths {
        Paths { state: self.dir.join("update.json"), downloads: self.dir.join("updates") }
    }

    fn updater_with(&self, current: &str, config: UpdateConfig) -> Updater {
        let notices = Arc::clone(&self.notices);
        Updater::new(
            Box::new(self.http.clone()),
            Box::new(self.clock.clone()),
            Box::new(self.system.clone()),
            self.paths(),
            config,
            current,
            Arc::default(),
            Box::new(move |n| notices.lock().unwrap().push(n)),
        )
    }

    fn updater(&self, current: &str) -> Updater {
        self.updater_with(current, UpdateConfig::default())
    }

    fn notices(&self) -> Vec<UpdateNotice> {
        std::mem::take(&mut *self.notices.lock().unwrap())
    }

    /// Serves a release list with the given versions (`(tag, prerelease)`), each with an
    /// installer `data` and a checksum file that matches it: their API addresses redirect to
    /// GitHub's storage ([`storage`]), which has the files.
    fn serve(&self, releases: &[(&str, bool)], data: &[u8]) {
        let list: Vec<serde_json::Value> = releases
            .iter()
            .map(|(tag, prerelease)| {
                let version = tag.trim_start_matches('v');
                let base = format!("{DOWNLOAD_PREFIX}{tag}/");
                let msi = installer_name(version);
                let (msi_id, sums_id) = asset_ids(tag);
                self.http.redirect(&format!("{ASSET_API_PREFIX}{msi_id}"), &storage(&msi_id));
                self.http.answer(&storage(&msi_id), 200, data, None);
                let sums = format!("{}  {msi}\n", hex(&Sha256::digest(data)));
                self.http.redirect(&format!("{ASSET_API_PREFIX}{sums_id}"), &storage(&sums_id));
                self.http.answer(&storage(&sums_id), 200, sums.as_bytes(), None);
                serde_json::json!({
                    "tag_name": tag, "name": format!("Tessera {version}"), "body": "What changed",
                    "prerelease": prerelease, "html_url": format!("https://github.com/axelcypher/tessera-wm/releases/tag/{tag}"),
                    "assets": [
                        {"name": msi, "browser_download_url": format!("{base}{msi}"),
                         "url": format!("{ASSET_API_PREFIX}{msi_id}"), "size": data.len()},
                        {"name": "SHA256SUMS.txt", "browser_download_url": format!("{base}SHA256SUMS.txt"),
                         "url": format!("{ASSET_API_PREFIX}{sums_id}"), "size": 1},
                    ],
                })
            })
            .collect();
        self.http.answer(RELEASES_API_URL, 200, &serde_json::to_vec(&list).unwrap(), Some("\"etag-1\""));
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The numbers of the installer and the checksum file of the release `tag` in [`Env::serve`].
fn asset_ids(tag: &str) -> (String, String) {
    let digits: String = tag.chars().filter(char::is_ascii_digit).collect();
    (format!("1{digits}"), format!("2{digits}"))
}

/// Where GitHub's storage serves the file with the number `id` (a signed address).
fn storage(id: &str) -> String {
    format!("https://release-assets.githubusercontent.com/github-production-release-asset/{id}?sp=r&sig=x")
}

fn notice(version: Option<&str>, announce: bool) -> UpdateNotice {
    UpdateNotice { available: version.map(str::to_owned), announce }
}

#[test]
fn a_new_version_is_announced_once() {
    let env = Env::new("announce");
    env.serve(&[("v0.2.1", false), ("v0.2.0", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.check();
    assert_eq!(env.notices(), vec![notice(Some("0.2.1"), true)]);
    let s = lock(&u.shared).clone();
    assert_eq!(s.available.as_ref().map(|r| r.version.as_str()), Some("0.2.1"));
    assert_eq!((s.last_check, s.checks, s.last_error.clone()), (Some(START), 1, None));
    assert_eq!(s.next_check, Some(START + 6 * 3600));
    // The same version at the next check: no second announcement.
    u.check();
    assert!(env.notices().is_empty());
    // After a restart the tray entry comes back without an announcement.
    drop(u);
    let u = env.updater("0.2.0");
    assert_eq!(env.notices(), vec![notice(Some("0.2.1"), false)]);
    assert_eq!(lock(&u.shared).available.as_ref().map(|r| r.version.clone()), Some("0.2.1".into()));
}

#[test]
fn nothing_is_offered_when_tessera_is_up_to_date() {
    let env = Env::new("current");
    env.serve(&[("v0.2.0", false), ("v0.3.0-rc.1", true)], b"msi");
    let mut u = env.updater("0.2.0");
    u.check();
    assert!(env.notices().is_empty());
    assert_eq!(lock(&u.shared).available, None);
    // After the update the release found before is no longer offered.
    env.serve(&[("v0.2.1", false)], b"msi");
    u.check();
    drop(u);
    let _ = env.notices();
    let u = env.updater("0.2.1");
    assert!(env.notices().is_empty());
    assert_eq!(lock(&u.shared).available, None);
}

#[test]
fn the_prerelease_channel_offers_prereleases() {
    let env = Env::new("channel");
    env.serve(&[("v0.3.0-rc.1", true), ("v0.2.1", false)], b"msi");
    let mut u =
        env.updater_with("0.2.0", UpdateConfig { channel: UpdateChannel::Prerelease, ..UpdateConfig::default() });
    u.check();
    assert_eq!(env.notices(), vec![notice(Some("0.3.0-rc.1"), true)]);
    // Back to stable: the prerelease is dropped, and the list is asked for again at once (without
    // the ETag of the other channel).
    u.configure(UpdateConfig::default());
    assert_eq!(env.notices(), vec![notice(None, false)]);
    assert_eq!(u.next_due(START), Some(START + STARTUP_DELAY_SECS));
    env.clock.advance(STARTUP_DELAY_SECS);
    u.check();
    assert_eq!(env.notices(), vec![notice(Some("0.2.1"), true)]);
    assert_eq!(env.http.requests().last().map(|r| r.etag.clone()), Some(None));
}

#[test]
fn an_unchanged_list_is_asked_for_with_its_etag() {
    let env = Env::new("etag");
    env.serve(&[("v0.2.1", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.check();
    let _ = env.notices();
    env.http.answer(RELEASES_API_URL, 304, b"", None);
    env.clock.advance(7 * 3600);
    u.check();
    assert_eq!(env.http.requests().last().and_then(|r| r.etag.clone()).as_deref(), Some("\"etag-1\""));
    assert!(env.notices().is_empty());
    let s = lock(&u.shared).clone();
    assert_eq!(s.available.map(|r| r.version), Some("0.2.1".into()));
    assert_eq!(s.last_check, Some(START + 7 * 3600));
}

#[test]
fn failures_are_only_logged_and_retried_later() {
    let env = Env::new("failure");
    env.http.fail(RELEASES_API_URL, "the operation timed out");
    let mut u = env.updater("0.2.0");
    assert_eq!(u.next_due(START), Some(START + STARTUP_DELAY_SECS), "never at once after the start");
    env.clock.advance(STARTUP_DELAY_SECS);
    u.check();
    assert!(env.notices().is_empty());
    let s = lock(&u.shared).clone();
    assert_eq!(s.last_error.as_deref(), Some("the operation timed out"));
    assert_eq!((s.last_check, s.checks, s.activity), (None, 1, UpdateActivity::Idle));
    let now = START + STARTUP_DELAY_SECS;
    assert_eq!(u.next_due(now), Some(now + community::FIRST_RETRY_SECS));
    env.http.answer(RELEASES_API_URL, 403, b"{}", None);
    u.check();
    assert!(lock(&u.shared).last_error.as_deref().is_some_and(|e| e.contains("403")));
    env.http.answer(RELEASES_API_URL, 200, b"not json", None);
    u.check();
    assert!(lock(&u.shared).last_error.as_deref().is_some_and(|e| e.contains("unexpected answer")));
}

#[test]
fn automatic_checks_can_be_switched_off() {
    let env = Env::new("off");
    let u = env.updater_with("0.2.0", UpdateConfig { enabled: false, ..UpdateConfig::default() });
    assert_eq!(u.next_due(START + 1_000_000), None);
    assert_eq!(lock(&u.shared).next_check, None);
}

#[test]
fn a_confirmed_update_is_verified_and_installed() {
    let env = Env::new("install");
    env.serve(&[("v0.2.1", false)], b"the installer");
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    let os = env.system.0.lock().unwrap();
    assert!(os.asked.is_empty(), "confirmed elsewhere: no dialog");
    let [(msi, log, data)] = os.installs.as_slice() else { panic!("{:?}", os.installs.len()) };
    assert_eq!(msi, &env.dir.join("updates").join("Tessera-0.2.1-windows-x64.msi"));
    assert_eq!(log, &env.dir.join("updates").join("install-0.2.1.log"));
    assert_eq!(data, b"the installer");
    let s = lock(&u.shared).clone();
    assert_eq!((s.activity, s.install_error.clone(), s.downloaded), (UpdateActivity::Idle, None, 13));
}

#[test]
fn the_tray_asks_first() {
    let env = Env::new("ask");
    env.serve(&[("v0.2.1", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.check();
    // "Later": nothing is downloaded.
    u.install(None);
    assert_eq!(env.system.0.lock().unwrap().asked, vec!["0.2.1".to_owned()]);
    assert!(env.system.0.lock().unwrap().installs.is_empty());
    assert!(!env.http.requests().iter().any(|r| r.url.ends_with(".msi")));
    env.system.0.lock().unwrap().choice = Some(Choice::Install);
    u.install(None);
    assert_eq!(env.system.0.lock().unwrap().installs.len(), 1);
}

#[test]
fn a_copy_without_the_installer_gets_the_release_page() {
    let env = Env::new("portable");
    env.system.0.lock().unwrap().installable = false;
    env.system.0.lock().unwrap().choice = Some(Choice::OpenPage);
    env.serve(&[("v0.2.1", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.check();
    assert!(!lock(&u.shared).installable);
    u.install(None);
    assert_eq!(
        env.system.0.lock().unwrap().pages,
        vec!["https://github.com/axelcypher/tessera-wm/releases/tag/v0.2.1".to_owned()]
    );
    u.install(Some("0.2.1".into()));
    assert!(lock(&u.shared).install_error.as_deref().is_some_and(|e| e.contains("not installed with the installer")));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
}

#[test]
fn a_damaged_download_is_not_installed() {
    let env = Env::new("damaged");
    env.serve(&[("v0.2.1", false)], b"the installer");
    let url = storage(&asset_ids("v0.2.1").0);
    env.http.answer(&url, 200, b"the inst4ller", None);
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
    let error = lock(&u.shared).install_error.clone().unwrap_or_default();
    assert!(error.contains("does not match its checksum"), "{error}");
    // A missing checksum and a truncated file are refused as well.
    env.http.answer(&url, 200, b"short", None);
    u.install(Some("0.2.1".into()));
    assert!(lock(&u.shared).install_error.as_deref().is_some_and(|e| e.contains("bytes instead of")));
    env.http.answer(&storage(&asset_ids("v0.2.1").1), 200, b"", None);
    u.install(Some("0.2.1".into()));
    assert!(lock(&u.shared).install_error.as_deref().is_some_and(|e| e.contains("lists no checksum")));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
}

#[test]
fn installer_exit_codes_are_reported() {
    let env = Env::new("exit");
    env.serve(&[("v0.2.1", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.check();
    env.system.0.lock().unwrap().exit_code = MSI_CANCELLED;
    u.install(Some("0.2.1".into()));
    assert_eq!(lock(&u.shared).install_error.as_deref(), Some("the installation was cancelled"));
    env.system.0.lock().unwrap().exit_code = 1603;
    u.install(Some("0.2.1".into()));
    assert!(lock(&u.shared).install_error.as_deref().is_some_and(|e| e.contains("exit code 1603")));
    env.system.0.lock().unwrap().exit_code = MSI_RESTART_REQUIRED;
    u.install(Some("0.2.1".into()));
    assert_eq!(lock(&u.shared).install_error, None);
    // Only the newest installer is kept.
    let files = std::fs::read_dir(env.dir.join("updates")).unwrap().count();
    assert_eq!(files, 1);
}

#[test]
fn a_version_that_is_not_offered_is_refused() {
    let env = Env::new("other-version");
    env.serve(&[("v0.2.1", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.install(Some("0.2.1".into()));
    assert_eq!(lock(&u.shared).install_error.as_deref(), Some("no update is available"));
    u.check();
    u.install(Some("0.9.0".into()));
    assert!(lock(&u.shared).install_error.as_deref().is_some_and(|e| e.contains("not offered")));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
}

#[test]
fn the_handle_checks_requests_before_sending_them() {
    let env = Env::new("handle");
    env.serve(&[("v0.2.1", false)], b"msi");
    let notices = Arc::clone(&env.notices);
    let handle = spawn(
        Box::new(env.http.clone()),
        Box::new(env.clock.clone()),
        Box::new(env.system.clone()),
        env.paths(),
        UpdateConfig { enabled: false, ..UpdateConfig::default() },
        "0.2.0",
        Box::new(move |n| notices.lock().unwrap().push(n)),
    )
    .unwrap();
    let wait = |done: &dyn Fn(&UpdateStatus) -> bool| {
        for _ in 0..500 {
            if done(&handle.status()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out: {:?}", handle.status());
    };
    wait(&|s| s.current == "0.2.0");
    assert!(handle.install("0.2.1").unwrap_err().contains("no update is available"));
    assert!(handle.ask().is_err());
    handle.check().unwrap();
    wait(&|s| s.checks == 1 && s.activity == UpdateActivity::Idle);
    assert!(handle.install("0.3.0").unwrap_err().contains("not offered"));
    assert!(handle.install("0.2.1").unwrap().contains("downloading"));
    wait(&|_| !env.system.0.lock().unwrap().installs.is_empty());
    assert_eq!(env.notices.lock().unwrap().first(), Some(&notice(Some("0.2.1"), true)));
}

// Tests of the review of phase 14, attempt 1 (`review-tests/phase-14-attempt-1.rs`); the two
// that documented P14-H1 and P14-N1 pass since the fix.

/// The real release list of v0.1.0 (trimmed to the fields Tessera reads) and the real
/// `SHA256SUMS.txt` (written by the release workflow with CRLF line ends).
const P14_REAL_RELEASES: &str = r#"[{"tag_name":"v0.1.0","name":"Tessera 0.1.0","body":"First release","draft":false,
"prerelease":false,"html_url":"https://github.com/axelcypher/tessera-wm/releases/tag/v0.1.0",
"published_at":"2026-11-04T12:00:00Z","assets":[
{"url":"https://api.github.com/repos/axelcypher/tessera-wm/releases/assets/707715587","name":"SHA256SUMS.txt","size":294,"browser_download_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.1.0/SHA256SUMS.txt"},
{"url":"https://api.github.com/repos/axelcypher/tessera-wm/releases/assets/707715575","name":"Tessera-0.1.0-windows-x64.msi","size":17240064,"browser_download_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.1.0/Tessera-0.1.0-windows-x64.msi"},
{"url":"https://api.github.com/repos/axelcypher/tessera-wm/releases/assets/707715554","name":"Tessera-0.1.0-windows-x64.wixpdb","size":14594,"browser_download_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.1.0/Tessera-0.1.0-windows-x64.wixpdb"},
{"url":"https://api.github.com/repos/axelcypher/tessera-wm/releases/assets/707715567","name":"Tessera-0.1.0-windows-x64.zip","size":21273513,"browser_download_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.1.0/Tessera-0.1.0-windows-x64.zip"}]}]"#;

const P14_REAL_SUMS: &str = "08d0097d339416dadbbd60963ba1964eb9848d0d2aa531009393a4137eb38160  Tessera-0.1.0-windows-x64.msi\r\n\
ee8826a48f9311c8289fe167e00eaf1d8029d935ea7b2691e52397ad9bdf7116  Tessera-0.1.0-windows-x64.wixpdb\r\n\
c06e862c72de69c58531beb22e0841cf37f4359d7580675da1491d274ea4e5f2  Tessera-0.1.0-windows-x64.zip\r\n";

/// The real release (format of the release workflow) is offered with the right files, and the
/// checksum is found in the real CRLF file.
#[test]
fn p14_the_real_release_and_checksum_file_are_understood() {
    let current = Version::parse("0.0.9").unwrap();
    let info = select_release(P14_REAL_RELEASES.as_bytes(), UpdateChannel::Stable, &current).unwrap().unwrap();
    assert_eq!(info.version, "0.1.0");
    assert_eq!(info.installer, "Tessera-0.1.0-windows-x64.msi");
    assert_eq!(info.installer_size, 17_240_064);
    assert!(info.installer_url.ends_with("/v0.1.0/Tessera-0.1.0-windows-x64.msi"));
    assert!(info.checksums_url.ends_with("/v0.1.0/SHA256SUMS.txt"));
    assert_eq!(info.installer_asset, format!("{ASSET_API_PREFIX}707715575"));
    assert_eq!(info.checksums_asset, format!("{ASSET_API_PREFIX}707715587"));
    assert_eq!(
        expected_sha256(P14_REAL_SUMS, &info.installer).as_deref(),
        Some("08d0097d339416dadbbd60963ba1964eb9848d0d2aa531009393a4137eb38160")
    );
    // The running release itself is not offered.
    let same = Version::parse("0.1.0").unwrap();
    assert_eq!(select_release(P14_REAL_RELEASES.as_bytes(), UpdateChannel::Stable, &same).unwrap(), None);
}

/// Switching from `prerelease` to `stable` withdraws an offered prerelease at once; the next
/// check offers the newest stable release (announced, since it is a new version).
#[test]
fn p14_switching_to_stable_withdraws_a_prerelease() {
    let env = Env::new("p14-channel");
    env.serve(&[("v0.3.0-rc.1", true), ("v0.2.1", false)], b"msi");
    let prerelease = UpdateConfig { channel: UpdateChannel::Prerelease, ..UpdateConfig::default() };
    let mut u = env.updater_with("0.2.0", prerelease);
    u.check();
    assert_eq!(env.notices(), vec![notice(Some("0.3.0-rc.1"), true)]);
    u.configure(UpdateConfig::default());
    assert_eq!(env.notices(), vec![notice(None, false)]);
    assert_eq!(lock(&u.shared).available, None);
    // Due again at once (after the start delay); no ETag of the other channel is sent.
    assert_eq!(u.next_due(START), Some(START + STARTUP_DELAY_SECS));
    u.check();
    assert_eq!(env.http.requests().last().map(|r| r.etag.clone()), Some(None));
    assert_eq!(env.notices(), vec![notice(Some("0.2.1"), true)]);
}

/// After an upgrade to the offered version, the saved offer is dropped at the start and an
/// unchanged list ("304") offers nothing.
#[test]
fn p14_after_the_upgrade_a_304_offers_nothing() {
    let env = Env::new("p14-upgrade");
    env.serve(&[("v0.2.1", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.check();
    drop(u);
    env.notices();
    env.http.answer(RELEASES_API_URL, 304, b"", Some("\"etag-1\""));
    let mut u = env.updater("0.2.1");
    assert!(env.notices().is_empty(), "no stale tray entry after the upgrade");
    u.check();
    let s = lock(&u.shared).clone();
    assert_eq!((s.available, s.last_error), (None, None));
    assert_eq!(env.http.requests().last().and_then(|r| r.etag.clone()).as_deref(), Some("\"etag-1\""));
}

/// P14-H1 (review of phase 14, attempt 1): `update.json` lies in the user's data folder, which every unelevated process of the
/// user can write. The release read from it is used as it is: its download addresses are not
/// checked against `DOWNLOAD_PREFIX` again and its file name is joined to the download folder
/// unchecked. Desired: a saved release that `select_release` would not have produced is dropped.
#[test]
fn p14_a_saved_release_is_checked_again() {
    let env = Env::new("p14-saved");
    let data = b"not the real installer";
    env.http.answer("https://evil.example/x.msi", 200, data, None);
    let sums = format!("{}  ..\\evil.msi\n", hex(&Sha256::digest(data)));
    env.http.answer("https://evil.example/sums", 200, sums.as_bytes(), None);
    let saved = SavedState {
        version: STATE_VERSION,
        release: Some(ReleaseInfo {
            version: "9.9.9".into(),
            tag: "v9.9.9".into(),
            name: "Tessera 9.9.9".into(),
            page: "C:\\Windows\\System32\\calc.exe".into(),
            installer: "..\\evil.msi".into(),
            installer_url: "https://evil.example/x.msi".into(),
            installer_size: data.len() as u64,
            checksums_url: "https://evil.example/sums".into(),
            ..ReleaseInfo::default()
        }),
        ..SavedState::default()
    };
    std::fs::write(env.dir.join("update.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
    let mut u = env.updater("0.2.0");
    // What `tesserac update install --yes` (or any client of the pipe) sends.
    u.install(Some("9.9.9".into()));
    let foreign: Vec<String> = env
        .http
        .requests()
        .into_iter()
        .map(|r| r.url)
        .filter(|url| !url.starts_with(DOWNLOAD_PREFIX) && !url.starts_with(ASSET_API_PREFIX))
        .collect();
    let installs: Vec<PathBuf> = env.system.0.lock().unwrap().installs.iter().map(|(p, _, _)| p.clone()).collect();
    assert!(
        foreign.is_empty() && installs.is_empty(),
        "requests outside the release downloads: {foreign:?}; installed: {installs:?}"
    );
}

/// P14-N2: two confirmations sent before the update thread took the first (a double click,
/// two clients) run the download and the installer twice: after the first run was cancelled at
/// the administrator prompt, the second asks again. Desired: one installation per confirmation
/// that finds the thread idle.
#[test]
fn p14_two_quick_confirmations_install_once() {
    let env = Env::new("p14-twice");
    env.serve(&[("v0.2.1", false)], b"msi");
    env.system.0.lock().unwrap().exit_code = MSI_CANCELLED;
    let handle = spawn(
        Box::new(env.http.clone()),
        Box::new(env.clock.clone()),
        Box::new(env.system.clone()),
        env.paths(),
        UpdateConfig { enabled: false, ..UpdateConfig::default() },
        "0.2.0",
        Box::new(|_| {}),
    )
    .unwrap();
    handle.check().unwrap();
    for _ in 0..500 {
        let s = handle.status();
        if s.checks == 1 && s.activity == UpdateActivity::Idle {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // The second request arrives while the first is still running: the update thread cannot
    // finish it while the test holds the fake system. Without that, a fast runner finished the
    // first (cancelled) installation before the second request, which then rightly found the
    // thread idle and installed again.
    let busy = env.system.0.lock().unwrap();
    assert!(handle.install("0.2.1").is_ok());
    std::thread::sleep(Duration::from_millis(300));
    let second = handle.install("0.2.1");
    drop(busy);
    std::thread::sleep(Duration::from_millis(500));
    let installs = env.system.0.lock().unwrap().installs.len();
    assert!(second.is_err() || installs == 1, "second request: {second:?}, installer runs: {installs}");
}

/// A confirmation counts once: `installs` grows by one per request, also for a refused one,
/// and the error of an earlier attempt is not reported for a later confirmation.
#[test]
fn installation_requests_are_counted() {
    let env = Env::new("installs");
    env.serve(&[("v0.2.1", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.install(Some("0.2.1".into()));
    assert_eq!(lock(&u.shared).installs, 1);
    u.check();
    env.system.0.lock().unwrap().exit_code = MSI_CANCELLED;
    u.install(Some("0.2.1".into()));
    let s = lock(&u.shared).clone();
    assert_eq!((s.installs, s.install_error.as_deref()), (2, Some("the installation was cancelled")));
    env.system.0.lock().unwrap().exit_code = 0;
    u.install(Some("0.2.1".into()));
    let s = lock(&u.shared).clone();
    assert_eq!((s.installs, s.install_error), (3, None));
}

/// A private or renamed repository is named as such.
#[test]
fn a_missing_repository_is_explained() {
    let env = Env::new("404");
    env.http.answer(RELEASES_API_URL, 404, b"{\"message\":\"Not Found\"}", None);
    let mut u = env.updater("0.2.0");
    u.check();
    let error = lock(&u.shared).last_error.clone().unwrap_or_default();
    assert!(error.contains("404") && error.contains("private") && error.contains(CREDENTIAL), "{error}");
    assert!(error.contains("apps/extern/github/latinum-releases-read#TOKEN"), "the Vault source: {error}");
    assert!(!lock(&u.shared).token);
}

/// With a token in the credential manager, the release list and the files are asked for with
/// it, at GitHub's API only and without following redirects; the redirect to GitHub's storage is
/// followed without it.
#[test]
fn the_token_is_sent_to_githubs_api_only() {
    let env = Env::new("token");
    env.system.0.lock().unwrap().token = Some("github_pat_11SECRET".into());
    env.serve(&[("v0.2.1", false)], b"the installer");
    let mut u = env.updater("0.2.0");
    u.check();
    assert!(lock(&u.shared).token, "the status says that a token is used");
    u.install(Some("0.2.1".into()));
    assert_eq!(env.system.0.lock().unwrap().installs.len(), 1);
    let requests = env.http.requests();
    let urls: Vec<&str> = requests.iter().map(|r| r.url.as_str()).collect();
    let (msi, sums) = asset_ids("v0.2.1");
    assert_eq!(
        urls,
        [
            RELEASES_API_URL.to_owned(),
            format!("{ASSET_API_PREFIX}{sums}"),
            storage(&sums),
            format!("{ASSET_API_PREFIX}{msi}"),
            storage(&msi),
        ]
    );
    for r in &requests {
        let api = r.url.starts_with("https://api.github.com/");
        assert_eq!(r.token.is_some(), api, "token only to the API: {}", r.url);
        assert!(r.no_redirects, "redirects are followed by the updater: {}", r.url);
    }
    assert_eq!(requests[0].accept, Some("application/vnd.github+json"));
    assert_eq!(requests[1].accept, Some("application/octet-stream"));
    assert_eq!(requests[2].accept, None);
    // The token is neither saved nor shown.
    let saved = std::fs::read_to_string(env.dir.join("update.json")).unwrap();
    assert!(!saved.contains("SECRET") && !format!("{:?}", lock(&u.shared)).contains("SECRET"));
}

/// Without a token, the same requests go out without one (a public repository).
#[test]
fn without_a_token_github_is_asked_anonymously() {
    let env = Env::new("anonymous");
    env.serve(&[("v0.2.1", false)], b"the installer");
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    assert_eq!(env.system.0.lock().unwrap().installs.len(), 1);
    assert!(env.http.requests().iter().all(|r| r.token.is_none()));
    assert!(!lock(&u.shared).token);
}

/// A redirect away from GitHub's storage is not followed, and nothing is installed.
#[test]
fn downloads_are_not_redirected_elsewhere() {
    let env = Env::new("redirect");
    env.system.0.lock().unwrap().token = Some("ghp_token".into());
    env.serve(&[("v0.2.1", false)], b"the installer");
    let (msi, _) = asset_ids("v0.2.1");
    env.http.redirect(&format!("{ASSET_API_PREFIX}{msi}"), "https://evil.example/Tessera-0.2.1-windows-x64.msi");
    env.http.answer("https://evil.example/Tessera-0.2.1-windows-x64.msi", 200, b"the installer", None);
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
    let error = lock(&u.shared).install_error.clone().unwrap_or_default();
    assert!(error.contains("evil.example") && error.contains("not GitHub's storage"), "{error}");
    assert!(!env.http.requests().iter().any(|r| r.url.contains("evil.example")));
    // A redirect without a target is refused as well.
    env.http.answer(&format!("{ASSET_API_PREFIX}{msi}"), 302, b"", None);
    u.install(Some("0.2.1".into()));
    assert!(lock(&u.shared).install_error.as_deref().is_some_and(|e| e.contains("not GitHub's storage")));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
}

/// GitHub's answers to a token are explained: refused (401), no access (404).
#[test]
fn a_refused_token_is_explained() {
    let env = Env::new("token-refused");
    env.system.0.lock().unwrap().token = Some("ghp_expired".into());
    env.http.answer(RELEASES_API_URL, 401, b"{\"message\":\"Bad credentials\"}", None);
    let mut u = env.updater("0.2.0");
    u.check();
    let error = lock(&u.shared).last_error.clone().unwrap_or_default();
    assert!(error.contains("401") && error.contains("invalid or expired") && error.contains(CREDENTIAL), "{error}");
    env.http.answer(RELEASES_API_URL, 404, b"{\"message\":\"Not Found\"}", None);
    u.check();
    let error = lock(&u.shared).last_error.clone().unwrap_or_default();
    assert!(error.contains("404") && error.contains("no access"), "{error}");
    assert!(lock(&u.shared).token);
}

/// A saved release of a version before the API addresses is dropped together with the ETag: the
/// next check gets the whole list instead of a "304 Not Modified" that would offer nothing.
#[test]
fn a_saved_release_without_api_addresses_is_asked_for_again() {
    let env = Env::new("old-state");
    env.serve(&[("v0.2.1", false)], b"msi");
    let mut u = env.updater("0.2.0");
    u.check();
    drop(u);
    let _ = env.notices();
    let path = env.dir.join("update.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    state["release"]["installer_asset"] = "".into();
    std::fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut u = env.updater("0.2.0");
    assert_eq!(lock(&u.shared).available, None);
    u.check();
    assert_eq!(env.http.requests().last().map(|r| r.etag.clone()), Some(None), "asked without the ETag");
    assert_eq!(lock(&u.shared).available.as_ref().map(|r| r.version.as_str()), Some("0.2.1"));
}

/// P14v2-M1: an elevated Tessera keeps the installer in the folder the system names (only
/// administrators can change it) and the log elsewhere; it neither writes nor deletes in the
/// user's download folder.
#[test]
fn the_system_chooses_the_folders() {
    let env = Env::new("folders");
    env.serve(&[("v0.2.1", false)], b"msi");
    let admin = env.dir.join("admin-only");
    let logs = env.dir.join("temp");
    std::fs::create_dir_all(&logs).unwrap();
    let user = env.dir.join("updates");
    std::fs::create_dir_all(&user).unwrap();
    std::fs::write(user.join("Tessera-0.1.0-windows-x64.msi"), b"old").unwrap();
    env.system.0.lock().unwrap().folders = Some(Ok((admin.clone(), logs.clone())));
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    let os = env.system.0.lock().unwrap();
    let [(msi, log, _)] = os.installs.as_slice() else { panic!("{}", os.installs.len()) };
    assert_eq!(msi, &admin.join("Tessera-0.2.1-windows-x64.msi"));
    assert_eq!(log, &logs.join("install-0.2.1.log"));
    assert!(user.join("Tessera-0.1.0-windows-x64.msi").exists(), "nothing deleted in the user's folder");
    drop(os);
    // A folder that cannot be used is an error, not a fallback to the user's folder.
    env.system.0.lock().unwrap().folders = Some(Err("not protected".into()));
    u.install(Some("0.2.1".into()));
    assert_eq!(lock(&u.shared).install_error.as_deref(), Some("not protected"));
    assert_eq!(env.system.0.lock().unwrap().installs.len(), 1);
}

// Tests of the review of phase 14, attempt 2 (`review-tests/phase-14-attempt-2.rs`). Its test of
// P14v2-M1 ran the updater with the user's rights, where following a junction gains nothing; the
// fix is covered by `the_system_chooses_the_folders` here and
// `win::update::tests::junctions_are_not_protected_folders`.

/// P14-H1 (fix): the verified installer is held open with read-only sharing. While it is open,
/// neither the file nor its folder nor the data folder above can be renamed, so the path
/// handed to msiexec keeps naming the verified file.
#[cfg(windows)]
#[test]
fn p14v2_the_locked_installer_cannot_be_moved_away() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let env = Env::new("p14v2-lock");
    let updates = env.dir.join("updates");
    std::fs::create_dir_all(&updates).unwrap();
    let msi = updates.join("Tessera-0.2.1-windows-x64.msi");
    std::fs::write(&msi, b"installer").unwrap();
    let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&msi).unwrap();
    assert!(std::fs::rename(&msi, updates.join("other.msi")).is_err(), "file renamed");
    assert!(std::fs::rename(&updates, env.dir.join("moved")).is_err(), "folder renamed");
    let parent = env.dir.with_file_name(format!("{}-moved", env.dir.file_name().unwrap().to_string_lossy()));
    assert!(std::fs::rename(&env.dir, &parent).is_err(), "data folder renamed");
    // Reading stays possible (msiexec only reads the package).
    let mut copy = std::fs::OpenOptions::new().read(true).share_mode(1 | 2 | 4).open(&msi);
    assert!(copy.as_mut().is_ok(), "{copy:?}");
    drop(lock);
}

/// P14-N1 (fix): while an installation request is queued, a check is refused too, and a second
/// confirmation does not reach the thread.
#[test]
fn p14v2_a_queued_installation_blocks_other_requests() {
    let env = Env::new("p14v2-queued");
    env.serve(&[("v0.2.1", false)], b"msi");
    let handle = spawn(
        Box::new(env.http.clone()),
        Box::new(env.clock.clone()),
        Box::new(env.system.clone()),
        env.paths(),
        UpdateConfig { enabled: false, ..UpdateConfig::default() },
        "0.2.0",
        Box::new(|_| {}),
    )
    .unwrap();
    handle.check().unwrap();
    for _ in 0..500 {
        let s = handle.status();
        if s.checks == 1 && s.activity == UpdateActivity::Idle {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let before = handle.status().installs;
    handle.install("0.2.1").unwrap();
    let check = handle.check();
    let ask = handle.ask();
    for _ in 0..500 {
        if handle.status().installs > before {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let s = handle.status();
    assert_eq!(s.installs, before + 1, "{s:?}");
    assert_eq!(env.system.0.lock().unwrap().installs.len(), 1);
    // Either refused (still queued) or accepted after the installation finished.
    if let Err(e) = &check {
        assert!(e.contains("being installed"), "{e}");
    }
    if let Err(e) = &ask {
        assert!(e.contains("being installed") || e.contains("no update"), "{e}");
    }
}

// Tests of the review of phase 14, attempt 4 (`review-tests/phase-14-attempt-4.rs`), with the
// two tests of P14v4-N1 and N2 changed to the behaviour after the fix.

/// GitHub's documentation: clients of "Get a release asset" must handle a 200 as well as a 302.
/// The file itself, answered by the API, is installed, and no storage address is asked for.
#[test]
fn p14v4_ok_the_api_may_answer_with_the_file_itself() {
    let env = Env::new("p14v4-direct");
    env.system.0.lock().unwrap().token = Some("ghp_review".into());
    let data = b"the installer";
    env.serve(&[("v0.2.1", false)], data);
    let (msi, sums) = asset_ids("v0.2.1");
    env.http.answer(&format!("{ASSET_API_PREFIX}{msi}"), 200, data, None);
    let list = format!("{}  {}\n", hex(&Sha256::digest(data)), installer_name("0.2.1"));
    env.http.answer(&format!("{ASSET_API_PREFIX}{sums}"), 200, list.as_bytes(), None);
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    assert_eq!(env.system.0.lock().unwrap().installs.len(), 1, "{:?}", lock(&u.shared).install_error);
    assert!(!env.http.requests().iter().any(|r| r.url.contains("githubusercontent")));
}

/// The storage address must answer with the file: a second redirect is not followed.
#[test]
fn p14v4_ok_a_second_redirect_is_not_followed() {
    let env = Env::new("p14v4-second");
    env.system.0.lock().unwrap().token = Some("ghp_review".into());
    env.serve(&[("v0.2.1", false)], b"the installer");
    let (msi, _) = asset_ids("v0.2.1");
    env.http.redirect(&storage(&msi), "https://evil.example/Tessera-0.2.1-windows-x64.msi");
    env.http.answer("https://evil.example/Tessera-0.2.1-windows-x64.msi", 200, b"the installer", None);
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
    let error = lock(&u.shared).install_error.clone().unwrap_or_default();
    assert!(error.contains("status 302"), "{error}");
    assert!(!env.http.requests().iter().any(|r| r.url.contains("evil.example")));
}

/// The asset numbers are not tied to the tag. A state file that every process of the user can
/// write names the installer of an older release for the newest version: the checksum file of the
/// newest release does not match it, nothing is installed.
#[test]
fn p14v4_ok_a_swapped_installer_number_is_not_installed() {
    let env = Env::new("p14v4-swap-msi");
    env.serve(&[("v0.2.1", false), ("v0.3.0", false)], b"the new installer");
    let (old_msi, _) = asset_ids("v0.2.1");
    env.http.answer(&storage(&old_msi), 200, b"the old installer", None);
    let mut u = env.updater("0.2.0");
    u.check();
    assert_eq!(lock(&u.shared).available.as_ref().map(|r| r.version.clone()).as_deref(), Some("0.3.0"));
    drop(u);
    let path = env.dir.join("update.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    state["release"]["installer_asset"] = format!("{ASSET_API_PREFIX}{old_msi}").into();
    state["release"]["installer_size"] = 0.into();
    std::fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut u = env.updater("0.2.0");
    assert!(lock(&u.shared).available.is_some(), "the edited release still counts as genuine");
    u.install(Some("0.3.0".into()));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
    let error = lock(&u.shared).install_error.clone().unwrap_or_default();
    assert!(error.contains("does not match its checksum"), "{error}");
}

/// The same with the checksum file of an older release: it lists no checksum for the installer
/// name of the newer version.
#[test]
fn p14v4_ok_a_swapped_checksum_number_is_not_used() {
    let env = Env::new("p14v4-swap-sums");
    env.serve(&[("v0.2.1", false), ("v0.3.0", false)], b"the installer");
    let (_, old_sums) = asset_ids("v0.2.1");
    let mut u = env.updater("0.2.0");
    u.check();
    drop(u);
    let path = env.dir.join("update.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    state["release"]["checksums_asset"] = format!("{ASSET_API_PREFIX}{old_sums}").into();
    std::fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut u = env.updater("0.2.0");
    u.install(Some("0.3.0".into()));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
    let error = lock(&u.shared).install_error.clone().unwrap_or_default();
    assert!(error.contains("lists no checksum for Tessera-0.3.0-windows-x64.msi"), "{error}");
}

/// The token does not show in the `Debug` of a request, the status or the state file.
#[test]
fn p14v4_ok_requests_do_not_show_the_token() {
    let r = HttpRequest { token: Token::parse("ghp_REVIEWSECRET"), ..HttpRequest::default() };
    assert!(!format!("{r:?}").contains("REVIEWSECRET"));
    // A host in other letter case gets no token (fail closed).
    let r = HttpRequest { token: Token::parse("ghp_x"), no_redirects: true, ..HttpRequest::default() };
    assert!(crate::community::request_headers(&r, "API.github.com").is_err());
}

/// Odd `Location` values are refused.
#[test]
fn p14v4_ok_odd_locations_are_refused() {
    use tessera_config::update::is_storage_redirect;
    for bad in [
        "https://objects.githubusercontent.com\\@evil.example/x",
        "https://objects.githubusercontent.com?@evil.example",
        "https://objects.githubusercontent.com?x",
        "https://objects.githubusercontent.com./x",
        "https://OBJECTS.GITHUBUSERCONTENT.COM/x",
        "https://objects.githubusercontent.com:443@evil.example/",
        "https://objects.githubusercontent.com/x\r\nX-Injected: 1",
        "https://objects.githubusercontent.com:0/x",
        "//objects.githubusercontent.com/x",
    ] {
        assert!(!is_storage_redirect(bad), "{bad}");
    }
    // Harmless: the IPv6 brackets around a host name give the same host.
    assert!(is_storage_redirect("https://[objects.githubusercontent.com]/x"));
}

/// P14v4-N1: a refused download of a file explains the token like a refused check does.
#[test]
fn p14v4_a_refused_file_download_explains_the_token() {
    let env = Env::new("p14v4-asset-401");
    env.system.0.lock().unwrap().token = Some("ghp_review".into());
    env.serve(&[("v0.2.1", false)], b"the installer");
    let (_, sums) = asset_ids("v0.2.1");
    env.http.answer(&format!("{ASSET_API_PREFIX}{sums}"), 401, b"{\"message\":\"Bad credentials\"}", None);
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    let error = lock(&u.shared).install_error.clone().unwrap_or_default();
    assert!(
        error.contains("status 401") && error.contains(CREDENTIAL) && error.contains("invalid or expired"),
        "{error}"
    );
    assert!(env.system.0.lock().unwrap().installs.is_empty());
}

/// P14v4-N1: a file the token cannot read (404) names the file, the repository and the
/// credential; without a token the message says how to store one.
#[test]
fn p14v4_a_file_the_token_cannot_read_is_explained() {
    for (token, expected) in [(Some("ghp_review"), "has no access to"), (None, "store a token")] {
        let env = Env::new("p14v4-asset-404");
        env.system.0.lock().unwrap().token = token.map(Into::into);
        env.serve(&[("v0.2.1", false)], b"the installer");
        let (msi, _) = asset_ids("v0.2.1");
        env.http.answer(&format!("{ASSET_API_PREFIX}{msi}"), 404, b"{\"message\":\"Not Found\"}", None);
        let mut u = env.updater("0.2.0");
        u.check();
        u.install(Some("0.2.1".into()));
        let error = lock(&u.shared).install_error.clone().unwrap_or_default();
        assert!(error.contains(&installer_name("0.2.1")) && error.contains("status 404"), "{error}");
        assert!(error.contains(CREDENTIAL) && error.contains(expected), "{token:?}: {error}");
        assert!(env.system.0.lock().unwrap().installs.is_empty());
    }
}

/// P14v4-N2: GitHub answers the API of a renamed or transferred repository with a redirect to
/// the new address. It is not followed (the releases there would not pass the checks); the
/// check says that the repository moved and where to download by hand.
#[test]
fn p14v4_a_moved_repository_is_explained() {
    for status in [301, 302, 307, 308] {
        let env = Env::new("p14v4-moved");
        env.system.0.lock().unwrap().token = Some("ghp_review".into());
        let response = HttpResponse {
            status,
            location: Some("https://api.github.com/repositories/1/releases".into()),
            ..HttpResponse::default()
        };
        env.http.0.lock().unwrap().responses.insert(RELEASES_API_URL.to_owned(), Ok(response));
        let mut u = env.updater("0.2.0");
        u.check();
        let error = lock(&u.shared).last_error.clone().unwrap_or_default();
        assert!(error.contains("renamed or moved") && error.contains(RELEASES_PAGE), "{error}");
        assert_eq!(env.http.requests().len(), 1, "the redirect was followed");
    }
}

/// P14v4-N2: a file whose API address is redirected within the API (the repository moved after
/// the check) is not downloaded, and the error says that the repository moved.
#[test]
fn p14v4_a_file_redirected_within_the_api_is_not_followed() {
    let env = Env::new("p14v4-moved-file");
    env.system.0.lock().unwrap().token = Some("ghp_review".into());
    env.serve(&[("v0.2.1", false)], b"the installer");
    let (_, sums) = asset_ids("v0.2.1");
    let moved = format!("https://api.github.com/repositories/1/releases/assets/{sums}");
    env.http.redirect(&format!("{ASSET_API_PREFIX}{sums}"), &moved);
    env.http.answer(&moved, 200, b"", None);
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    let error = lock(&u.shared).install_error.clone().unwrap_or_default();
    assert!(error.contains("renamed or moved"), "{error}");
    assert!(!env.http.requests().iter().any(|r| r.url == moved));
    assert!(env.system.0.lock().unwrap().installs.is_empty());
}

// Code review of the pull request (28.11.2026).

/// After a restart the status says that a token is stored before the first check of this run,
/// instead of telling the user to store one.
#[test]
fn the_status_shows_the_token_before_the_first_check() {
    let env = Env::new("token-at-start");
    env.system.0.lock().unwrap().token = Some("github_pat_11SECRET".into());
    let u = env.updater("0.2.0");
    assert!(lock(&u.shared).token);
    assert!(env.http.requests().is_empty(), "nothing was asked yet");
}

/// A 401 without a token asks for one instead of calling a missing token invalid.
#[test]
fn a_401_without_a_token_asks_for_one() {
    let env = Env::new("401-anonymous");
    env.http.answer(RELEASES_API_URL, 401, b"{\"message\":\"Requires authentication\"}", None);
    let mut u = env.updater("0.2.0");
    u.check();
    let error = lock(&u.shared).last_error.clone().unwrap_or_default();
    assert!(error.contains("store a token") && error.contains(CREDENTIAL), "{error}");
    assert!(error.contains("apps/extern/github/latinum-releases-read#TOKEN"), "the Vault source: {error}");
    assert!(!error.contains("invalid or expired"), "{error}");
}
