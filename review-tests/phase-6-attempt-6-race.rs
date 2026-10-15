//! Review of phase 6, attempt 6 (`docs/reviews/phase-6-attempt-6.md`), finding P6v6-N1: the
//! drop guard of the registry tests of `tessera-common` (`autostart.rs`, `TestKey`) deletes the
//! common parent key `Software\Tessera` when it is empty, while another test of the same process
//! may be creating its own key below it. `RegSetKeyValueW` creates a missing parent and the
//! child in separate steps, so the child can end up below a deleted parent.
//!
//! This stress test reproduces the pattern one level lower, entirely inside
//! `HKCU\Software\Tessera\Test-race-<pid>` (never the Run key), and deletes everything at the
//! end:
//! * thread X does what the guard does: create its key, delete it, and delete the parent when it
//!   is empty;
//! * thread Y does what a starting test does: write a value into its own key below the same
//!   parent (`RegistryRunKey::at(..).set`, the production code).
//!
//! ```text
//! cp review-tests/phase-6-attempt-6-race.rs crates/common/tests/review_p6a6_race.rs
//! cargo test -p tessera-common --test review_p6a6_race -- --nocapture
//! rm crates/common/tests/review_p6a6_race.rs
//! ```

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tessera_common::autostart::{RegistryRunKey, RunKey};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegDeleteKeyW, RegOpenKeyExW, RegQueryInfoKeyW,
};
use windows::core::HSTRING;

fn delete(subkey: &str) -> WIN32_ERROR {
    // SAFETY: the string outlives the call; RegDeleteKeyW refuses keys with subkeys.
    unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(subkey)) }
}

/// The number of subkeys and values (`None`: missing).
fn contents(subkey: &str) -> Option<(u32, u32)> {
    let mut key = HKEY::default();
    // SAFETY: the string outlives the call; the handle is closed below.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(subkey), None, KEY_READ, &raw mut key) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let (mut keys, mut values) = (0u32, 0u32);
    // SAFETY: `key` is open; the counts go into the two locals.
    let rc = unsafe {
        RegQueryInfoKeyW(
            key,
            None,
            None,
            None,
            Some(&raw mut keys),
            None,
            None,
            Some(&raw mut values),
            None,
            None,
            None,
            None,
        )
    };
    // SAFETY: opened above, not used afterwards.
    let _ = unsafe { RegCloseKey(key) };
    (rc == ERROR_SUCCESS).then_some((keys, values))
}

#[test]
fn guard_deleting_the_empty_parent_races_with_a_starting_test() {
    let tessera_existed = contents(r"Software\Tessera").is_some();
    let parent = format!(r"Software\Tessera\Test-race-{}", std::process::id());
    let stop = Arc::new(AtomicBool::new(false));

    let x = {
        let (parent, stop) = (parent.clone(), Arc::clone(&stop));
        std::thread::spawn(move || {
            let own = RegistryRunKey::at(format!(r"{parent}\X"));
            while !stop.load(Ordering::Relaxed) {
                let _ = own.set("v", "x");
                let _ = delete(own.subkey());
                if contents(&parent) == Some((0, 0)) {
                    let _ = delete(&parent);
                }
            }
        })
    };

    let mut failures = Vec::new();
    let rounds = 20_000;
    for i in 0..rounds {
        let key = RegistryRunKey::at(format!(r"{parent}\Y"));
        if let Err(e) = key.set("TesseraTest", r#""C:\Program Files\Tessera\tessera.exe""#) {
            failures.push(format!("round {i}: {e}"));
        }
        let _ = delete(key.subkey());
    }
    stop.store(true, Ordering::Relaxed);
    x.join().unwrap();

    // Clean up: the children, the parent, and `Software\Tessera` when this test created it.
    for child in ["X", "Y"] {
        let rc = delete(&format!(r"{parent}\{child}"));
        assert!(rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND, "{rc:?}");
    }
    let rc = delete(&parent);
    assert!(rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND, "{rc:?}");
    if !tessera_existed && contents(r"Software\Tessera") == Some((0, 0)) {
        let _ = delete(r"Software\Tessera");
    }
    assert_eq!(contents(&parent), None, "cleaned up");

    eprintln!("{} of {rounds} writes failed; first: {:?}", failures.len(), failures.first());
    assert!(failures.is_empty(), "a starting test can fail when another test's guard deletes the parent");
}
