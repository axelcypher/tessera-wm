//! `tesserac fx usb-devices`: the USB and HID devices of this PC with vendor and product id,
//! usage page and name, and the RGB devices among them that Tessera recognises. It enumerates
//! the devices itself (Windows only), so the RGB service does not need to run; the output is
//! what to send when asking for support for a device.

use serde_json::{Value, json};
use tessera_rgb::{HidDevice, Known, UsbDevice};

/// `vid:pid` in hex.
fn id(vid: u16, pid: u16) -> String {
    format!("{vid:04x}:{pid:04x}")
}

/// The recognised devices, once per vendor and product id, in id order.
fn recognised(hid: &[HidDevice], usb: &[UsbDevice]) -> Vec<(u16, u16, Known)> {
    let mut out: Vec<(u16, u16, Known)> = Vec::new();
    let found = hid.iter().map(|d| (d.vid, d.pid, d.known())).chain(usb.iter().map(|d| (d.vid, d.pid, d.known())));
    for (vid, pid, known) in found {
        if let Some(known) = known
            && !out.iter().any(|(v, p, k)| (*v, *p) == (vid, pid) && k.model == known.model)
        {
            out.push((vid, pid, known));
        }
    }
    out.sort_by(|a, b| (a.0, a.1, &a.2.model).cmp(&(b.0, b.1, &b.2.model)));
    out
}

fn sorted_hid(hid: &[HidDevice]) -> Vec<&HidDevice> {
    let mut list: Vec<&HidDevice> = hid.iter().collect();
    list.sort_by_key(|d| (d.vid, d.pid, d.interface, d.usage_page, d.usage));
    list
}

fn sorted_usb(usb: &[UsbDevice]) -> Vec<&UsbDevice> {
    let mut list: Vec<&UsbDevice> = usb.iter().collect();
    list.sort_by_key(|d| (d.vid, d.pid, d.interface));
    list
}

/// "Manufacturer Product", or "-".
fn name(manufacturer: &str, product: &str) -> String {
    let name = format!("{} {}", manufacturer.trim(), product.trim());
    if name.trim().is_empty() { "-".into() } else { name.trim().to_owned() }
}

fn interface(i: Option<u8>) -> String {
    i.map_or_else(|| "-".into(), |i| i.to_string())
}

/// The text report.
pub(crate) fn report(hid: &[HidDevice], usb: &[UsbDevice]) -> String {
    let mut out = String::from("Recognised RGB devices:\n");
    let known = recognised(hid, usb);
    if known.is_empty() {
        out.push_str(
            "  none (devices driven through OpenRGB, WLED, Razer Synapse, Nanoleaf or Govee are not listed)\n",
        );
    }
    for (vid, pid, k) in &known {
        out.push_str(&format!("  {} {}: {}\n", id(*vid, *pid), k.model, k.note));
    }
    out.push_str("\nHID interfaces (if: USB interface; report sizes in bytes):\n");
    out.push_str("  vid:pid    page:usage  if  input output feature  name\n");
    for d in sorted_hid(hid) {
        out.push_str(&format!(
            "  {}  {:04x}:{:04x}   {:<3} {:>5} {:>6} {:>7}  {}\n",
            id(d.vid, d.pid),
            d.usage_page,
            d.usage,
            interface(d.interface),
            d.input_len,
            d.output_len,
            d.feature_len,
            name(&d.manufacturer, &d.product)
        ));
    }
    out.push_str("\nUSB devices and interfaces (all classes):\n");
    out.push_str("  vid:pid    if  driver        name\n");
    for d in sorted_usb(usb) {
        let driver = if d.driver.is_empty() { "-" } else { &d.driver };
        out.push_str(&format!(
            "  {}  {:<3} {driver:<13} {}\n",
            id(d.vid, d.pid),
            interface(d.interface),
            name("", &d.description)
        ));
    }
    out.trim_end().to_owned()
}

/// The JSON report (`--json`).
pub(crate) fn json(hid: &[HidDevice], usb: &[UsbDevice]) -> Value {
    let recognised: Vec<Value> = recognised(hid, usb)
        .into_iter()
        .map(|(vid, pid, k)| json!({ "id": id(vid, pid), "model": k.model, "backend": k.backend, "note": k.note }))
        .collect();
    json!({ "recognised": recognised, "hid": sorted_hid(hid), "usb": sorted_usb(usb) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Vec<HidDevice>, Vec<UsbDevice>) {
        let hid = vec![
            HidDevice {
                vid: 0x1E7D,
                pid: 0x2E27,
                usage_page: 0x0B,
                interface: Some(0),
                manufacturer: "ROCCAT".into(),
                product: "ROCCAT Kone AIMO".into(),
                feature_len: 47,
                ..HidDevice::default()
            },
            HidDevice {
                vid: 0x1E7D,
                pid: 0x2E27,
                usage_page: 0x01,
                usage: 0x02,
                interface: Some(0),
                input_len: 8,
                ..HidDevice::default()
            },
            HidDevice { vid: 0x046D, pid: 0xC52B, usage_page: 0xFF00, usage: 1, input_len: 20, ..HidDevice::default() },
            HidDevice {
                vid: 0x1B1C,
                pid: 0x0C04,
                usage_page: 0xFF00,
                usage: 1,
                input_len: 65,
                output_len: 65,
                ..HidDevice::default()
            },
        ];
        let usb = vec![
            UsbDevice {
                vid: 0x1B1C,
                pid: 0x0C07,
                description: "Corsair Hydro Series 7289 USB Device".into(),
                driver: "WinUSB".into(),
                ..UsbDevice::default()
            },
            UsbDevice {
                vid: 0x1E7D,
                pid: 0x2E27,
                description: "USB Composite Device".into(),
                driver: "usbccgp".into(),
                ..UsbDevice::default()
            },
        ];
        (hid, usb)
    }

    #[test]
    fn text_report() {
        let (hid, usb) = sample();
        let text = report(&hid, &usb);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Recognised RGB devices:");
        assert_eq!(
            lines[1],
            "  1b1c:0c04 Corsair Link device (CoolIT cooler: H80i, H100i, H100i GT, H110i, H110i GT): backend = \
             \"corsair-hydro\" (one colour for the pump LED; Tessera reads which model it is when it connects)",
            "{text}"
        );
        assert!(
            lines[2].starts_with("  1b1c:0c07 Corsair Hydro H110i GTX: not supported: it is made by Asetek"),
            "{text}"
        );
        assert_eq!(lines[3], "  1e7d:2e27 Roccat Kone Aimo: backend = \"roccat\"", "listed once: {text}");
        assert!(text.contains("  046d:c52b  ff00:0001   -      20      0       0  -\n"), "{text}");
        assert!(
            text.contains("  1e7d:2e27  000b:0000   0       0      0      47  ROCCAT ROCCAT Kone AIMO\n"),
            "{text}"
        );
        assert!(text.ends_with("  1e7d:2e27  -   usbccgp       USB Composite Device"), "{text}");
        let none = report(&[], &[]);
        assert!(none.contains("  none (devices driven through OpenRGB"), "{none}");
    }

    #[test]
    fn hyperx_microphones_show_model_and_part() {
        // A QuadCast S with HP ids as Windows lists it: the LED controller and the audio device.
        let hid = |pid: u16, usage_page: u16, interface: u8, feature_len: u16| HidDevice {
            vid: 0x03F0,
            pid,
            usage_page,
            usage: 1,
            interface: Some(interface),
            manufacturer: "HP, Inc".into(),
            product: "HyperX QuadCast S".into(),
            feature_len,
            ..HidDevice::default()
        };
        let hid = vec![hid(0x028C, 0xFF90, 0, 65), hid(0x028C, 0x000C, 1, 0), hid(0x0294, 0x000C, 3, 0)];
        let usb = vec![
            UsbDevice {
                vid: 0x03F0,
                pid: 0x0294,
                interface: Some(0),
                driver: "usbaudio".into(),
                ..UsbDevice::default()
            },
            UsbDevice { vid: 0x0951, pid: 0x16DF, driver: "usbccgp".into(), ..UsbDevice::default() },
        ];
        let text = report(&hid, &usb);
        let lines: Vec<&str> = text.lines().take(4).collect();
        assert_eq!(
            lines[1],
            "  03f0:028c HyperX QuadCast S, LED controller: backend = \"hyperx-mic\" (2 LEDs: the upper and the lower \
             zone)",
            "{text}"
        );
        assert!(lines[2].starts_with("  03f0:0294 HyperX QuadCast S, audio device: no lights here; "), "{text}");
        assert!(lines[3].starts_with("  0951:16df HyperX QuadCast: not controllable: "), "{text}");
        assert_eq!(text.matches("03f0:028c HyperX").count(), 1, "listed once: {text}");
    }

    #[test]
    fn json_report() {
        let (hid, usb) = sample();
        let value = json(&hid, &usb);
        assert_eq!(
            value["recognised"][2],
            json!({
                "id": "1e7d:2e27", "model": "Roccat Kone Aimo", "backend": "roccat", "note": "backend = \"roccat\""
            })
        );
        assert_eq!(value["recognised"][0]["backend"], "corsair-hydro");
        assert_eq!(value["recognised"][1]["backend"], Value::Null);
        assert_eq!(value["hid"][0]["vid"], 0x046D);
        assert_eq!(value["hid"][3]["usage_page"], 0x0B);
        assert_eq!(value["usb"][0]["driver"], "WinUSB");
    }

    #[test]
    fn fusion2_controllers_are_recognised() {
        let hid = vec![HidDevice {
            vid: 0x048D,
            pid: 0x8297,
            usage_page: 0xFF89,
            usage: 0xCC,
            product: "ITE Device(8595)".into(),
            feature_len: 64,
            ..HidDevice::default()
        }];
        let usb = vec![UsbDevice {
            vid: 0x048D,
            pid: 0x8297,
            description: "USB Input Device".into(),
            ..UsbDevice::default()
        }];
        let text = report(&hid, &usb);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[1],
            "  048d:8297 Gigabyte RGB Fusion 2 controller (ITE 8297): backend = \"gigabyte-fusion2\" (zones D_LED1, \
             D_LED2 and the board's fixed zones LED1–LED8; Tessera reads which board it is when it connects)",
            "listed once: {text}"
        );
        assert!(text.contains("  048d:8297  ff89:00cc   -       0      0      64  ITE Device(8595)\n"), "{text}");
    }
}
