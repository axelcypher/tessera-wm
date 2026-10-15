//! Tests of the follow-up review of phase 7, attempt 3 (`docs/reviews/phase-7-attempt-3.md`),
//! adopted from `review-tests/phase-7-attempt-3-build.rs`: `tessera-build` (version resource and
//! icon, N10) with the real resource compiler.
//!
//! Windows with the MSVC toolchain and the Windows SDK only. The scenarios set the environment
//! variables that cargo passes to build scripts and call `windows_resource` in-process; the
//! environment is process wide, so the tests hold [`ENV`] while they run. They only write below
//! the system temp directory and only run `reg query` (read) and `rc.exe` (compile into the temp
//! directory).
//!
//! * `scenarios`: `rc.exe` is found without a developer prompt (registry) and compiles the
//!   script, also with spaces and non-ASCII characters in the paths; a missing resource compiler
//!   fails the MSVC build with a clear message and only warns for GNU.
//! * `unc_paths` (was `unc_paths_bug`, finding P7v3-N3): a crate on a network path (UNC, also a
//!   mapped network drive, which `canonicalize` resolves to UNC) builds. On the reviewed commit
//!   `\\?\UNC\server\share\…` became `UNC\server\share\…` after stripping `\\?\`. Skipped when
//!   `\\localhost\c$` is not accessible.
//!
//! Changes against the reviewer's version: the [`ENV`] lock instead of `--test-threads=1`.

#![cfg(all(windows, target_env = "msvc"))]
#![allow(unsafe_code, clippy::unwrap_used, clippy::expect_used, clippy::print_stdout, missing_docs)]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Held by each test while it changes the process environment.
static ENV: Mutex<()> = Mutex::new(());

fn lock_env() -> MutexGuard<'static, ()> {
    ENV.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set(name: &str, value: impl AsRef<std::ffi::OsStr>) {
    // SAFETY: the tests that change the environment hold `ENV`; nothing else in this test
    // binary reads the environment concurrently.
    unsafe { std::env::set_var(name, value) };
}

fn unset(name: &str) {
    // SAFETY: as in `set`.
    unsafe { std::env::remove_var(name) };
}

/// A fake crate layout `<root>/crates/build` with `<root>/packaging/tessera.ico`, as
/// `windows_resource` expects it relative to `CARGO_MANIFEST_DIR`.
fn layout(root: &Path) -> PathBuf {
    let manifest = root.join("crates").join("build");
    std::fs::create_dir_all(&manifest).unwrap();
    std::fs::create_dir_all(root.join("packaging")).unwrap();
    let ico = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/tessera.ico");
    std::fs::copy(ico, root.join("packaging").join("tessera.ico")).unwrap();
    manifest
}

fn msvc_env(manifest: &Path, out: &Path, version: &str) {
    set("CARGO_CFG_TARGET_OS", "windows");
    set("CARGO_CFG_TARGET_ENV", "msvc");
    set("HOST", "x86_64-pc-windows-msvc");
    set("TARGET", "x86_64-pc-windows-msvc");
    set("CARGO_MANIFEST_DIR", manifest);
    set("CARGO_PKG_VERSION", version);
    set("OUT_DIR", out);
    unset("TESSERA_RC");
    unset("WindowsSdkVerBinPath");
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-review-p7a3-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn scenarios() {
    let _env = lock_env();
    // 1. Spaces and non-ASCII characters in the crate path and OUT_DIR (a user profile such as
    //    C:\Users\Jürgen): rc.exe is found through the registry, the UTF-8 script compiles.
    let root = temp("root").join("Prüf ung ä");
    let manifest = layout(&root);
    let out = root.join("out dir ü");
    std::fs::create_dir_all(&out).unwrap();
    msvc_env(&manifest, &out, "0.9.8-rc.2");
    set("TESSERA_BUILD_NUMBER", "4321");
    let result = tessera_build::windows_resource("tessera-x", "Tessera review \"quoted\" ü");
    println!("non-ASCII paths: {result:?}");
    assert_eq!(result, Ok(()));
    let res = std::fs::read(out.join("tessera-x.res")).unwrap();
    assert!(contains(&res, &utf16("Tessera contributors")));
    assert!(contains(&res, &utf16("0.9.8-rc.2")), "ProductVersion with the prerelease label");
    assert!(contains(&res, &utf16("0.9.8.4321")), "FileVersion with the build number");
    assert!(contains(&res, &utf16("Tessera review \"quoted\" ü")), "description escaped and UTF-8 decoded");
    let ico = std::fs::metadata(root.join("packaging").join("tessera.ico")).unwrap().len();
    assert!(res.len() as u64 > ico, "the icon is in the .res");
    // VS_FFI_SIGNATURE of VS_FIXEDFILEINFO, then FILEFLAGS (prerelease = 2).
    let sig = 0xFEEF_04BDu32.to_le_bytes();
    let at = res.windows(4).position(|w| w == sig).expect("VS_FIXEDFILEINFO");
    let dword = |i: usize| u32::from_le_bytes(res[at + 4 * i..at + 4 * i + 4].try_into().unwrap());
    // dwSignature, dwStrucVersion, dwFileVersionMS (0.9), dwFileVersionLS (8.4321), product
    // version, dwFileFlagsMask, dwFileFlags.
    assert_eq!(dword(2), 9, "FILEVERSION major.minor");
    assert_eq!(dword(3), (8 << 16) | 4321, "FILEVERSION patch.build");
    assert_eq!(dword(7), 2, "VS_FF_PRERELEASE");

    // 2. No resource compiler: MSVC on Windows fails with a message that names the program and
    //    the variable to set.
    set("TESSERA_RC", root.join("no-such-rc.exe"));
    let err = tessera_build::windows_resource("tessera-y", "x").unwrap_err();
    println!("missing rc: {err}");
    assert!(err.contains("tessera-y.exe") && err.contains("cannot run"), "{err}");

    // 3. GNU target: only a warning.
    set("CARGO_CFG_TARGET_ENV", "gnu");
    set("TARGET", "x86_64-pc-windows-gnu");
    set("HOST", "x86_64-pc-windows-gnu");
    assert_eq!(tessera_build::windows_resource("tessera-z", "x"), Ok(()));
    unset("TESSERA_RC");

    // 4. Other operating systems: nothing at all.
    set("CARGO_CFG_TARGET_OS", "linux");
    let empty = temp("linux");
    set("OUT_DIR", &empty);
    assert_eq!(tessera_build::windows_resource("tessera-l", "x"), Ok(()));
    assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0);

    // 5. A version that is not a file version: error.
    msvc_env(&manifest, &out, "1.2");
    assert!(tessera_build::windows_resource("tessera-v", "x").is_err());

    let _ = std::fs::remove_dir_all(root.parent().unwrap());
    let _ = std::fs::remove_dir_all(empty);
}

/// P7v3-N3: the crate on a network path. `\\localhost\c$` (administrative share) stands in for
/// a network share or a mapped network drive. Needs read access to `\\localhost\c$`; the temp
/// directory must be on C:.
#[test]
fn unc_paths() {
    let _env = lock_env();
    let root = temp("unc");
    let manifest = layout(&root);
    let local = manifest.to_string_lossy().into_owned();
    let Some(rest) = local.strip_prefix(r"C:\") else {
        println!("temp directory not on C:, skipped");
        return;
    };
    let unc = PathBuf::from(format!(r"\\localhost\c$\{rest}"));
    if !unc.exists() {
        println!("\\\\localhost\\c$ not accessible, skipped");
        return;
    }
    let out = root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    msvc_env(&unc, &out, "0.1.0");
    unset("TESSERA_BUILD_NUMBER");
    let result = tessera_build::windows_resource("tessera-unc", "x");
    println!("UNC: {result:?}");
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(result, Ok(()), "building from a network path must work");
}
