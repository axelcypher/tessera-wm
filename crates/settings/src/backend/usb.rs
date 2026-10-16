//! The USB devices Tessera recognises, for the `match` of USB RGB devices (QMK, Roccat, Corsair
//! Hydro, HyperX microphones, Gigabyte Fusion 2): what `tesserac fx usb-devices` lists under
//! "Recognised RGB devices".
//!
//! Listing sends no report: [`tessera_rgb::hid_devices`] opens each HID interface without access
//! rights and asks the HID class driver for its attributes and capabilities and for the USB
//! string descriptors with the manufacturer and product name (a request to the device, which
//! wakes one that sleeps); [`tessera_rgb::usb_devices`] reads the device list of the USB bus
//! driver. No input, output or feature report is sent or read, so nothing reaches the lights of a
//! device, and the devices stay free for the FX service (and other programs such as
//! SignalRGB). This module is the only one that calls `tessera_rgb`; the listing runs on the
//! worker thread ([`crate::worker::Job::UsbDevices`]).

use std::io;

use tessera_config::fx::RgbBackend;
use tessera_rgb::{HidDevice, Known, UsbDevice};

use crate::choices::UsbChoice;

/// Where the devices are listed (the system's devices; tests substitute simulated ones). It has
/// no way to open a device, so a listing cannot send anything to one.
pub trait UsbBus {
    /// Every HID interface present.
    ///
    /// # Errors
    ///
    /// When the interfaces cannot be listed (on other platforms than Windows: always).
    fn hid(&self) -> io::Result<Vec<HidDevice>>;
    /// Every USB device and interface present.
    ///
    /// # Errors
    ///
    /// When the devices cannot be listed (on other platforms than Windows: always).
    fn usb(&self) -> io::Result<Vec<UsbDevice>>;
}

/// The devices of this PC.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemBus;

impl UsbBus for SystemBus {
    fn hid(&self) -> io::Result<Vec<HidDevice>> {
        tessera_rgb::hid_devices()
    }

    fn usb(&self) -> io::Result<Vec<UsbDevice>> {
        tessera_rgb::usb_devices()
    }
}

/// "Manufacturer Product" of a HID interface (empty if it has no strings).
fn product(d: &HidDevice) -> String {
    format!("{} {}", d.manufacturer.trim(), d.product.trim()).trim().to_owned()
}

/// The name a recognised device is offered with: its model, and for a QMK keyboard (recognised by
/// its raw HID interface, not by its ids) the product name the keyboard reports.
fn name(known: &Known, hid: Option<&HidDevice>) -> String {
    let product = hid.map(product).unwrap_or_default();
    if known.backend == Some(RgbBackend::Qmk) && !product.is_empty() {
        return format!("{product} (QMK)");
    }
    known.model.clone()
}

/// The recognised devices of `bus`, once per `vid:pid` and backend, in id order. Fails only when
/// neither list can be read.
///
/// # Errors
///
/// The reason when no device can be listed (on other platforms than Windows: always).
pub fn recognised(bus: &dyn UsbBus) -> Result<Vec<UsbChoice>, String> {
    let (hid, usb) = (bus.hid(), bus.usb());
    if let (Err(e), Err(_)) = (&hid, &usb) {
        return Err(format!("the USB devices cannot be listed: {e}"));
    }
    let hid = hid.unwrap_or_default();
    let usb = usb.unwrap_or_default();
    let found = hid
        .iter()
        .filter_map(|d| d.known().map(|k| (d.vid, d.pid, name(&k, Some(d)), k.backend)))
        .chain(usb.iter().filter_map(|d| d.known().map(|k| (d.vid, d.pid, name(&k, None), k.backend))));
    let mut out: Vec<UsbChoice> = Vec::new();
    for (vid, pid, name, backend) in found {
        let id = format!("{vid:04x}:{pid:04x}");
        if !out.iter().any(|c| c.id == id && c.backend == backend) {
            out.push(UsbChoice { id, name, backend });
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::cell::Cell;

    use super::*;

    /// A simulated bus: the devices of the owner's PC, as Windows lists them. It counts the
    /// listings; it cannot open a device (neither can [`UsbBus`]).
    struct Simulated {
        hid: io::Result<Vec<HidDevice>>,
        usb: io::Result<Vec<UsbDevice>>,
        listed: Cell<usize>,
    }

    fn copy<T: Clone>(r: &io::Result<Vec<T>>) -> io::Result<Vec<T>> {
        match r {
            Ok(v) => Ok(v.clone()),
            Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
        }
    }

    impl UsbBus for Simulated {
        fn hid(&self) -> io::Result<Vec<HidDevice>> {
            self.listed.set(self.listed.get() + 1);
            copy(&self.hid)
        }

        fn usb(&self) -> io::Result<Vec<UsbDevice>> {
            self.listed.set(self.listed.get() + 1);
            copy(&self.usb)
        }
    }

    fn hid(vid: u16, pid: u16, usage_page: u16, usage: u16, manufacturer: &str, product: &str) -> HidDevice {
        HidDevice {
            vid,
            pid,
            usage_page,
            usage,
            manufacturer: manufacturer.into(),
            product: product.into(),
            ..HidDevice::default()
        }
    }

    fn usb(vid: u16, pid: u16, description: &str) -> UsbDevice {
        UsbDevice { vid, pid, description: description.into(), ..UsbDevice::default() }
    }

    fn owners_pc() -> Simulated {
        Simulated {
            hid: Ok(vec![
                // GMMK V2 96 ISO with SignalRGB's firmware module: its raw HID interface, and the
                // keyboard interface that is not an RGB device.
                hid(0x320F, 0x505A, 0xFF60, 0x61, "Glorious", "GMMK V2 96 ISO"),
                hid(0x320F, 0x505A, 0x01, 0x06, "Glorious", "GMMK V2 96 ISO"),
                hid(0x1E7D, 0x2E2C, 0x0B, 0, "ROCCAT", "ROCCAT Kone AIMO 16K"),
                hid(0x1E7D, 0x2E2C, 0x01, 0x02, "ROCCAT", "ROCCAT Kone AIMO 16K"),
                hid(0x03F0, 0x028C, 0xFF90, 1, "HP, Inc", "HyperX QuadCast S"),
                hid(0x03F0, 0x0294, 0x0C, 1, "HP, Inc", "HyperX QuadCast S"),
                hid(0x048D, 0x8297, 0xFF89, 0xCC, "", "ITE Device(8595)"),
                hid(0x046D, 0xC52B, 0xFF00, 1, "Logitech", "USB Receiver"),
            ]),
            usb: Ok(vec![
                usb(0x1B1C, 0x0C17, "Corsair Hydro H115i Platinum"),
                usb(0x1E7D, 0x2E2C, "USB Composite Device"),
                usb(0x048D, 0x8297, "USB Input Device"),
            ]),
            listed: Cell::new(0),
        }
    }

    /// The job lists the owner's RGB devices with the backends that drive them, once each; the
    /// other devices are left out.
    #[test]
    fn the_recognised_devices_of_a_simulated_bus() {
        let bus = owners_pc();
        let list = recognised(&bus).unwrap();
        assert_eq!(bus.listed.get(), 2, "both lists, read once");
        let ids: Vec<(&str, Option<RgbBackend>)> = list.iter().map(|c| (c.id.as_str(), c.backend)).collect();
        assert_eq!(
            ids,
            [
                ("03f0:028c", Some(RgbBackend::HyperxMic)),
                ("03f0:0294", None),
                ("048d:8297", Some(RgbBackend::GigabyteFusion2)),
                ("1b1c:0c17", Some(RgbBackend::CorsairHydro)),
                ("1e7d:2e2c", Some(RgbBackend::Roccat)),
                ("320f:505a", Some(RgbBackend::Qmk)),
            ]
        );
        let name = |id: &str| list.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap();
        assert_eq!(name("320f:505a"), "Glorious GMMK V2 96 ISO (QMK)", "the product name of a QMK keyboard");
        assert_eq!(name("1b1c:0c17"), "Corsair Hydro H115i Platinum");
        assert!(name("03f0:028c").contains("LED controller"), "{}", name("03f0:028c"));
    }

    /// One list is enough; without both the listing fails (other platforms than Windows).
    #[test]
    fn listing_errors() {
        let gone = || io::Error::new(io::ErrorKind::Unsupported, "USB devices are only supported on Windows");
        let mut bus = owners_pc();
        bus.hid = Err(gone());
        assert_eq!(recognised(&bus).unwrap().len(), 3, "the USB list alone");
        bus.usb = Err(gone());
        let e = recognised(&bus).unwrap_err();
        assert!(e.contains("only supported on Windows"), "{e}");
        let empty = Simulated { hid: Ok(Vec::new()), usb: Ok(Vec::new()), listed: Cell::new(0) };
        assert!(recognised(&empty).unwrap().is_empty());
    }

    /// The real listing of this PC. It only reads (no report is sent, see the module
    /// documentation), but it touches the devices of the machine it runs on: run it by hand with
    /// `--ignored`.
    #[test]
    #[ignore = "lists the USB devices of this PC"]
    fn the_devices_of_this_pc() {
        let list = recognised(&SystemBus);
        assert!(list.is_ok() || !cfg!(windows), "{list:?}");
    }
}
