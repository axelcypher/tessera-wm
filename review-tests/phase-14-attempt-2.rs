// Tests of the review of phase 14, attempt 2.
//
// Run them by appending `include!("../../../../review-tests/phase-14-attempt-2.rs");` to
// `crates/daemon/src/updater/tests.rs` (they use its fakes `Env`, `spawn`, ...).
// `p14v2_bug_*` documents a finding and fails until it is fixed.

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

/// P14v2-M1: the download folder `%LOCALAPPDATA%\Tessera\updates` is writable for every
/// process of the user. A directory junction needs no privilege; when `updates` is one, an
/// elevated Tessera writes the installer (and deletes `Tessera-*.msi`/`install-*.log`) wherever
/// it points. Desired: the folder is not followed when it is a reparse point (or the installer
/// lies in a folder only administrators can write).
#[cfg(windows)]
#[test]
fn p14v2_bug_the_download_folder_is_not_followed_through_a_junction() {
    let env = Env::new("p14v2-junction");
    env.serve(&[("v0.2.1", false)], b"the installer");
    let elsewhere = env.dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("install-keep.log"), b"someone else's file").unwrap();
    let updates = env.dir.join("updates");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&updates)
        .arg(&elsewhere)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let mut u = env.updater("0.2.0");
    u.check();
    u.install(Some("0.2.1".into()));
    let written = elsewhere.join("Tessera-0.2.1-windows-x64.msi").exists();
    let deleted = !elsewhere.join("install-keep.log").exists();
    // Remove the junction before `Env` cleans up (never recurse through it).
    let _ = std::fs::remove_dir(&updates);
    assert!(!written && !deleted, "written through the junction: {written}, deleted through it: {deleted}");
}
