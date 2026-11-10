use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use tessera_config::update::{DOWNLOAD_PREFIX, installer_name};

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
        let response = HttpResponse { status, etag: etag.map(str::to_owned), last_modified: None, body: body.to_vec() };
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
    fn install(&mut self, msi: &Path, log: &Path) -> Result<i32, String> {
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
    /// installer `data` and a checksum file that matches it.
    fn serve(&self, releases: &[(&str, bool)], data: &[u8]) {
        let list: Vec<serde_json::Value> = releases
            .iter()
            .map(|(tag, prerelease)| {
                let version = tag.trim_start_matches('v');
                let base = format!("{DOWNLOAD_PREFIX}{tag}/");
                let msi = installer_name(version);
                self.http.answer(&format!("{base}{msi}"), 200, data, None);
                let sums = format!("{}  {msi}\n", hex(&Sha256::digest(data)));
                self.http.answer(&format!("{base}SHA256SUMS.txt"), 200, sums.as_bytes(), None);
                serde_json::json!({
                    "tag_name": tag, "name": format!("Tessera {version}"), "body": "What changed",
                    "prerelease": prerelease, "html_url": format!("https://github.com/axelcypher/tessera-wm/releases/tag/{tag}"),
                    "assets": [
                        {"name": msi, "browser_download_url": format!("{base}{msi}"), "size": data.len()},
                        {"name": "SHA256SUMS.txt", "browser_download_url": format!("{base}SHA256SUMS.txt"), "size": 1},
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
    let url = format!("{DOWNLOAD_PREFIX}v0.2.1/Tessera-0.2.1-windows-x64.msi");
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
    env.http.answer(&format!("{DOWNLOAD_PREFIX}v0.2.1/SHA256SUMS.txt"), 200, b"", None);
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
