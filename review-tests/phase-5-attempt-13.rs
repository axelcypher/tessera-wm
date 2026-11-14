//! Review phase 5, attempt 13 (follow-up of the fixes for P5v12-M1, N1-N5).
//!
//! Run temporarily as `crates/rgb/src/tests/review_p5a13.rs` (add `mod review_p5a13;` to
//! `crates/rgb/src/tests/mod.rs`), then remove both again.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::hid::{BusHandle, HidBus, HidDevice, HidFilter, HidLink, UsbDevice};
use crate::worker::found_but_failed;
use crate::{Cause, DeviceManager, Problem};

/// A bus whose only device cannot be opened (`os_error`: the Win32 error of the open).
struct Held {
    device: HidDevice,
    os_error: i32,
}

impl HidBus for Held {
    fn devices(&self, filter: &HidFilter) -> io::Result<Vec<HidDevice>> {
        Ok([self.device.clone()].into_iter().filter(|d| filter.accepts(d)).collect())
    }

    fn usb_devices(&self) -> io::Result<Vec<UsbDevice>> {
        Ok(Vec::new())
    }

    fn open(&self, _device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
        Err(io::Error::from_raw_os_error(self.os_error))
    }
}

fn manager(device: HidDevice, os_error: i32, backend: &str) -> DeviceManager {
    let cfg = config(json!({
        "enabled": true, "fps": 60, "openrgb": { "enabled": false },
        "devices": [{ "name": "Device", "backend": backend, "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 }]
    }));
    let mut timing = fast_timing();
    timing.hid_bus = BusHandle(Arc::new(Held { device, os_error }));
    DeviceManager::with_timing(&cfg, timing)
}

fn corsair() -> HidDevice {
    HidDevice {
        vid: 0x1B1C,
        pid: 0x0C17,
        usage_page: 0xFF00,
        usage: 0x01,
        product: "H115i Platinum".into(),
        input_len: 65,
        output_len: 65,
        path: "hid#vid_1b1c&pid_0c17".into(),
        ..HidDevice::default()
    }
}

fn qmk() -> HidDevice {
    HidDevice {
        path: "hid#qmk".into(),
        vid: 0x320F,
        pid: 0x505A,
        usage_page: 0xFF60,
        usage: 0x61,
        interface: Some(1),
        product: "GMMK".into(),
        input_len: 33,
        output_len: 33,
        ..HidDevice::default()
    }
}

fn problem_of(m: &DeviceManager) -> Option<Problem> {
    Some(wait_for("a problem", Duration::from_secs(5), || status(m, "Device").problem))
}

#[test]
fn ok_p5a13_found_but_failed_priorities() {
    assert_eq!(found_but_failed(&[]), Problem::NoReply);
    assert_eq!(found_but_failed(&[Problem::NoReply, Problem::InUse]), Problem::InUse);
    assert_eq!(found_but_failed(&[Problem::InUse, Problem::Config]), Problem::Config);
    assert_eq!(found_but_failed(&[Problem::NotFound, Problem::NotFound]), Problem::NotFound);
    assert_eq!(found_but_failed(&[Problem::NotFound, Problem::NoReply]), Problem::NoReply);
}

#[test]
fn ok_p5a13_corsair_held_by_another_program_is_in_use() {
    // ERROR_SHARING_VIOLATION (32), as when iCUE holds the cooler.
    let m = manager(corsair(), 32, "corsair-hydro");
    assert_eq!(problem_of(&m), Some(Problem::InUse));
    assert_eq!(Problem::InUse.cause(), Cause::OtherProgram);
}

#[test]
fn ok_p5a13_corsair_unplugged_while_opening_is_not_found() {
    // ERROR_DEVICE_NOT_CONNECTED (1167).
    let m = manager(corsair(), 1167, "corsair-hydro");
    assert_eq!(problem_of(&m), Some(Problem::NotFound));
}

#[test]
fn ok_p5a13_qmk_held_by_another_program_is_in_use() {
    let m = manager(qmk(), 5, "qmk");
    assert_eq!(problem_of(&m), Some(Problem::InUse));
}
