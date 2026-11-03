//! Reviewer test, phase 7, attempt 4 (P7v3-N3 fix, `2a76c80`): the whole build on a network
//! path, crate *and* `OUT_DIR` (a target directory on the share), so that `rc.exe` writes the
//! `.res` to a UNC path and the link argument is a UNC path. `\\localhost\c$` stands in for the
//! share. Run as an integration test of `tessera-build` (Windows MSVC only):
//!
//! ```text
//! copy review-tests/phase-7-attempt-4-build.rs crates/build/tests/review_p7a4.rs
//! cargo +1.97.0 test -p tessera-build --test review_p7a4 -- --nocapture
//! ```
//!
//! Writes only below the temp directory; runs `reg query` (read) and `rc.exe`.

#![cfg(all(windows, target_env = "msvc"))]
#![allow(unsafe_code, clippy::unwrap_used, clippy::expect_used, clippy::print_stdout, missing_docs)]

use std::path::PathBuf;

fn set(name: &str, value: impl AsRef<std::ffi::OsStr>) {
    // SAFETY: the only test in this binary; nothing reads the environment concurrently.
    unsafe { std::env::set_var(name, value) };
}

#[test]
fn crate_and_out_dir_on_a_network_path() {
    let root = std::env::temp_dir().join(format!("tessera-review-p7a4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let manifest = root.join("crates").join("build");
    std::fs::create_dir_all(&manifest).unwrap();
    std::fs::create_dir_all(root.join("packaging")).unwrap();
    std::fs::create_dir_all(root.join("out")).unwrap();
    let ico = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packaging/tessera.ico");
    std::fs::copy(ico, root.join("packaging").join("tessera.ico")).unwrap();
    let local = root.to_string_lossy().into_owned();
    let Some(rest) = local.strip_prefix(r"C:\") else {
        println!("temp directory not on C:, skipped");
        return;
    };
    let unc = PathBuf::from(format!(r"\\localhost\c$\{rest}"));
    if !unc.exists() {
        println!("\\\\localhost\\c$ not accessible, skipped");
        return;
    }
    set("CARGO_CFG_TARGET_OS", "windows");
    set("CARGO_CFG_TARGET_ENV", "msvc");
    set("HOST", "x86_64-pc-windows-msvc");
    set("TARGET", "x86_64-pc-windows-msvc");
    set("CARGO_MANIFEST_DIR", unc.join("crates").join("build"));
    set("CARGO_PKG_VERSION", "0.1.0");
    set("OUT_DIR", unc.join("out"));
    // SAFETY: as in `set`.
    unsafe {
        std::env::remove_var("TESSERA_RC");
        std::env::remove_var("WindowsSdkVerBinPath");
        std::env::remove_var("TESSERA_BUILD_NUMBER");
    }
    let result = tessera_build::windows_resource("tessera-unc", "x");
    println!("UNC crate and OUT_DIR: {result:?}");
    let res = root.join("out").join("tessera-unc.res");
    let size = std::fs::metadata(&res).map(|m| m.len()).unwrap_or(0);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(result, Ok(()));
    assert!(size > 1000, "the .res with the icon was written to the share ({size} bytes)");
}
