// Review phase 14, attempt 1 (automatic updates, commit 7fc61a2).
//
// How to run: append temporarily to the end of `crates/daemon/src/updater/tests.rs`
//     include!("../../../../review-tests/phase-14-attempt-1.rs");
// then `cargo +1.97.0 test -p tessera-daemon --lib updater::tests::p14_`.
// The tests use the fakes of that file (`Env`, `FakeHttp`, `FakeSystem`, ...).
//
// `p14_bug_*` tests describe the desired behaviour and fail on 7fc61a2 (they document findings).

/// The real release list of v0.1.0 (trimmed to the fields Tessera reads) and the real
/// `SHA256SUMS.txt` (written by the release workflow with CRLF line ends).
const P14_REAL_RELEASES: &str = r#"[{"tag_name":"v0.1.0","name":"Tessera 0.1.0","body":"First release","draft":false,
"prerelease":false,"html_url":"https://github.com/axelcypher/tessera-wm/releases/tag/v0.1.0",
"published_at":"2026-11-04T12:00:00Z","assets":[
{"name":"SHA256SUMS.txt","size":294,"browser_download_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.1.0/SHA256SUMS.txt"},
{"name":"Tessera-0.1.0-windows-x64.msi","size":17240064,"browser_download_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.1.0/Tessera-0.1.0-windows-x64.msi"},
{"name":"Tessera-0.1.0-windows-x64.wixpdb","size":14594,"browser_download_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.1.0/Tessera-0.1.0-windows-x64.wixpdb"},
{"name":"Tessera-0.1.0-windows-x64.zip","size":21273513,"browser_download_url":"https://github.com/axelcypher/tessera-wm/releases/download/v0.1.0/Tessera-0.1.0-windows-x64.zip"}]}]"#;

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

/// P14-H1: `update.json` lies in the user's data folder, which every unelevated process of the
/// user can write. The release read from it is used as it is: its download addresses are not
/// checked against `DOWNLOAD_PREFIX` again and its file name is joined to the download folder
/// unchecked. Desired: a saved release that `select_release` would not have produced is dropped.
#[test]
fn p14_bug_a_saved_release_is_checked_again() {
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
        .filter(|url| !url.starts_with(tessera_config::update::DOWNLOAD_PREFIX))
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
fn p14_bug_two_quick_confirmations_install_once() {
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
    assert!(handle.install("0.2.1").is_ok());
    let second = handle.install("0.2.1");
    std::thread::sleep(Duration::from_millis(500));
    let installs = env.system.0.lock().unwrap().installs.len();
    assert!(second.is_err() || installs == 1, "second request: {second:?}, installer runs: {installs}");
}
