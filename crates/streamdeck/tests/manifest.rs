//! The plugin folder (`plugin/`) that CI packs into the `.streamDeckPlugin`: the manifest names
//! the executable Cargo builds, and every file it refers to is there.

#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};

use serde_json::Value;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin")
}

fn manifest() -> Value {
    let text = std::fs::read_to_string(folder().join("manifest.json")).expect("manifest.json is readable");
    serde_json::from_str(&text).expect("manifest.json is JSON")
}

/// An image path of the manifest is given without its extension; the Stream Deck application
/// takes `.svg` or `.png` (with `@2x.png` beside it).
fn image_exists(path: &str) -> bool {
    let base = folder().join(path);
    let with = |suffix: &str| PathBuf::from(format!("{}{suffix}", base.display())).is_file();
    with(".svg") || (with(".png") && with("@2x.png"))
}

#[test]
fn the_manifest_names_the_built_executable_and_the_sdk() {
    let m = manifest();
    assert_eq!(m["CodePath"], "tessera-streamdeck.exe", "CI copies the binary of this crate");
    assert_eq!(m["SDKVersion"], 2);
    assert_eq!(m["UUID"], "io.github.axelcypher.tessera");
    assert_eq!(m["Version"], "0.0.0.0", "CI writes the version; the folder keeps the placeholder");
    assert_eq!(m["OS"][0]["Platform"], "windows");
    let actions = m["Actions"].as_array().expect("actions");
    assert_eq!(actions.len(), 1);
    let action = &actions[0];
    let uuid = action["UUID"].as_str().expect("action UUID");
    assert!(uuid.starts_with("io.github.axelcypher.tessera."), "{uuid}");
    assert_eq!(action["Controllers"], serde_json::json!(["Keypad"]));
    assert_eq!(action["States"].as_array().map(Vec::len), Some(1));
}

#[test]
fn every_file_of_the_manifest_is_in_the_folder() {
    let m = manifest();
    let mut images = vec![m["Icon"].clone(), m["CategoryIcon"].clone()];
    for action in m["Actions"].as_array().expect("actions") {
        images.push(action["Icon"].clone());
        for state in action["States"].as_array().expect("states") {
            images.push(state["Image"].clone());
        }
        let inspector = action["PropertyInspectorPath"].as_str().expect("property inspector");
        assert!(folder().join(inspector).is_file(), "{inspector}");
    }
    for image in &images {
        let path = image.as_str().expect("image path");
        assert!(image_exists(path), "{path}");
    }
    assert!(folder().join("pi/pi.js").is_file(), "the inspector's script");
    let page = std::fs::read_to_string(folder().join("pi/index.html")).expect("inspector page");
    assert!(page.contains("src=\"pi.js\""), "the page loads its script");
}

#[test]
fn the_plugin_icon_has_the_sizes_the_application_lists() {
    // A PNG starts with its signature, then the IHDR chunk with width and height (big-endian).
    let size = |name: &str| {
        let bytes = std::fs::read(folder().join("imgs").join(name)).expect("icon");
        assert_eq!(bytes.get(..8), Some(&b"\x89PNG\r\n\x1a\n"[..]), "{name} is a PNG");
        let num = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        (num(16), num(20))
    };
    assert_eq!(size("plugin.png"), (Some(256), Some(256)));
    assert_eq!(size("plugin@2x.png"), (Some(512), Some(512)));
}
