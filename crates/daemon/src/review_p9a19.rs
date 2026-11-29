//! Review tests of phase 9 (addendum "credentials from standard paths"), attempt 19: the writer
//! of the app list (P9v18-N2).
//!
//! Written by the independent reviewer against commit `d534e8a`; product code unchanged.
//! Adoption: as `crates/daemon/src/review_p9a19.rs`, hooked into `credential_list.rs` with
//! `#[cfg(test)] #[path = "review_p9a19.rs"] mod review_p9a19;` (it uses the private
//! `with_retry` and fields).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;

fn blocked(test: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("tessera-review-p9a19-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let blocker = dir.join("Latinum");
    std::fs::write(&blocker, b"in the way").unwrap();
    let path = blocker.join("credentials").join("tessera.json");
    (dir, blocker, path)
}

fn holds(path: &std::path::Path, bytes: &[u8], within: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < within {
        if std::fs::read(path).ok().as_deref() == Some(bytes) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn gatus() -> Config {
    tessera_config::parse_str(
        "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://g.example.internal\"\n",
        "review",
    )
    .unwrap()
}

/// After the later attempt failed too, nothing is tried again until the next publication
/// (no loop), and that publication writes the same content.
#[test]
fn no_loop_of_attempts() {
    let (dir, blocker, path) = blocked("noloop");
    let mut list = CredentialList::with_retry(
        CredentialListOptions { path: path.clone(), german: false },
        Duration::from_millis(300),
    );
    let config = Config::default();
    let (bytes, _) = CredentialList::build(&config, false);
    list.publish(&config);
    // First write (two attempts, 250 ms apart), pause 300 ms, later write (two attempts).
    std::thread::sleep(Duration::from_millis(1600));
    assert!(!path.exists());
    assert_eq!(*list.written.lock().unwrap(), None);
    std::fs::remove_file(&blocker).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!path.exists(), "no attempt without a publication after the later one failed");
    list.publish(&config);
    assert!(holds(&path, &bytes, Duration::from_secs(5)), "the next publication writes it");
    drop(list);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A newer list that comes during the pause is written at once (the failed one is dropped).
#[test]
fn a_newer_list_during_the_pause_wins() {
    let (dir, blocker, path) = blocked("newer");
    let mut list = CredentialList::with_retry(
        CredentialListOptions { path: path.clone(), german: false },
        Duration::from_secs(600),
    );
    list.publish(&Config::default());
    std::thread::sleep(Duration::from_millis(700));
    assert!(!path.exists());
    std::fs::remove_file(&blocker).unwrap();
    let b = gatus();
    let (bytes_b, _) = CredentialList::build(&b, false);
    list.publish(&b);
    assert!(holds(&path, &bytes_b, Duration::from_secs(3)), "written at once, not after the pause");
    let start = Instant::now();
    while list.written.lock().unwrap().as_deref() != Some(bytes_b.as_slice()) {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(10));
    }
    // Once written, the same content is not handed over again.
    list.publish(&b);
    assert_eq!(list.tx.as_ref().map(Sender::len), Some(0));
    drop(list);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same content published again while it is still being written is handed over again; that
/// is harmless (the writer finds the file unchanged) and the file ends with it.
#[test]
fn the_same_content_in_flight_is_harmless() {
    let dir = std::env::temp_dir().join(format!("tessera-review-p9a19-flight-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("tessera.json");
    let mut list = CredentialList::new(CredentialListOptions { path: path.clone(), german: true });
    let a = gatus();
    let (bytes, _) = CredentialList::build(&a, true);
    for _ in 0..5 {
        list.publish(&a);
    }
    assert!(holds(&path, &bytes, Duration::from_secs(3)));
    let start = Instant::now();
    while list.written.lock().unwrap().as_deref() != Some(bytes.as_slice()) {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(100));
    list.publish(&a);
    assert_eq!(list.tx.as_ref().map(Sender::len), Some(0));
    drop(list);
    let _ = std::fs::remove_dir_all(&dir);
}
