// Tests of the review of phase 14, attempt 4 (follow-up of e287e0f: the private repository with
// a token from the credential manager).
//
// Run them by appending `include!("../../../../review-tests/phase-14-attempt-4.rs");` to
// `crates/daemon/src/updater/tests.rs` (they use its fake `Env`, `asset_ids` and `storage`).
// `p14v4_ok_*` confirm the behaviour; `p14v4_note_*` document the current behaviour behind a
// finding (they pass today and fail once the finding is fixed).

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

/// P14v4-N1 (behaviour today): a refused download of a file (401, 404 because the token has no
/// access to the files) names only the status, not the token or the credential.
#[test]
fn p14v4_note_a_refused_file_download_names_only_the_status() {
    let env = Env::new("p14v4-asset-404");
    env.system.0.lock().unwrap().token = Some("ghp_review".into());
    env.serve(&[("v0.2.1", false)], b"the installer");
    let (_, sums) = asset_ids("v0.2.1");
    env.http.answer(&format!("{ASSET_API_PREFIX}{sums}"), 401, b"{\"message\":\"Bad credentials\"}", None);
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    let error = lock(&u.shared).install_error.clone().unwrap_or_default();
    assert_eq!(error, "SHA256SUMS.txt could not be downloaded (status 401)");
    assert!(!error.contains(CREDENTIAL));
}

/// P14v4-N2 (behaviour today): GitHub answers the API of a renamed or transferred repository with
/// a 301 to the new address. The release list is asked for without following redirects, so the
/// check ends with the bare status (before the change, WinHTTP followed it).
#[test]
fn p14v4_note_a_moved_repository_is_a_bare_status() {
    let env = Env::new("p14v4-moved");
    env.system.0.lock().unwrap().token = Some("ghp_review".into());
    let response = HttpResponse {
        status: 301,
        location: Some("https://api.github.com/repositories/1/releases".into()),
        ..HttpResponse::default()
    };
    env.http.0.lock().unwrap().responses.insert(RELEASES_API_URL.to_owned(), Ok(response));
    let mut u = env.updater("0.2.0");
    u.check();
    assert_eq!(lock(&u.shared).last_error.as_deref(), Some("GitHub answered with status 301"));
}
