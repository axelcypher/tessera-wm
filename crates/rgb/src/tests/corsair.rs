//! The Corsair backend against simulated Hydro Platinum coolers that check the framing (prefix,
//! sequence numbers, CRC) of every request and answer like the real ones; and the recognition of
//! the older, unsupported coolers.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::color::Rgb;
use crate::corsair::{crc8, led_setup};
use crate::hid::{HidDevice, UsbDevice};

const T: Duration = Duration::from_secs(5);

/// A simulated cooler.
#[derive(Debug, Default)]
struct Cooler {
    colors: Vec<Rgb>,
    /// The LED setup tables received (commands 1–3).
    setup: [Option<Vec<u8>>; 3],
    replies: VecDeque<Vec<u8>>,
    requests: usize,
    status_requests: usize,
    colour_commands: usize,
    last_seq: Option<u8>,
    repeated_seq: usize,
    bad_crc: usize,
    /// Colour commands before the LED setup was complete.
    early_colours: usize,
    /// Answers nothing.
    silent: bool,
    /// Answers with a damaged CRC.
    corrupt: bool,
    /// The next this many colour commands are lost: no effect, no reply.
    lose: usize,
}

impl Cooler {
    fn new(leds: usize) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self { colors: vec![[7; 3]; leds], ..Self::default() }))
    }
}

impl SimDevice for Cooler {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        assert_eq!((data.len(), data[0]), (65, 0), "report id 0, then 64 bytes");
        let r = &data[1..];
        assert_eq!(r[0], 0x3F, "prefix");
        if crc8(&r[1..]) != 0 {
            self.bad_crc += 1;
            return Ok(());
        }
        let (seq, command) = (r[1] >> 3, usize::from(r[1] & 0b111));
        assert!((1..=31).contains(&seq), "sequence number {seq}");
        if self.last_seq == Some(seq) {
            self.repeated_seq += 1;
        }
        self.last_seq = Some(seq);
        self.requests += 1;
        match command {
            0 => {
                assert_eq!(r[2], 0xFF, "a cooling command was sent");
                self.status_requests += 1;
            }
            1..=3 => self.setup[command - 1] = Some(r[2..63].to_vec()),
            4..=6 if self.setup.iter().any(Option::is_none) => self.early_colours += 1,
            4..=6 if self.lose > 0 => {
                self.lose -= 1;
                return Ok(());
            }
            4..=6 => {
                let start = (command - 4) * 20;
                for (i, c) in self.colors.iter_mut().enumerate().skip(start).take(20) {
                    let at = 2 + (i - start) * 3;
                    *c = [r[at + 2], r[at + 1], r[at]];
                }
                self.colour_commands += 1;
            }
            _ => panic!("unexpected command {command}"),
        }
        if !self.silent {
            let mut reply = [0u8; 64];
            reply[1] = r[1];
            reply[2] = 0x11; // firmware 1.1.15
            reply[3] = 15;
            reply[7] = 128; // 30.5 °C
            reply[8] = 30;
            reply[63] = crc8(&reply[1..63]);
            if self.corrupt {
                reply[63] ^= 0x5A;
            }
            let mut report = vec![0];
            report.extend_from_slice(&reply);
            self.replies.push_back(report);
        }
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        self.replies.pop_front()
    }

    fn flush(&mut self) {
        self.replies.clear();
    }
}

fn hid(pid: u16) -> HidDevice {
    HidDevice {
        vid: 0x1B1C,
        pid,
        usage_page: 0xFF00,
        usage: 0x01,
        manufacturer: "Corsair".into(),
        product: "H100i Platinum".into(),
        input_len: 65,
        output_len: 65,
        path: format!("hid#vid_1b1c&pid_{pid:04x}"),
        ..HidDevice::default()
    }
}

fn bus_with(pid: u16, cooler: &Arc<Mutex<Cooler>>) -> SimBus {
    SimBus { hid: vec![(hid(pid), cooler.clone())], usb: Vec::new() }
}

fn show_frames(m: &mut crate::DeviceManager, cooler: &Arc<Mutex<Cooler>>) {
    wait_for("the cooler to show a frame", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        (cooler.lock().unwrap().colour_commands > 0).then_some(())
    });
}

#[test]
fn the_cooler_shows_the_colours_after_its_led_setup() {
    let cooler = Cooler::new(24);
    let mut m = hid_manager(bus_with(0x0C18, &cooler), "corsair-hydro", json!({}));
    show_frames(&mut m, &cooler);
    let s = status(&m, "Device");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(24)));
    {
        let c = cooler.lock().unwrap();
        assert_eq!(c.status_requests, 1);
        let expected = led_setup();
        for (i, table) in c.setup.iter().enumerate() {
            assert_eq!(table.as_deref(), Some(&expected[i][..]), "LED setup table {}", i + 1);
        }
        assert_eq!((c.early_colours, c.bad_crc, c.repeated_seq), (0, 0, 0));
        // The pump ring sits left of the fans: its LEDs are less red than those of the
        // second fan (LEDs 20–23).
        let pump_max = c.colors[..16].iter().map(|x| x[0]).max().unwrap();
        assert!(c.colors[20..24].iter().all(|x| x[0] > pump_max), "{:?}", c.colors);
        assert!(c.colors.iter().all(|x| x[2] == byte(0.4)), "blue is constant: {:?}", c.colors);
    }
    // Stopping leaves the cooler dark; it has no effect of its own.
    m.shutdown();
    assert!(cooler.lock().unwrap().colors.iter().all(|c| *c == [0; 3]));
}

#[test]
fn unchanged_frames_are_not_resent_and_the_sequence_wraps() {
    let cooler = Cooler::new(16);
    let mut m = hid_manager(bus_with(0x0C20, &cooler), "corsair-hydro", json!({}));
    let solid = |_: f32, _: f32| [0.5, 0.25, 1.0];
    wait_for("the first frame", T, || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        (cooler.lock().unwrap().colour_commands > 0).then_some(())
    });
    std::thread::sleep(Duration::from_millis(50));
    let before = cooler.lock().unwrap().colour_commands;
    for _ in 0..20 {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(cooler.lock().unwrap().colour_commands, before, "identical frames were sent again");
    // Forty changing frames: more requests than sequence numbers.
    for i in 0..40u8 {
        let level = f32::from(i) / 40.0;
        let fading = move |_: f32, _: f32| [level, 0.0, 0.0];
        m.render(&fading, 1.0);
        std::thread::sleep(Duration::from_millis(12));
    }
    wait_for("the last frame", T, || (cooler.lock().unwrap().colors[0] == [byte(0.975), 0, 0]).then_some(()));
    let c = cooler.lock().unwrap();
    assert!(c.requests > 31, "{}", c.requests);
    assert_eq!((c.repeated_seq, c.bad_crc), (0, 0));
}

#[test]
fn the_platinum_se_uses_three_colour_commands() {
    let cooler = Cooler::new(48);
    let mut m = hid_manager(bus_with(0x0C19, &cooler), "corsair-hydro", json!({}));
    show_frames(&mut m, &cooler);
    assert_eq!(status(&m, "Device").led_count, Some(48));
    wait_for("all 48 LEDs", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(2));
        let c = cooler.lock().unwrap();
        (c.colour_commands >= 3 && c.colors.iter().all(|x| *x != [7; 3])).then_some(())
    });
}

#[test]
fn a_silent_cooler_times_out() {
    let cooler = Cooler::new(24);
    cooler.lock().unwrap().silent = true;
    let m = hid_manager(bus_with(0x0C18, &cooler), "corsair-hydro", json!({}));
    let error = wait_failure(&m, "Device");
    assert!(error.contains("Corsair Hydro H100i Platinum (1b1c:0c18): no reply to the status request"), "{error}");
    assert!(error.contains("iCUE"), "{error}");
    drop(m);
    let c = cooler.lock().unwrap();
    assert!(c.status_requests >= 3 && c.repeated_seq == 0, "{c:?}");
    assert!(c.setup.iter().all(Option::is_none), "no LED setup without a status reply");
}

#[test]
fn damaged_replies_are_refused() {
    let cooler = Cooler::new(24);
    cooler.lock().unwrap().corrupt = true;
    let m = hid_manager(bus_with(0x0C18, &cooler), "corsair-hydro", json!({}));
    let error = wait_failure(&m, "Device");
    assert!(error.contains("only replies with a wrong checksum"), "{error}");
}

#[test]
fn a_cooler_that_stops_replying_reconnects() {
    let cooler = Cooler::new(16);
    let mut m = hid_manager(bus_with(0x0C21, &cooler), "corsair-hydro", json!({}));
    show_frames(&mut m, &cooler);
    cooler.lock().unwrap().silent = true;
    let mut level = 0.0;
    let error = wait_for("the failure", T, || {
        level = (level + 0.1) % 1.0;
        let l = level;
        m.render(&move |_: f32, _: f32| [l, l, l], 1.0);
        std::thread::sleep(Duration::from_millis(5));
        let s = status(&m, "Device");
        (s.state == ConnectionState::Failed).then_some(s.error)
    });
    let error = error.unwrap_or_default();
    assert!(error.contains("stopped replying") || error.contains("no reply to the status request"), "{error}");
    let setups_before = cooler.lock().unwrap().setup.iter().flatten().count();
    {
        let mut c = cooler.lock().unwrap();
        c.silent = false;
        c.setup = [None, None, None];
    }
    wait_state(&m, "Device", ConnectionState::Connected);
    wait_for("the LED setup after reconnecting", T, || {
        (cooler.lock().unwrap().setup.iter().all(Option::is_some)).then_some(())
    });
    assert_eq!(setups_before, 3);
}

#[test]
fn match_selects_a_cooler() {
    let platinum = Cooler::new(24);
    let pro_xt = Cooler::new(16);
    let bus = SimBus { hid: vec![(hid(0x0C18), platinum.clone()), (hid(0x0C20), pro_xt.clone())], usb: Vec::new() };
    let mut m = hid_manager(bus, "corsair-hydro", json!({ "match": "1b1c:0c20" }));
    show_frames(&mut m, &pro_xt);
    assert_eq!(status(&m, "Device").led_count, Some(16));
    assert_eq!(platinum.lock().unwrap().requests, 0, "the other cooler was used");
}

#[test]
fn older_coolers_are_recognised_but_not_driven() {
    // An Asetek-made cooler is not HID: it only shows up among the USB devices.
    let usb = |pid: u16| UsbDevice {
        vid: 0x1B1C,
        pid,
        description: "Corsair Hydro Series".into(),
        driver: "WinUSB".into(),
        ..UsbDevice::default()
    };
    let m = hid_manager(SimBus { hid: Vec::new(), usb: vec![usb(0x0C07)] }, "corsair-hydro", json!({}));
    let error = wait_failure(&m, "Device");
    assert!(
        error.starts_with("Corsair Hydro H110i GTX (1b1c:0c07) is recognised, but not supported: it is made by Asetek"),
        "{error}"
    );
    assert!(error.contains("USB bulk transfers"), "{error}");
    // Listed once, although it shows up twice.
    let m = hid_manager(SimBus { hid: Vec::new(), usb: vec![usb(0x0C07), usb(0x0C07)] }, "corsair-hydro", json!({}));
    let error = wait_failure(&m, "Device");
    assert_eq!(error.matches("is recognised").count(), 1, "{error}");

    let m = hid_manager(SimBus::default(), "corsair-hydro", json!({}));
    let error = wait_failure(&m, "Device");
    assert!(error.starts_with("no Corsair Hydro Platinum, Pro XT, Elite RGB or CoolIT-made cooler found"), "{error}");
}

/// P5v4-N1 (the owner's H115i Platinum): a colour request that got no reply (lost on the way)
/// does not count as shown: it is sent again, also without another frame (a still picture, the
/// LEDs off), and the cooler shows the new colour.
#[test]
fn a_colour_without_reply_is_sent_again() {
    let cooler = Cooler::new(24);
    let mut m = hid_manager(bus_with(0x0C17, &cooler), "corsair-hydro", json!({}));
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    wait_for("red", T, || {
        m.render(&red, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        cooler.lock().unwrap().colors.iter().all(|c| *c == [255, 0, 0]).then_some(())
    });
    cooler.lock().unwrap().lose = 1;
    // One frame, then nothing.
    m.render(&|_: f32, _: f32| [0.0, 0.0, 1.0], 1.0);
    wait_for("blue", T, || cooler.lock().unwrap().colors.iter().all(|c| *c == [0, 0, 255]).then_some(()));
    assert_eq!(status(&m, "Device").state, ConnectionState::Connected);
    m.shutdown();
}
