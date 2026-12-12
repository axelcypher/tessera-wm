//! Runs the browser-free test of the settings page (`tests/pi/pi_page.test.js`) with node.
//! Without node on the `PATH` the test says so and passes: the page is plain JavaScript that the
//! Stream Deck application runs, and node is only the tool to check it.

use std::path::Path;
use std::process::Command;

#[test]
fn the_settings_page_behaves() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pi/pi_page.test.js");
    let output = match Command::new("node").arg(&script).output() {
        Ok(output) => output,
        Err(error) => {
            eprintln!("skipped: node is not available ({error})");
            return;
        }
    };
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "the settings page failed its checks:\n{report}");
    assert!(report.contains("ok   "), "the script ran no checks:\n{report}");
}
