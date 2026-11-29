//! Review phase 7, attempt 6 (`docs/reviews/phase-7-attempt-6.md`): the build number in the
//! version shown to people (`a80ce4d`, `tessera_common::display_version`).
//!
//! To run: copy to `crates/common/src/review_p7a6.rs`, add `#[cfg(test)] mod review_p7a6;` at
//! the end of `crates/common/src/lib.rs`, then
//! `cargo test -j 2 -p tessera-common --lib review_p7a6` and once more with
//! `TESSERA_BUILD_NUMBER=25` set (the numbered branch of `display_version`). Remove both
//! afterwards.
//!
//! The file version of `tessera-build` is included as a module (`#[path]`), so the text of
//! `tessera-common` is compared with the real `file_version` without a new dependency.

#[allow(dead_code, unused_imports, clippy::all, reason = "only file_version is used")]
#[path = "../../build/src/lib.rs"]
mod build_lib;

use super::{build_number, compose, display_version, parse_build, version};

/// What the fourth field of the file version says about a build: `None` for 0.
fn from_file_version(raw: Option<&str>) -> Result<Option<u16>, String> {
    build_lib::file_version("0.6.0", raw).map(|f| Some(f[3]).filter(|&b| b != 0))
}

#[test]
fn ok_numbers_agree_with_the_file_version() {
    let inputs = [
        None,
        Some(""),
        Some("  "),
        Some("0"),
        Some("1"),
        Some("25"),
        Some(" 25 "),
        Some("+7"),
        Some("65535"),
        Some("65536"),
        Some("65537"),
        Some("131072"),
        Some("4294967296"),
        Some("18446744073709551615"),
    ];
    for raw in inputs {
        let file = from_file_version(raw);
        assert_eq!(file, Ok(parse_build(raw)), "{raw:?}");
    }
}

#[test]
fn ok_what_breaks_the_file_version_shows_no_build_number() {
    // Not a number (or too large for u64): the build script refuses it (an error on the MSVC
    // release targets, a warning elsewhere); the text shows the Cargo version alone.
    for raw in ["x", "-4", "2.5", "18446744073709551616", "25a"] {
        assert!(from_file_version(Some(raw)).is_err(), "{raw}");
        assert_eq!(parse_build(Some(raw)), None, "{raw}");
        assert_eq!(compose("0.6.0", Some(raw), None), "0.6.0", "{raw}");
    }
}

#[test]
fn ok_this_build_is_shown_as_its_file_version_says() {
    let cargo = env!("CARGO_PKG_VERSION");
    let raw = option_env!("TESSERA_BUILD_NUMBER");
    assert_eq!(build_number(), from_file_version(raw).ok().flatten(), "{raw:?}");
    match build_number() {
        Some(b) => assert_eq!(display_version(), format!("{cargo} (build {b})")),
        None => assert_eq!(display_version(), cargo),
    }
    // The text is computed once and stays the same.
    assert!(std::ptr::eq(display_version(), display_version()));
    // The log line adds the revision only.
    assert!(version().starts_with(display_version()));
}

#[test]
fn ok_prerelease_and_revision() {
    assert_eq!(compose("0.7.0-rc.1", Some("65561"), Some("abcdef0123456789")), "0.7.0-rc.1 (build 25, abcdef0123)");
    // A revision with multi-byte characters is cut at characters, not bytes.
    assert_eq!(compose("0.6.0", None, Some("ääääääääääää")), "0.6.0 (ääääääääää)");
}
