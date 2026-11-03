//! The Corsair backend against simulated CoolIT-made coolers (`1b1c:0c04`): each request is
//! parsed command by command like the cooler's firmware would, every write outside the LED
//! registers fails the test (no cooling command may ever be sent), and replies echo each
//! command's id and operation.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::support::*;
use crate::ConnectionState;
use crate::coolit::{
    CYCLE_LEN, MIN_INTERVAL, READ_BLOCK, READ_BYTE, READ_WORD, REG_DEVICE_ID, REG_FIRMWARE, REG_LED_COLORS,
    REG_LED_COUNT, REG_LED_MODE, REG_LED_SELECT, WRITE_BLOCK, WRITE_BYTE,
};
use crate::hid::HidDevice;

const T: Duration = WAIT;

/// One LED of a simulated cooler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Led {
    mode: u8,
    colors: [u8; CYCLE_LEN],
}

/// A simulated CoolIT cooler.
#[derive(Debug, Default)]
struct CoolIt {
    device_id: u8,
    leds: Vec<Led>,
    selected: usize,
    replies: VecDeque<Vec<u8>>,
    /// Colour block writes received.
    colour_writes: usize,
    /// When each colour block write arrived.
    colour_times: Vec<Instant>,
    /// Command ids seen (never 0).
    ids: Vec<u8>,
    /// Answers nothing.
    silent: bool,
    /// Its firmware cannot read the colour block back (answers with length 0).
    no_block_read: bool,
    /// The next this many requests that write are lost: no effect, no reply.
    lose: usize,
}

impl CoolIt {
    fn new(device_id: u8, leds: usize) -> Arc<Mutex<Self>> {
        let led = Led { mode: 0x47, colors: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] };
        Arc::new(Mutex::new(Self { device_id, leds: vec![led; leds], ..Self::default() }))
    }

    fn led(&mut self) -> &mut Led {
        let i = self.selected;
        &mut self.leds[i]
    }
}

impl SimDevice for CoolIt {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        assert_eq!((data.len(), data[0]), (65, 0), "report id 0, then 64 bytes");
        let r = &data[1..];
        let end = 1 + usize::from(r[0]);
        assert!(end <= 64, "length byte {}", r[0]);
        assert!(r[end..].iter().all(|b| *b == 0), "bytes after the length: {r:?}");
        if end > 1 && matches!(r[2], WRITE_BYTE | WRITE_BLOCK) && self.lose > 0 {
            self.lose -= 1;
            return Ok(());
        }
        let mut at = 1;
        let mut reply = Vec::new();
        while at < end {
            let (id, op, register) = (r[at], r[at + 1], r[at + 2]);
            assert_ne!(id, 0, "command id 0");
            self.ids.push(id);
            at += 3;
            reply.extend_from_slice(&[id, op]);
            match op {
                WRITE_BYTE => {
                    let value = r[at];
                    at += 1;
                    match register {
                        REG_LED_SELECT => {
                            assert!(usize::from(value) < self.leds.len(), "LED {value} selected");
                            self.selected = usize::from(value);
                        }
                        REG_LED_MODE => self.led().mode = value,
                        _ => panic!("register {register:#04x} written: only LED registers may be"),
                    }
                }
                WRITE_BLOCK => {
                    let n = usize::from(r[at]);
                    assert_eq!((register, n), (REG_LED_COLORS, CYCLE_LEN), "block write");
                    let mut colors = [0; CYCLE_LEN];
                    colors.copy_from_slice(&r[at + 1..at + 1 + n]);
                    self.led().colors = colors;
                    self.colour_writes += 1;
                    self.colour_times.push(Instant::now());
                    at += 1 + n;
                }
                READ_BYTE => reply.push(match register {
                    REG_DEVICE_ID => self.device_id,
                    REG_LED_COUNT => u8::try_from(self.leds.len()).unwrap(),
                    REG_LED_MODE => self.led().mode,
                    _ => panic!("unexpected read of {register:#04x}"),
                }),
                READ_WORD => {
                    assert_eq!(register, REG_FIRMWARE);
                    reply.extend_from_slice(&[0x05, 0x12]); // 1.2.5
                }
                READ_BLOCK => {
                    let n = r[at];
                    at += 1;
                    assert_eq!((register, usize::from(n)), (REG_LED_COLORS, CYCLE_LEN));
                    if self.no_block_read {
                        reply.push(0);
                    } else {
                        reply.push(n);
                        let colors = self.led().colors;
                        reply.extend_from_slice(&colors);
                    }
                }
                _ => panic!("unexpected operation {op:#04x}"),
            }
        }
        assert_eq!(at, end, "the length byte counts the commands");
        if !self.silent {
            let mut report = vec![0u8; 65];
            report[1..=reply.len()].copy_from_slice(&reply);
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

fn hid() -> HidDevice {
    HidDevice {
        vid: 0x1B1C,
        pid: 0x0C04,
        usage_page: 0xFF00,
        usage: 0x01,
        manufacturer: "Corsair".into(),
        product: "Corsair Link TM USB Dongle".into(),
        input_len: 65,
        output_len: 65,
        path: "hid#vid_1b1c&pid_0c04".into(),
        ..HidDevice::default()
    }
}

fn manager(cooler: &Arc<Mutex<CoolIt>>) -> crate::DeviceManager {
    hid_manager(SimBus { hid: vec![(hid(), cooler.clone())], usb: Vec::new() }, "corsair-hydro", json!({}))
}

/// The static colour the cooler shows (all four cycle colours equal, static mode).
fn shown(cooler: &Arc<Mutex<CoolIt>>) -> Option<[u8; 3]> {
    let c = cooler.lock().unwrap();
    let led = c.leds[0];
    let first = [led.colors[0], led.colors[1], led.colors[2]];
    (led.mode == 0 && led.colors.chunks(3).all(|x| x == first)).then_some(first)
}

#[test]
fn the_pump_led_shows_the_colour_and_gets_its_own_back() {
    let cooler = CoolIt::new(0x41, 1);
    let mut m = manager(&cooler);
    let solid = |_: f32, _: f32| [1.0, 0.5, 0.0];
    let shown_colour = wait_for("the pump LED to show the colour", T, || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        shown(&cooler).filter(|c| *c != [0; 3])
    });
    assert_eq!(shown_colour, [255, byte(0.5), 0]);
    let s = status(&m, "Device");
    assert_eq!((s.state, s.led_count), (ConnectionState::Connected, Some(1)));
    // Off: black.
    m.all_off();
    wait_for("black", T, || (shown(&cooler) == Some([0; 3])).then_some(()));
    // Stopping writes back the mode and colours from before.
    m.shutdown();
    let c = cooler.lock().unwrap();
    assert_eq!(c.leds[0], Led { mode: 0x47, colors: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] });
    // Ids count up from one request to the next.
    assert!(c.ids.windows(2).all(|w| w[1] == w[0].wrapping_add(1) || w[1] == 20), "{:?}", c.ids);
}

#[test]
fn colour_changes_are_limited_and_unchanged_frames_are_not_resent() {
    let cooler = CoolIt::new(0x3C, 1);
    let mut m = manager(&cooler);
    let solid = |_: f32, _: f32| [0.2, 0.4, 0.6];
    wait_for("the first frame", T, || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (cooler.lock().unwrap().colour_writes > 0).then_some(())
    });
    std::thread::sleep(MIN_INTERVAL);
    let before = cooler.lock().unwrap().colour_writes;
    for _ in 0..20 {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(cooler.lock().unwrap().colour_writes, before, "identical frames were sent again");
    // Changing frames at 120 fps: at most one change per MIN_INTERVAL reaches the cooler, and
    // the last one arrives although no frame follows it.
    // The times are taken in the simulation; when two of them came late on a loaded machine
    // (`spaced` forgives one), the frames are sent again, up to three times in all (a limit that
    // lets changes through too soon fails every time).
    let mut late = Vec::new();
    for attempt in 1..=3u8 {
        let blue = f32::from(attempt) / 10.0;
        let before = cooler.lock().unwrap().colour_writes;
        let started = Instant::now();
        for i in 0..40u8 {
            let level = f32::from(i) / 40.0;
            m.render(&move |_: f32, _: f32| [level, 0.0, blue], 1.0);
            std::thread::sleep(Duration::from_millis(8));
        }
        // About 0.32 s, longer on a loaded machine (or with a coarse system timer).
        let took = started.elapsed();
        let last = [byte(0.975), 0, byte(blue)];
        wait_for("the last frame", T, || (shown(&cooler) == Some(last)).then_some(()));
        let c = cooler.lock().unwrap();
        // One change per interval while the frames came, and the last one after them.
        let most = (took.as_millis() / MIN_INTERVAL.as_millis()) as usize + 2;
        assert!(c.colour_writes - before <= most, "{} writes for 40 frames in {took:?}", c.colour_writes - before);
        match spaced(&c.colour_times[before..], MIN_INTERVAL, Duration::from_millis(5)) {
            Ok(()) => break,
            Err(e) => late.push(e),
        }
        assert!(late.len() < 3, "{late:?}");
    }
}

#[test]
fn a_hub_is_not_driven() {
    let hub = CoolIt::new(0x3D, 1);
    let m = manager(&hub);
    let error = wait_failure(&m, "Device");
    assert!(error.contains("Corsair Link Commander Mini, not a cooler"), "{error}");
    drop(m);
    assert_eq!(hub.lock().unwrap().colour_writes, 0);
}

#[test]
fn a_silent_cooler_is_reported() {
    let cooler = CoolIt::new(0x41, 1);
    cooler.lock().unwrap().silent = true;
    let m = manager(&cooler);
    let error = wait_failure(&m, "Device");
    assert!(error.contains("(1b1c:0c04): no reply to the device id request"), "{error}");
    assert!(error.contains("Corsair Link, iCUE"), "{error}");
}

#[test]
fn a_cooler_that_cannot_read_its_colours_back_gets_white() {
    let cooler = CoolIt::new(0x42, 1);
    cooler.lock().unwrap().no_block_read = true;
    let mut m = manager(&cooler);
    wait_for("a frame", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (cooler.lock().unwrap().colour_writes > 0).then_some(())
    });
    m.shutdown();
    assert_eq!(shown(&cooler), Some([255; 3]), "a static white on exit");
}

#[test]
fn the_state_from_before_survives_a_reconnect() {
    let cooler = CoolIt::new(0x40, 1);
    let mut m = manager(&cooler);
    let solid = |_: f32, _: f32| [0.0, 1.0, 0.0];
    wait_for("the first frame", T, || {
        m.render(&solid, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (shown(&cooler) == Some([0, 255, 0])).then_some(())
    });
    // The cooler stops answering: the connection fails, and comes back.
    cooler.lock().unwrap().silent = true;
    let mut level = 0.0;
    wait_for("the failure", T, || {
        level = (level + 0.1) % 1.0;
        let l = level;
        m.render(&move |_: f32, _: f32| [l, l, l], 1.0);
        std::thread::sleep(Duration::from_millis(20));
        (status(&m, "Device").state == ConnectionState::Failed).then_some(())
    });
    cooler.lock().unwrap().silent = false;
    wait_state(&m, "Device", ConnectionState::Connected);
    // On exit the state from before the first connection comes back, not Tessera's colour the
    // second connection found.
    m.shutdown();
    assert_eq!(cooler.lock().unwrap().leds[0].mode, 0x47);
}

#[test]
fn every_led_a_cooler_reports_is_driven() {
    let node = CoolIt::new(0x99, 2);
    let mut m = manager(&node);
    wait_for("both LEDs", T, || {
        m.render(&gradient, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        let c = node.lock().unwrap();
        (c.leds.iter().all(|l| l.mode == 0 && l.colors[0] != 1)).then_some(())
    });
    assert_eq!(status(&m, "Device").led_count, Some(2));
    // A row: red grows from the first LED to the second.
    let c = node.lock().unwrap();
    assert!(c.leds[0].colors[0] < c.leds[1].colors[0], "{:?}", c.leds);
}

/// P5v4-N1: a colour request that got no reply (lost on the way, or the cooler was busy) does
/// not count as shown: it is sent again, also with a still picture, until it is answered.
#[test]
fn a_colour_without_reply_is_sent_again() {
    let cooler = CoolIt::new(0x42, 1);
    let mut m = manager(&cooler);
    let red = |_: f32, _: f32| [1.0, 0.0, 0.0];
    wait_for("red", T, || {
        m.render(&red, 1.0);
        std::thread::sleep(Duration::from_millis(5));
        (shown(&cooler) == Some([255, 0, 0])).then_some(())
    });
    cooler.lock().unwrap().lose = 1;
    // One frame, then nothing: the retry must not wait for another frame.
    m.render(&|_: f32, _: f32| [0.0, 0.0, 1.0], 1.0);
    wait_for("blue", T, || (shown(&cooler) == Some([0, 0, 255])).then_some(()));
    assert_eq!(status(&m, "Device").state, ConnectionState::Connected);
    m.shutdown();
}
