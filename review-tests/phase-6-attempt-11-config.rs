//! Review phase 6, attempt 11: the warning about tiny rule geometries ("did you mean percent",
//! `validate::percent_meant`). Public API of `tessera-config`.
//!
//! Run temporarily as `crates/config/tests/review_p6a11.rs`:
//!
//! ```text
//! cargo +1.97.0 test -p tessera-config --test review_p6a11 -- --nocapture
//! ```

#![allow(clippy::unwrap_used, clippy::print_stderr)]

fn warnings(geometry: &str) -> Vec<String> {
    let text = format!("[[rules]]\nexe = \"a.exe\"\ngeometry = {{ {geometry} }}\n");
    let cfg = tessera_config::parse_str(&text, "t").unwrap();
    tessera_config::validate_with(&cfg, false)
        .into_iter()
        .filter(|d| d.severity == tessera_config::Severity::Warning && d.path.ends_with("geometry"))
        .map(|d| d.message)
        .collect()
}

/// The user's case warns, percentages do not.
#[test]
fn p6a11_the_case_of_the_report_warns() {
    let w = warnings("width = 99, height = 99, x = 1, y = 1");
    eprintln!("{w:?}");
    assert_eq!(w.len(), 1);
    assert!(warnings(r#"width = "99%", height = "99%", x = "1%", y = "1%""#).is_empty());
}

/// Small windows in pixels that are meant so: no warning for 120 × 80 px (the example of the
/// assignment), 140 × 140 px, or a small window placed far right.
#[test]
fn p6a11_small_pixel_windows_that_are_meant_so() {
    for g in [
        "width = 120, height = 80",
        "width = 120, height = 80, x = 0, y = 0",
        "width = 140, height = 140",
        "width = 80, height = 60, x = 1800, y = 20",
        "width = 80, height = 60, x = -5, y = 0",
    ] {
        let w = warnings(g);
        eprintln!("{g}: {w:?}");
        assert!(w.is_empty(), "{g}: {w:?}");
    }
}

/// A window of at most 100 × 100 px that is meant so (a small always-on-top timer, a picture in
/// picture of 100 × 56) still warns, also when the pixels are written out (`"100px"`): the
/// warning cannot be answered in the file.
#[test]
fn p6a11_tiny_windows_written_in_pixels_explicitly() {
    let mut warned = Vec::new();
    for g in
        ["width = 100, height = 56", "width = 100, height = 100, x = 0, y = 0", r#"width = "100px", height = "56px""#]
    {
        let w = warnings(g);
        eprintln!("{g}: {w:?}");
        if !w.is_empty() {
            warned.push(g);
        }
    }
    assert!(!warned.contains(&r#"width = "100px", height = "56px""#), "explicit pixels warn too: {warned:?}");
}
