//! Review phase 7, attempt 7 (`docs/reviews/phase-7-attempt-7.md`): the build number in `pong`
//! and in the updater's dialog (`ea8149b`).
//!
//! To run: copy to `crates/daemon/src/updater/review_p7a7.rs`, add
//! `#[cfg(test)] mod review_p7a7;` at the end of `crates/daemon/src/updater.rs`, then
//! `cargo test -j 2 -p tessera-daemon --lib review_p7a7` and once more with
//! `TESSERA_BUILD_NUMBER=25` set. Remove both afterwards.

use std::sync::atomic::{AtomicU64, Ordering};

use tessera_config::update::{DOWNLOAD_PREFIX, installer_name};
use tessera_ipc::{PROTOCOL_VERSION, Response};

use super::*;
use crate::community::HttpResponse;

#[derive(Clone, Default)]
struct Net(Arc<Mutex<std::collections::HashMap<String, HttpResponse>>>);

impl Http for Net {
    fn get(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.0.lock().unwrap().get(&request.url).cloned().ok_or_else(|| format!("no answer for {}", request.url))
    }
    fn download(
        &mut self,
        request: &HttpRequest,
        _deadline: Duration,
        _progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<HttpResponse, String> {
        self.get(request)
    }
}

struct Now(AtomicU64);

impl Clock for Now {
    fn now(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Records the `current` text the dialog gets.
#[derive(Clone, Default)]
struct Dialog(Arc<Mutex<Vec<String>>>);

impl System for Dialog {
    fn installable(&self) -> bool {
        true
    }
    fn confirm(&mut self, _release: &ReleaseInfo, current: &str, _installable: bool) -> Choice {
        self.0.lock().unwrap().push(current.to_owned());
        Choice::Later
    }
    fn open_page(&mut self, _url: &str) {}
    fn install(&mut self, _msi: &Path, _log: &Path, _sha256: &str) -> Result<i32, String> {
        Ok(0)
    }
}

fn ok(body: &[u8]) -> HttpResponse {
    HttpResponse { status: 200, etag: None, last_modified: None, body: body.to_vec() }
}

fn serve(net: &Net, tag: &str) {
    let version = tag.trim_start_matches('v');
    let base = format!("{DOWNLOAD_PREFIX}{tag}/");
    let msi = installer_name(version);
    let data = b"msi";
    let sums = format!("{}  {msi}\n", hex(&Sha256::digest(data)));
    let list = serde_json::json!([{
        "tag_name": tag, "name": format!("Tessera {version}"), "body": "x", "prerelease": false,
        "html_url": format!("https://github.com/axelcypher/tessera-wm/releases/tag/{tag}"),
        "assets": [
            {"name": msi, "browser_download_url": format!("{base}{msi}"), "size": data.len()},
            {"name": "SHA256SUMS.txt", "browser_download_url": format!("{base}SHA256SUMS.txt"), "size": 1},
        ],
    }]);
    let mut map = net.0.lock().unwrap();
    map.insert(format!("{base}{msi}"), ok(data));
    map.insert(format!("{base}SHA256SUMS.txt"), ok(sums.as_bytes()));
    map.insert(RELEASES_API_URL.to_owned(), ok(&serde_json::to_vec(&list).unwrap()));
}

fn expected(cargo: &str) -> String {
    match tessera_common::build_number() {
        Some(b) => format!("{cargo} (build {b})"),
        None => cargo.to_owned(),
    }
}

#[test]
fn ok_the_dialog_names_the_build_and_the_comparison_keeps_the_cargo_version() {
    let dir = std::env::temp_dir().join(format!("tessera-review-p7a7-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let net = Net::default();
    serve(&net, "v0.2.1");
    let dialog = Dialog::default();
    let mut u = Updater::new(
        Box::new(net.clone()),
        Box::new(Now(AtomicU64::new(1_800_000_000))),
        Box::new(dialog.clone()),
        Paths { state: dir.join("update.json"), downloads: dir.join("updates") },
        UpdateConfig::default(),
        "0.2.0",
        Arc::default(),
        Box::new(|_| {}),
    );
    u.check();
    let s = lock(&u.shared).clone();
    // The comparison and `current` keep the Cargo version; the build number is a field of its own.
    assert_eq!(s.current, "0.2.0");
    assert_eq!(s.build, tessera_common::build_number());
    assert_eq!(s.available.as_ref().map(|r| r.version.as_str()), Some("0.2.1"));
    u.install(None);
    assert_eq!(*dialog.0.lock().unwrap(), vec![expected("0.2.0")]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ok_installed_matches_display_version() {
    // The settings app and `tesserac update status` show `installed()`; the tray, `--version`
    // and `ping` show `display_version()`: both texts must agree for the running build.
    let s = UpdateStatus {
        current: env!("CARGO_PKG_VERSION").to_owned(),
        build: tessera_common::build_number(),
        ..UpdateStatus::default()
    };
    assert_eq!(s.installed(), tessera_common::display_version());
}

#[test]
fn ok_pong_is_compatible_in_both_directions() {
    // New daemon: the text with the build number, the protocol unchanged.
    let new = Response::pong(tessera_common::display_version());
    let json = serde_json::to_value(&new).unwrap();
    assert_eq!(json["status"], "pong");
    assert_eq!(json["version"], tessera_common::display_version());
    assert_eq!(json["protocol"], PROTOCOL_VERSION);
    assert_eq!(PROTOCOL_VERSION, 1, "a free-text change needs no new protocol");
    // An old client reads the same shape (version is a String there as well).
    let line = r#"{"status":"pong","version":"0.6.0 (build 25)","protocol":1}"#;
    assert_eq!(
        serde_json::from_str::<Response>(line).unwrap(),
        Response::Pong { version: "0.6.0 (build 25)".into(), protocol: 1 }
    );
    // A new client reads an old daemon's answer.
    let old = r#"{"status":"pong","version":"0.6.0","protocol":1}"#;
    assert_eq!(serde_json::from_str::<Response>(old).unwrap(), Response::pong("0.6.0"));
}
