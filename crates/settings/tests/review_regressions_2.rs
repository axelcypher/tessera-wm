//! Regression tests for the findings of the second phase 6 review
//! (`docs/reviews/phase-6-attempt-2.md`).
//!
//! The reviewer's confirmation tests (`review-tests/phase-6-attempt-2.rs`) are kept here: the
//! former `bug_*` tests are named after the behaviour they check and name their finding; the
//! former `ok_*` tests check risky paths. Further tests cover the parts of the findings that the
//! reviewer reproduced in the user interface (the logic behind them).
//!
//! Some tests need a special environment and are ignored otherwise (see their documentation):
//! a file size limit of 16 KiB with SIGXFSZ ignored, or an unprivileged user.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::path::PathBuf;
use std::sync::Arc;

use tessera_config::{LoadOptions, Sources};
use tessera_settings::backend::config::{self as adapter, Layers};
use tessera_settings::document::Document;
use tessera_settings::keypath::KeyPath;
use tessera_settings::raw_text::{PendingText, RawText, SavePlan, plan_save};
use tessera_settings::schema::Schema;
use tessera_settings::storage::{DiskState, Fingerprint};
use toml::Value;

fn p(s: &str) -> KeyPath {
    KeyPath::parse(s)
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tessera-settings-p6a2-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn disk(text: &str) -> DiskState {
    DiskState {
        path: "tessera.toml".into(),
        text: text.into(),
        bom: false,
        fingerprint: Fingerprint::of(text.as_bytes()),
    }
}

fn schema() -> Arc<Schema> {
    Arc::new(Schema::new(adapter::schema_json()))
}

fn doc_with(text: &str, layers: Layers) -> Document {
    Document::open(disk(text), schema(), Arc::new(layers))
}

fn doc(text: &str) -> Document {
    doc_with(text, Layers::builtin_only())
}

// =============================================================================================
// P6-N15: `nan`.
// =============================================================================================

/// `nan` is a valid TOML float, and wallpaper parameters accept any number. A file with such a
/// value loads in the daemon; the settings app can save it (the result is verified with a
/// comparison in which `nan` equals itself), and the reformatted fallback works too.
#[test]
fn a_nan_parameter_does_not_block_saving() {
    let text = "[wallpaper.params.aurora]\nspeed = nan\n\n[general]\nresize_delta = 30\n";
    let dir = tmpdir("nan");
    let sources = Sources { machine_defaults: None, user: dir.join("tessera.toml"), policy: None };
    let loaded = tessera_config::load_from_str(&sources, text, &LoadOptions::unverified());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(loaded.is_ok(), "precondition: the daemon loads the file: {loaded:?}");
    let mut d = doc(text);
    let mut raw = RawText::default();
    raw.sync(&d);
    assert!(!d.is_dirty(), "an unchanged file with nan is not dirty");
    assert_eq!(plan_save(&mut d, &mut raw, PendingText::Include), SavePlan::Unchanged);
    d.set(&p("general.resize_delta"), Value::Integer(31)).unwrap();
    let plan = plan_save(&mut d, &mut raw, PendingText::Include);
    let fallback = d.render_reformatted();
    assert!(
        matches!(&plan, SavePlan::Write(t) if t.contains("speed = nan") && t.contains("resize_delta = 31")),
        "{plan:?}"
    );
    assert!(fallback.is_ok(), "{fallback:?}");
}
