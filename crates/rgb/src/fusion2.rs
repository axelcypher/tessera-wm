//! Gigabyte mainboards with RGB Fusion 2: the lighting controller on the board's internal USB
//! (ITE chips, `048d:8297`, `048d:5702`, `048d:5711` and `048d:8950`), driven over USB HID through
//! `backend = "gigabyte-fusion2"`.
//!
//! The protocol is public knowledge from OpenRGB's Gigabyte RGB Fusion 2 USB controller (commands,
//! report layouts, the zones of the boards) and liquidctl's `rgb_fusion2` driver (the effect and
//! info reports, captured from Gigabyte's software); this is an independent implementation.
//! Every request is a 64-byte feature report on the vendor collection (usage page `0xFF89`, usage
//! `0xCC`) that starts with the report id `CC` and a command:
//!
//! | command | data | meaning |
//! |---|---|---|
//! | `60` | – | info request; the next feature report read (`CC`, or `00` from some 8297s) holds the product (byte 1), the controller number (2), the firmware version (4–7), the LED count classes of the D_LED headers (8–10, a nibble each), the chip name (12–39), the colour order of D_LED1 and D_LED2 (44–47, 48–51) and the chip id (56–59) |
//! | `61` | – | 5711 only: the next report holds the colour order of D_LED3 and D_LED4 (4–7, 8–11) |
//! | `20`+z | zone mask `u32`, …, effect, brightness, colour | the effect of fixed zone z (0–7); Tessera only sends a static colour: mask `1 << z` (bytes 2–5), effect `01` (11), brightness `FF` (12), minimum `00` (13), colour `b g r 00` (14–17) |
//! | `28` | zone mask `u32` | applies the effects written for the zones of the mask |
//! | `32` | mask | which D_LED headers show the colours the host streams (bit set) instead of their effect: D_LED1 `01`, D_LED2 `02`, D_LED3 `08`, D_LED4 `10` |
//! | `34` | 3 bytes | the LED count class of each D_LED header (a nibble each, D_LED1 in the low nibble of the first byte): 0 = 32, 1 = 64, 2 = 256, 3 = 512, 4 = 1024 LEDs |
//! | `58`, `59`, `62`, `63` | byte offset `u16`, byte count, colours | colours of D_LED1–D_LED4, at most 19 LEDs per report, in the header's colour order |
//!
//! Tessera never sends anything else: no calibration (`33`), no flash write (`5E`), no beat,
//! lamp array or persistence switches (`31`, `47`, `48`) and no strip scans. The fixed zones and
//! the D_LED headers a board has are not reported by the controller; they follow from the
//! board's name (the firmware tables, as Windows keeps them) and a table of known boards, or the
//! controller's generic layout.
//!
//! When it connects, Tessera reads the info report (and the 5711's colour orders). With the
//! first frame it raises the LED count class of a D_LED header that is too small for the
//! configured `led_count` and switches the driven headers to the host's colours; after that it
//! sends only what changed: the 19-LED reports of a header that differ, the static colour of a
//! fixed zone and one apply report. At most one update goes out per [`MIN_INTERVAL`]; the
//! controller keeps the colours, so there is no keepalive. The controller cannot be asked what
//! it shows, and it forgets Tessera's setup when it is reset (when the PC wakes from standby,
//! or when another program such as OpenRGB starts): while frames come, everything – the D_LED
//! mode, raised count classes and all colours – is sent again every [`REFRESH`], and the worker
//! opens the controller anew when the PC wakes up. On exit the D_LED headers return to their
//! own effect, raised count classes are written back and the fixed zones it drove are left dark
//! (their effect from before cannot be read back). The details listed in docs/rgb.md have not
//! been verified on real hardware yet.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::fx::{Fusion2Zone, RgbBackend};
use tracing::debug;

use crate::color::Rgb;
use crate::hid::{Claim, Claims, HidBus, HidDevice, HidFilter, HidLink, Known, Selector, device_key, skipped_message};
use crate::mapping::AutoGeometry;
use crate::spec::DeviceSpec;
use crate::worker::{
    Backend, Ctx, Derived, Discovered, Entry, Failure, Frame, Link, Sink, StatusKey, Target, WorkerError,
};
use crate::{ConnectionState, DeviceStatus, Problem};

/// ITE's USB vendor id.
pub(crate) const VID: u16 = 0x048D;
/// Usage page of the lighting collection.
pub(crate) const USAGE_PAGE: u16 = 0xFF89;
/// Usage of the lighting collection (the controller has other collections on the same page).
pub(crate) const USAGE: u16 = 0xCC;
/// Report id of every request.
pub(crate) const REPORT_ID: u8 = 0xCC;
/// Length of a feature report, report id included.
pub(crate) const REPORT_LEN: usize = 64;

pub(crate) const CMD_INFO: u8 = 0x60;
pub(crate) const CMD_CALIBRATION: u8 = 0x61;
/// The effect of fixed zone `z` is command `CMD_EFFECT + z`.
pub(crate) const CMD_EFFECT: u8 = 0x20;
pub(crate) const CMD_APPLY: u8 = 0x28;
pub(crate) const CMD_STRIP_MODE: u8 = 0x32;
pub(crate) const CMD_LED_COUNT: u8 = 0x34;
/// The colour reports of D_LED1–D_LED4.
pub(crate) const STRIP_COMMANDS: [u8; 4] = [0x58, 0x59, 0x62, 0x63];
/// The bits of D_LED1–D_LED4 in [`CMD_STRIP_MODE`].
pub(crate) const STRIP_BITS: [u8; 4] = [0x01, 0x02, 0x08, 0x10];
/// Effect type: one static colour.
pub(crate) const EFFECT_STATIC: u8 = 0x01;
/// LEDs per colour report of a D_LED header (57 bytes).
pub(crate) const LEDS_PER_REPORT: usize = 19;
/// Shortest time between two updates (at most 30 per second).
pub(crate) const MIN_INTERVAL: Duration = Duration::from_millis(33);
/// Time the controller gets after switching the D_LED headers (as OpenRGB waits).
const MODE_SETTLE: Duration = Duration::from_millis(50);
/// While frames come, everything is sent again after this long: a reset of the controller (or
/// another program) may have undone it unnoticed. A few reports.
pub(crate) const REFRESH: Duration = Duration::from_secs(2);
/// Info requests tried before the handshake fails.
const ATTEMPTS: usize = 3;
/// Updates that may fail in a row before the connection counts as broken.
const MAX_FAILED: u8 = 3;

/// The controller chip, from the product id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chip {
    It8297,
    It5702,
    It5711,
    It8950,
}

impl Chip {
    /// Product ids of the supported controllers.
    pub(crate) const PIDS: [u16; 4] = [0x8297, 0x5702, 0x5711, 0x8950];

    pub(crate) fn from_ids(vid: u16, pid: u16) -> Option<Self> {
        if vid != VID {
            return None;
        }
        Some(match pid {
            0x8297 => Self::It8297,
            0x5702 => Self::It5702,
            0x5711 => Self::It5711,
            0x8950 => Self::It8950,
            _ => return None,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::It8297 => "ITE 8297",
            Self::It5702 => "ITE 5702",
            Self::It5711 => "ITE 5711",
            Self::It8950 => "ITE 8950",
        }
    }

    /// The most LEDs a D_LED header of this chip drives (OpenRGB: "IT57xx only supports 256 LED
    /// strings").
    pub(crate) fn max_leds(self) -> u16 {
        match self {
            Self::It8297 => 1024,
            Self::It5702 | Self::It5711 | Self::It8950 => 256,
        }
    }

    /// The zones this chip offers, for `tesserac fx usb-devices`.
    fn zones_text(self) -> &'static str {
        match self {
            Self::It8297 | Self::It5702 => "zones D_LED1, D_LED2 and the board's fixed zones LED1–LED8",
            Self::It5711 => "zones D_LED1–D_LED4 and the board's fixed zones LED1–LED5",
            Self::It8950 => "zones D_LED1 and D_LED2",
        }
    }
}

/// What Tessera knows about a Fusion 2 controller.
pub(crate) fn identify(vid: u16, pid: u16) -> Option<Known> {
    Chip::from_ids(vid, pid).map(|chip| Known {
        model: format!("Gigabyte RGB Fusion 2 controller ({})", chip.name()),
        backend: Some(RgbBackend::GigabyteFusion2),
        note: format!(
            "backend = \"gigabyte-fusion2\" ({}; Tessera reads which board it is when it connects)",
            chip.zones_text()
        ),
    })
}

// ----- reports -----

/// A request: the report id, `command` and `data` (cut to the report), zeros after it.
fn report(command: u8, data: &[u8]) -> [u8; REPORT_LEN] {
    let mut r = [0u8; REPORT_LEN];
    r[0] = REPORT_ID;
    r[1] = command;
    let n = data.len().min(REPORT_LEN - 2);
    r[2..2 + n].copy_from_slice(&data[..n]);
    r
}

/// The info request.
pub(crate) fn info_request() -> [u8; REPORT_LEN] {
    report(CMD_INFO, &[])
}

/// The request for the 5711's colour orders of D_LED3 and D_LED4.
pub(crate) fn calibration_request() -> [u8; REPORT_LEN] {
    report(CMD_CALIBRATION, &[])
}

/// A static `color` for fixed zone `zone` (0–7).
pub(crate) fn static_color(zone: u8, color: Rgb) -> [u8; REPORT_LEN] {
    let mut r = report(CMD_EFFECT + (zone & 7), &(1u32 << (zone & 7)).to_le_bytes());
    r[11] = EFFECT_STATIC;
    r[12] = 0xFF;
    r[13] = 0x00;
    let [red, green, blue] = color;
    r[14..18].copy_from_slice(&[blue, green, red, 0]);
    r
}

/// Applies the effects written for the fixed zones of `mask`.
pub(crate) fn apply(mask: u8) -> [u8; REPORT_LEN] {
    report(CMD_APPLY, &u32::from(mask).to_le_bytes())
}

/// Which D_LED headers show the host's colours (bits of [`STRIP_BITS`]).
pub(crate) fn strip_mode(bits: u8) -> [u8; REPORT_LEN] {
    report(CMD_STRIP_MODE, &[bits])
}

/// The LED count classes of the D_LED headers.
pub(crate) fn led_counts(counts: [u8; 3]) -> [u8; REPORT_LEN] {
    report(CMD_LED_COUNT, &counts)
}

/// The colour report of D_LED header `strip` (0–3) for the LEDs from `first` on (at most
/// [`LEDS_PER_REPORT`] colours), in the header's colour `order`.
pub(crate) fn strip_colors(strip: u8, order: Order, first: usize, colors: &[Rgb]) -> [u8; REPORT_LEN] {
    let colors = &colors[..colors.len().min(LEDS_PER_REPORT)];
    let mut r = [0u8; REPORT_LEN];
    r[0] = REPORT_ID;
    r[1] = STRIP_COMMANDS[usize::from(strip & 3)];
    r[2..4].copy_from_slice(&u16::try_from(first * 3).unwrap_or(u16::MAX).to_le_bytes());
    r[4] = u8::try_from(colors.len() * 3).unwrap_or(0);
    for (i, [red, green, blue]) in colors.iter().enumerate() {
        let at = 5 + i * 3;
        r[at + order.r] = *red;
        r[at + order.g] = *green;
        r[at + order.b] = *blue;
    }
    r
}

/// The LED count class for `leds` LEDs.
pub(crate) fn count_class(leds: usize) -> u8 {
    match leds {
        0..=32 => 0,
        33..=64 => 1,
        65..=256 => 2,
        257..=512 => 3,
        _ => 4,
    }
}

/// The class of D_LED header `strip` in the count bytes.
pub(crate) fn class_of(counts: [u8; 3], strip: u8) -> u8 {
    let byte = counts[usize::from(strip / 2) % 3];
    if strip.is_multiple_of(2) { byte & 0x0F } else { byte >> 4 }
}

fn with_class(mut counts: [u8; 3], strip: u8, class: u8) -> [u8; 3] {
    let byte = &mut counts[usize::from(strip / 2) % 3];
    *byte = if strip.is_multiple_of(2) { (*byte & 0xF0) | (class & 0x0F) } else { (*byte & 0x0F) | (class << 4) };
    counts
}

/// Where red, green and blue go within the three bytes of an LED.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Order {
    pub r: usize,
    pub g: usize,
    pub b: usize,
}

impl Order {
    /// The order of most addressable strips, used when the controller reports none.
    pub(crate) const GRB: Self = Self { r: 1, g: 0, b: 2 };

    /// A colour order as the controller stores it (`u32` little endian: the positions of blue,
    /// green and red, then 0); `None` if it is not a valid order.
    pub(crate) fn decode(bytes: [u8; 4]) -> Option<Self> {
        let [b, g, r, reserved] = bytes;
        let (r, g, b) = (usize::from(r), usize::from(g), usize::from(b));
        (reserved == 0 && r < 3 && g < 3 && b < 3 && r != g && g != b && r != b).then_some(Self { r, g, b })
    }

    /// `"GRB"` and the like.
    fn name(self) -> String {
        let mut name = ['?'; 3];
        name[self.r] = 'R';
        name[self.g] = 'G';
        name[self.b] = 'B';
        name.iter().collect()
    }
}

/// A colour order from bytes `at..at + 4` of a reply.
fn order_at(reply: &[u8], at: usize) -> Option<Order> {
    reply.get(at..at + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()).and_then(Order::decode)
}

/// What the controller tells in reply to [`info_request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Info {
    pub product: u8,
    /// Which controller of the board it is (some boards have two).
    pub device_num: u8,
    pub firmware: [u8; 4],
    /// The LED count classes of the D_LED headers.
    pub counts: [u8; 3],
    pub support: u8,
    /// The chip's own name, e.g. `IT8297BX-GBX570`.
    pub name: String,
    /// The colour orders of D_LED1 and D_LED2 (`None`: not valid).
    pub orders: [Option<Order>; 2],
    pub chip_id: u32,
}

impl Info {
    /// Parses the reply to the info request (report id first); `None` if it is not one.
    pub(crate) fn parse(r: &[u8]) -> Option<Self> {
        if r.len() < REPORT_LEN || !matches!(r[0], REPORT_ID | 0x00) {
            return None;
        }
        let name: Vec<u8> = r[12..40].iter().copied().take_while(|b| *b != 0).collect();
        Some(Self {
            product: r[1],
            device_num: r[2],
            firmware: [r[4], r[5], r[6], r[7]],
            counts: [r[8], r[9], r[10]],
            support: r[11],
            name: String::from_utf8_lossy(&name).trim().to_owned(),
            orders: [order_at(r, 44), order_at(r, 48)],
            chip_id: u32::from_le_bytes([r[56], r[57], r[58], r[59]]),
        })
    }

    /// The firmware version, lowest byte first, as OpenRGB and liquidctl show it.
    pub(crate) fn firmware_text(&self) -> String {
        self.firmware.iter().map(u8::to_string).collect::<Vec<_>>().join(".")
    }
}

// ----- zones and boards -----

/// A D_LED header (addressable LEDs) of a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StripZone {
    /// 0–3: D_LED1–D_LED4.
    pub index: u8,
    /// What it is on the board (empty: just the header).
    pub name: &'static str,
    /// The LED count, for LEDs that are part of the board.
    pub leds: Option<u16>,
}

/// A fixed zone (one colour) of a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FixedZone {
    /// 0–7: LED1–LED8.
    pub index: u8,
    /// What it lights on the board (empty: unknown).
    pub name: &'static str,
}

const fn strip(index: u8, name: &'static str, leds: Option<u16>) -> StripZone {
    StripZone { index, name, leds }
}

const fn fixed(index: u8, name: &'static str) -> FixedZone {
    FixedZone { index, name }
}

/// The zones of one board, as Tessera found them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    /// The board the layout belongs to (`None`: the controller's generic layout).
    pub board: Option<&'static str>,
    pub strips: Vec<StripZone>,
    pub fixed: Vec<FixedZone>,
}

impl Layout {
    /// "D_LED1, D_LED2, LED1 (I/O cover), …".
    pub(crate) fn describe(&self) -> String {
        let named = |id: String, name: &str| if name.is_empty() { id } else { format!("{id} ({name})") };
        let strips = self.strips.iter().map(|z| named(Fusion2Zone::Strip(z.index).to_string(), z.name));
        let fixed = self.fixed.iter().map(|z| named(Fusion2Zone::Fixed(z.index).to_string(), z.name));
        let all: Vec<String> = strips.chain(fixed).collect();
        if all.is_empty() { "none".into() } else { all.join(", ") }
    }

    /// The fixed zones as a mask.
    fn fixed_mask(&self) -> u8 {
        self.fixed.iter().fold(0, |m, z| m | bit(z.index))
    }
}

/// A known board (on an 8297 controller).
struct Board {
    /// Its product names, as in the firmware tables.
    names: &'static [&'static str],
    /// Which controller of the board.
    device_num: u8,
    strips: &'static [StripZone],
    fixed: &'static [FixedZone],
}

const D_LED1: StripZone = strip(0, "", None);
const D_LED2: StripZone = strip(1, "", None);
const D_LED1_2: StripZone = strip(0, "D_LED1 and D_LED2 headers", None);
const IO_COVER_6: StripZone = strip(1, "I/O cover", Some(6));
const IO_COVER: &str = "I/O cover";
const PCIE: &str = "PCIe accent";
const CHIPSET: &str = "chipset accent";
const LED_C1_C2: &str = "LED_C1/LED_C2 headers";
const LED_CPU: &str = "LED_CPU header";

/// The boards whose zones are known, from OpenRGB's table of Gigabyte boards with an 8297
/// controller. Boards that are not listed get the generic layout of their controller.
static BOARDS: [Board; 15] = [
    Board {
        names: &["B450 GAMING X", "B450M DS3H WIFI"],
        device_num: 0,
        strips: &[D_LED1_2],
        fixed: &[fixed(1, LED_CPU), fixed(4, "LED_C header")],
    },
    Board {
        names: &["Z390 I AORUS PRO WIFI"],
        device_num: 0,
        strips: &[D_LED1, D_LED2],
        fixed: &[fixed(2, "board accent, right side"), fixed(4, "LED_C header")],
    },
    Board {
        names: &["X570 GAMING X"],
        device_num: 0,
        strips: &[D_LED1, D_LED2],
        fixed: &[fixed(2, LED_CPU), fixed(4, LED_C1_C2)],
    },
    Board {
        names: &["TRX40 AORUS MASTER", "TRX40 DESIGNARE"],
        device_num: 0,
        strips: &[D_LED1, D_LED2],
        fixed: &[fixed(0, IO_COVER), fixed(1, "LED_C1 header"), fixed(4, "LED_C2 header")],
    },
    Board {
        names: &["TRX40 AORUS PRO WIFI"],
        device_num: 0,
        strips: &[D_LED1, D_LED2],
        fixed: &[fixed(0, IO_COVER), fixed(1, "LED_C1 header"), fixed(3, PCIE), fixed(4, "LED_C2 header")],
    },
    Board {
        names: &["X570 AORUS MASTER"],
        device_num: 0,
        strips: &[D_LED1_2, IO_COVER_6],
        fixed: &[fixed(3, PCIE), fixed(4, LED_C1_C2)],
    },
    Board {
        names: &["Z390 AORUS ULTRA"],
        device_num: 0,
        strips: &[D_LED1_2],
        fixed: &[
            fixed(0, IO_COVER),
            fixed(1, "XMP logo"),
            fixed(2, CHIPSET),
            fixed(3, "AMP-UP logo"),
            fixed(4, LED_C1_C2),
        ],
    },
    Board {
        names: &["Z390 AORUS ELITE", "Z390 AORUS PRO", "Z390 AORUS PRO WIFI"],
        device_num: 0,
        strips: &[D_LED1_2],
        fixed: &[fixed(0, IO_COVER), fixed(1, "RAM accent"), fixed(2, CHIPSET), fixed(3, PCIE), fixed(4, LED_C1_C2)],
    },
    Board {
        names: &[
            "X570 AORUS ELITE",
            "X570 AORUS ELITE WIFI",
            "X570 AORUS PRO",
            "X570 AORUS PRO WIFI",
            "X570 AORUS ULTRA",
        ],
        device_num: 0,
        strips: &[D_LED1, D_LED2],
        fixed: &[fixed(0, IO_COVER), fixed(1, LED_CPU), fixed(3, PCIE), fixed(4, LED_C1_C2)],
    },
    Board {
        names: &["X570 AORUS XTREME"],
        device_num: 0,
        strips: &[D_LED1_2, IO_COVER_6],
        fixed: &[fixed(2, PCIE), fixed(3, CHIPSET), fixed(4, LED_C1_C2)],
    },
    Board {
        names: &["X570 I AORUS PRO WIFI"],
        device_num: 0,
        strips: &[strip(0, "D_LED header", None)],
        fixed: &[
            fixed(0, "board accent, right side, top"),
            fixed(1, "board accent, right side, upper middle"),
            fixed(2, "board accent, right side, lower middle"),
            fixed(3, "board accent, right side, bottom"),
            fixed(4, "LED_C header"),
        ],
    },
    Board {
        names: &["Z390 AORUS MASTER", "Z390 AORUS MASTER G2 EDITION"],
        device_num: 0,
        strips: &[D_LED1_2, IO_COVER_6],
        fixed: &[fixed(2, CHIPSET), fixed(3, PCIE), fixed(4, LED_C1_C2)],
    },
    Board {
        names: &["Z390 AORUS XTREME", "Z390 AORUS XTREME WATERFORCE", "Z390 AORUS XTREME WATERFORCE 5G"],
        device_num: 0,
        strips: &[D_LED1_2],
        fixed: &[
            fixed(1, "XMP logo"),
            fixed(2, "XTREME logo"),
            fixed(3, "ESS logo"),
            fixed(4, LED_C1_C2),
            fixed(6, CHIPSET),
            fixed(7, "board accent, right side"),
        ],
    },
    Board {
        names: &["TRX40 AORUS XTREME"],
        device_num: 0,
        strips: &[D_LED1, strip(1, "D_LED2 header with two LEDs of the board", None)],
        fixed: &[fixed(1, "LED_C1 header"), fixed(4, "LED_C2 header")],
    },
    Board {
        names: &["TRX40 AORUS XTREME"],
        device_num: 1,
        strips: &[],
        fixed: &[fixed(2, "AORUS logo"), fixed(3, CHIPSET), fixed(7, "board accent, right side")],
    },
];

/// The zones of the board `board` (its product name, if known) with this controller.
pub(crate) fn layout(chip: Chip, device_num: u8, board: Option<&str>) -> Layout {
    if chip == Chip::It8297
        && let Some(wanted) = board.map(str::trim)
        && let Some((known, name)) = BOARDS
            .iter()
            .filter(|b| b.device_num == device_num)
            .find_map(|b| b.names.iter().find(|n| n.eq_ignore_ascii_case(wanted)).map(|n| (b, *n)))
    {
        return Layout { board: Some(name), strips: known.strips.to_vec(), fixed: known.fixed.to_vec() };
    }
    let headers = |n: u8| (0..n).map(|i| strip(i, "", None)).collect();
    let zones = |indices: &[u8]| indices.iter().map(|&i| fixed(i, "")).collect();
    // LED6 and LED7 (and on the 5711 also LED8 and up) are the effect registers of the D_LED
    // headers, or lights whose kind is not known; the generic layouts leave them out.
    let (strips, fixed) = match (chip, device_num) {
        (Chip::It8297 | Chip::It5702, 0) => (headers(2), zones(&[0, 1, 2, 3, 4, 7])),
        (Chip::It8297 | Chip::It5702, _) => (Vec::new(), zones(&[0, 1, 2, 3, 4, 5, 6, 7])),
        (Chip::It5711, 0) => (headers(4), zones(&[0, 1, 2, 3, 4])),
        (Chip::It5711, _) => (Vec::new(), zones(&[0, 1, 2, 3, 4])),
        (Chip::It8950, _) => (headers(2), Vec::new()),
    };
    Layout { board: None, strips, fixed }
}

/// Which LEDs of the controller a render target drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// D_LED header 0–3, all LEDs of the target.
    Strip(u8),
    /// The fixed zones of the mask (bit z: LED z + 1), one LED each, in ascending order.
    Fixed(u8),
}

fn bit(index: u8) -> u8 {
    1u8.checked_shl(u32::from(index)).unwrap_or(0)
}

/// The indices of the bits set in `mask`, ascending.
fn indices(mask: u8) -> impl Iterator<Item = u8> {
    (0..8u8).filter(move |i| mask & bit(*i) != 0)
}

/// The zone a device names (`None`: the board's fixed zones; `Err`: the name is not a zone).
pub(crate) fn zone_of(spec: &DeviceSpec) -> Result<Option<Fusion2Zone>, String> {
    match spec.zone.as_deref() {
        None => Ok(None),
        Some(z) => Fusion2Zone::parse(z).map(Some).ok_or_else(|| {
            format!("unknown zone '{z}': D_LED1–D_LED4 (addressable headers) or LED1–LED8 (fixed zones)")
        }),
    }
}

/// The controller found by a worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub label: String,
    pub chip: Chip,
    pub layout: Layout,
}

/// What each device of a worker drives, in device order: the part and its LED count, or why
/// it cannot be driven.
pub(crate) fn assign(specs: &[DeviceSpec], found: &Found) -> Vec<Result<(Part, usize), String>> {
    let layout = &found.layout;
    let zones: Vec<Result<Option<Fusion2Zone>, String>> = specs.iter().map(zone_of).collect();
    let named = zones.iter().fold(0u8, |m, z| match z {
        Ok(Some(Fusion2Zone::Fixed(i))) => m | bit(*i),
        _ => m,
    });
    let board = layout.board.map(|b| format!(" on the {b}")).unwrap_or_default();
    let missing = |zone: Fusion2Zone| {
        format!("the {} has no zone {zone}{board} (zones: {})", found.chip.name(), layout.describe())
    };
    let mut used: Vec<Option<Fusion2Zone>> = Vec::new();
    specs
        .iter()
        .zip(zones)
        .map(|(spec, zone)| {
            let zone = zone?;
            if used.contains(&zone) {
                let (what, verb) = zone.map_or(("the fixed zones".to_owned(), "are"), |z| (format!("zone {z}"), "is"));
                return Err(format!("{what} of the controller {verb} already driven by another device"));
            }
            used.push(zone);
            match zone {
                None => {
                    let mask = layout.fixed_mask() & !named;
                    match mask.count_ones() {
                        0 if layout.fixed.is_empty() => Err(format!(
                            "the {}{board} has no fixed zones: set zone = \"D_LED1\" (zones: {})",
                            found.chip.name(),
                            layout.describe()
                        )),
                        0 => Err("every fixed zone of the board is driven by another device".into()),
                        n => Ok((Part::Fixed(mask), n as usize)),
                    }
                }
                Some(Fusion2Zone::Fixed(i)) if layout.fixed.iter().any(|z| z.index == i) => {
                    Ok((Part::Fixed(bit(i)), 1))
                }
                Some(Fusion2Zone::Strip(i)) => {
                    let header =
                        layout.strips.iter().find(|z| z.index == i).ok_or_else(|| missing(Fusion2Zone::Strip(i)))?;
                    let leds = spec.led_count.or(header.leds.map(u32::from)).ok_or_else(|| {
                        format!("zone D_LED{} needs led_count (the number of LEDs on the strip)", u16::from(i) + 1)
                    })?;
                    let max = found.chip.max_leds();
                    if leds == 0 || leds > u32::from(max) {
                        return Err(format!(
                            "led_count {leds}: a D_LED header of the {} drives 1–{max} LEDs",
                            found.chip.name()
                        ));
                    }
                    Ok((Part::Strip(i), leds as usize))
                }
                Some(zone) => Err(missing(zone)),
            }
        })
        .collect()
}

/// Targets and statuses of the devices of one controller.
pub(crate) fn derive(specs: &[DeviceSpec], link: &Link, discovered: &Discovered) -> Derived {
    let mut out = Derived::default();
    let found = match discovered {
        Discovered::Fusion2(f) => Some(f),
        _ => None,
    };
    let assigned = found.map(|f| assign(specs, f));
    let connected = link.state == ConnectionState::Connected;
    for (i, spec) in specs.iter().enumerate() {
        let mut status = DeviceStatus {
            name: spec.name.clone(),
            backend: RgbBackend::GigabyteFusion2,
            state: link.state,
            led_count: None,
            error: link.error.clone(),
            controller: None,
            problem: link.problem,
            activity: crate::Activity::default(),
        };
        match assigned.as_ref().and_then(|a| a.get(i)) {
            Some(Ok((part, leds))) => {
                out.targets.push(Target {
                    name: spec.name.clone(),
                    placement: spec.placement.clone(),
                    calibration: spec.calibration,
                    led_count: *leds,
                    geometry: Arc::new(AutoGeometry::Line),
                    sink: Sink::Fusion2(*part),
                });
                status.led_count = u32::try_from(*leds).ok();
            }
            Some(Err(e)) if connected => {
                status.state = ConnectionState::Failed;
                status.error = Some(e.clone());
                status.problem = Some(crate::Problem::Config);
            }
            _ => {}
        }
        out.statuses.push(Entry { key: StatusKey::Configured(spec.index), status });
    }
    out
}

// ----- the session -----

/// Colours per D_LED header and fixed zone (`None`: not driven, or not known).
#[derive(Debug, Clone, Default, PartialEq)]
struct State {
    strips: [Option<Vec<Rgb>>; 4],
    fixed: [Option<Rgb>; 8],
}

impl State {
    /// The colours of a frame (all targets, in target order) per header and zone.
    fn of(targets: &[Target], colors: &[Rgb]) -> Self {
        let mut state = Self::default();
        let mut at = 0;
        for target in targets {
            let part = colors.get(at..at + target.led_count).unwrap_or_default();
            at += target.led_count;
            match target.sink {
                Sink::Fusion2(Part::Strip(i)) => {
                    if let Some(slot) = state.strips.get_mut(usize::from(i)) {
                        *slot = Some(part.to_vec());
                    }
                }
                Sink::Fusion2(Part::Fixed(mask)) => {
                    for (k, i) in indices(mask).enumerate() {
                        state.fixed[usize::from(i)] = part.get(k).copied();
                    }
                }
                _ => {}
            }
        }
        state
    }

    /// The D_LED headers with colours.
    fn strip_bits(&self) -> u8 {
        self.strips.iter().zip(STRIP_BITS).filter(|(s, _)| s.is_some()).fold(0, |m, (_, b)| m | b)
    }
}

/// An open controller.
pub(crate) struct Session {
    link: Box<dyn HidLink>,
    label: String,
    /// The colour order of each D_LED header.
    orders: [Order; 4],
    /// The LED count classes the controller has now, and before Tessera raised any.
    counts: [u8; 3],
    original_counts: [u8; 3],
    /// What the controller shows (`None`: not driven, or not known after a failed report).
    sent: State,
    /// An update waiting for [`MIN_INTERVAL`], or for a retry.
    pending: Option<State>,
    last_write: Option<Instant>,
    /// The D_LED headers switched to the host's colours.
    strip_bits: u8,
    /// A D_LED mode or LED count report was sent (it may have taken effect even if it failed):
    /// handed back on exit.
    strips_touched: bool,
    counts_touched: bool,
    /// The fixed zones that were sent a colour.
    fixed_touched: u8,
    /// When everything is sent again ([`REFRESH`]).
    refresh_at: Instant,
    /// Raised LED count classes are to be sent again with the next switch of the D_LED headers.
    recount: bool,
    /// Updates that failed in a row.
    failures: u8,
    /// No other worker drives the controller while the session lasts.
    _claim: Claim,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("label", &self.label).field("strip_bits", &self.strip_bits).finish()
    }
}

impl Session {
    fn send(&mut self, report: &[u8; REPORT_LEN]) -> io::Result<()> {
        self.link.set_feature(report)
    }

    /// Whether the controller shows `state` (as far as Tessera knows).
    fn showing(&self, state: &State) -> bool {
        state.strips.iter().zip(&self.sent.strips).all(|(d, s)| d.is_none() || d == s)
            && state.fixed.iter().zip(&self.sent.fixed).all(|(d, s)| d.is_none() || d == s)
    }

    /// Forgets what the controller shows, so that the next update sends everything again: the
    /// D_LED mode, raised LED count classes and all colours. A reset of the controller (waking
    /// from standby) or another program may have changed them without Tessera noticing.
    fn forget(&mut self) {
        self.sent = State::default();
        self.strip_bits = 0;
        self.recount = true;
        self.refresh_at = Instant::now() + REFRESH;
    }

    /// Shows `state` unless it is shown already; an update sooner than [`MIN_INTERVAL`] after
    /// the last one waits for [`Self::tick`]. Every [`REFRESH`] everything is sent again.
    fn show(&mut self, state: State) -> Result<(), String> {
        if Instant::now() >= self.refresh_at {
            debug!("{}: sending everything again", self.label);
            self.forget();
        }
        if self.showing(&state) {
            self.pending = None;
            return Ok(());
        }
        if self.last_write.is_some_and(|t| t.elapsed() < MIN_INTERVAL) {
            self.pending = Some(state);
            return Ok(());
        }
        self.write(state)
    }

    /// Shows `state` before it returns (after the shortest gap since the last update), retrying
    /// a failed report: "off" is confirmed only once the black was sent.
    fn show_now(&mut self, state: State, ctx: &Ctx) -> Result<(), WorkerError> {
        loop {
            if self.showing(&state) {
                self.pending = None;
                return Ok(());
            }
            if let Some(at) = self.last_write.map(|t| t + MIN_INTERVAL)
                && !ctx.sleep_until(at)
            {
                return Err(WorkerError::Stopped);
            }
            self.write(state.clone()).map_err(WorkerError::no_reply)?;
            if self.pending.is_none() {
                return Ok(());
            }
        }
    }

    /// Sends what differs from what the controller shows. A failed report is retried with the
    /// next update; [`MAX_FAILED`] failures in a row end the connection.
    fn write(&mut self, state: State) -> Result<(), String> {
        self.pending = None;
        self.last_write = Some(Instant::now());
        match self.write_strips(&state).and_then(|()| self.write_fixed(&state)) {
            Ok(()) => {
                self.failures = 0;
                Ok(())
            }
            Err(e) => {
                self.failures += 1;
                if self.failures >= MAX_FAILED {
                    return Err(format!("{} stopped accepting reports: {e}", self.label));
                }
                debug!("{}: a report failed ({e}); sent again with the next update", self.label);
                self.pending = Some(state);
                Ok(())
            }
        }
    }

    /// Raises count classes that are too small and switches the D_LED headers of `bits` to the
    /// host's colours.
    fn take_strips(&mut self, bits: u8, state: &State) -> io::Result<()> {
        let mut counts = self.counts;
        for (i, colors) in (0u8..).zip(&state.strips) {
            if let Some(colors) = colors
                && count_class(colors.len()) > class_of(counts, i)
            {
                counts = with_class(counts, i, count_class(colors.len()));
            }
        }
        // After `forget`, raised classes are sent again (a reset brings back the old ones).
        if counts != self.counts || (self.recount && counts != self.original_counts) {
            debug!("{}: LED count classes {:02x?} -> {counts:02x?}", self.label, self.counts);
            // Handed back on exit also if the report seems to fail; sent again until it works.
            self.counts_touched = true;
            self.send(&led_counts(counts))?;
            self.counts = counts;
        }
        self.recount = false;
        self.strips_touched = true;
        self.send(&strip_mode(bits))?;
        self.strip_bits = bits;
        std::thread::sleep(MODE_SETTLE);
        Ok(())
    }

    fn write_strips(&mut self, state: &State) -> io::Result<()> {
        let wanted = state.strip_bits();
        if wanted & !self.strip_bits != 0 {
            self.take_strips(self.strip_bits | wanted, state)?;
        }
        for (i, colors) in (0u8..).zip(&state.strips) {
            let Some(colors) = colors else { continue };
            let slot = usize::from(i);
            // A failed report leaves the header unknown: it is sent again in full.
            let previous = self.sent.strips[slot].take().filter(|p| p.len() == colors.len());
            for (chunk, part) in colors.chunks(LEDS_PER_REPORT).enumerate() {
                let first = chunk * LEDS_PER_REPORT;
                if previous.as_ref().is_some_and(|p| p.get(first..first + part.len()) == Some(part)) {
                    continue;
                }
                let report = strip_colors(i, self.orders[slot], first, part);
                self.send(&report)?;
            }
            self.sent.strips[slot] = Some(colors.clone());
        }
        Ok(())
    }

    fn write_fixed(&mut self, state: &State) -> io::Result<()> {
        let mut mask = 0u8;
        for (i, color) in (0u8..).zip(state.fixed) {
            let slot = usize::from(i);
            let Some(color) = color else { continue };
            if self.sent.fixed[slot] == Some(color) {
                continue;
            }
            self.sent.fixed[slot] = None;
            self.send(&static_color(i, color))?;
            // Only a zone whose colour was sent is applied, so only such a zone shows Tessera's
            // colours and needs to be handed back.
            self.fixed_touched |= bit(i);
            mask |= bit(i);
        }
        if mask != 0 {
            self.send(&apply(mask))?;
            for i in indices(mask) {
                self.sent.fixed[usize::from(i)] = state.fixed[usize::from(i)];
            }
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<(), String> {
        if self.next_tick().is_some_and(|at| Instant::now() >= at)
            && let Some(state) = self.pending.take()
        {
            self.write(state)?;
        }
        Ok(())
    }

    fn next_tick(&self) -> Option<Instant> {
        self.pending.as_ref().map(|_| self.last_write.map_or_else(Instant::now, |t| t + MIN_INTERVAL))
    }

    /// Hands the controller back: the fixed zones Tessera drove go dark (their effect from
    /// before cannot be read back), the D_LED headers return to their own effect and raised
    /// LED count classes are written back.
    ///
    /// A black report or the apply that fails is sent once more. Only the zones whose black was
    /// accepted are applied: an apply for another zone would show whatever its effect register
    /// holds (Tessera's last colour, or a colour the host never wrote).
    fn restore(&mut self) {
        let mut problems = Vec::new();
        let mut dark = 0u8;
        for i in indices(self.fixed_touched) {
            let black = static_color(i, [0; 3]);
            match self.send(&black).or_else(|_| self.send(&black)) {
                Ok(()) => dark |= bit(i),
                Err(e) => problems.push(format!("LED{}: {e}", u16::from(i) + 1)),
            }
        }
        let applied = apply(dark);
        if dark != 0
            && let Err(e) = self.send(&applied).or_else(|_| self.send(&applied))
        {
            problems.push(format!("apply: {e}"));
        }
        if self.strips_touched {
            if let Err(e) = self.send(&strip_mode(0)) {
                problems.push(format!("D_LED headers: {e}"));
            }
            std::thread::sleep(MODE_SETTLE);
        }
        if (self.counts_touched || self.counts != self.original_counts)
            && let Err(e) = self.send(&led_counts(self.original_counts))
        {
            problems.push(format!("LED counts: {e}"));
        }
        if !problems.is_empty() {
            debug!("{}: cannot hand everything back: {}", self.label, problems.join("; "));
        }
    }
}

/// Sends the info request and reads the reply.
fn read_info(link: &mut dyn HidLink) -> Result<Info, Failure> {
    let mut problem = String::from("no reply");
    for _ in 0..ATTEMPTS {
        link.set_feature(&info_request())
            .map_err(|e| Failure::new(crate::worker::usb_problem(&e), format!("cannot talk to it: {e}")))?;
        match link.get_feature(REPORT_ID) {
            Ok(reply) => match Info::parse(&reply) {
                Some(info) => return Ok(info),
                None => {
                    let head = &reply[..reply.len().min(4)];
                    problem = format!("an unexpected reply ({} bytes, {head:02x?} …)", reply.len());
                }
            },
            Err(e) => problem = format!("no reply ({e})"),
        }
    }
    Err(format!(
        "{problem} to the info request (is RGB Fusion, Gigabyte Control Center, OpenRGB or SignalRGB using it?)"
    )
    .into())
}

/// Opens `device` and reads what the controller tells; nothing is written but the requests.
fn handshake(
    bus: &dyn HidBus,
    device: &HidDevice,
    chip: Chip,
    board: Option<&str>,
    saved: &mut HashMap<String, [u8; 3]>,
    claim: Claim,
) -> Result<(Session, Found), Failure> {
    let mut link =
        bus.open(device).map_err(|e| Failure::new(crate::worker::usb_problem(&e), format!("cannot open it: {e}")))?;
    let info = read_info(link.as_mut())?;
    let mut orders = [info.orders[0], info.orders[1], None, None];
    if chip == Chip::It5711 {
        let reply = link.set_feature(&calibration_request()).and_then(|()| link.get_feature(REPORT_ID));
        match reply {
            Ok(r) if r.len() >= 12 => {
                orders[2] = order_at(&r, 4);
                orders[3] = order_at(&r, 8);
            }
            Ok(r) => debug!("{}: a colour order reply of {} bytes", chip.name(), r.len()),
            Err(e) => debug!("{}: no colour orders of D_LED3 and D_LED4 ({e})", chip.name()),
        }
    }
    let name = if info.name.is_empty() { chip.name() } else { info.name.as_str() };
    let label = format!("Gigabyte RGB Fusion 2 ({:04x}:{:04x}, {name})", device.vid, device.pid);
    let layout = layout(chip, info.device_num, board);
    let order_names: Vec<String> =
        orders.iter().map(|o| o.map_or_else(|| "unknown (GRB)".into(), Order::name)).collect();
    debug!(
        "{label}: firmware {}, product {}, controller {}, chip id {:#010x}, support flags {:#04x}, LED count \
         classes {:02x?}, colour orders {order_names:?}; board {}, zones {}",
        info.firmware_text(),
        info.product,
        info.device_num,
        info.chip_id,
        info.support,
        info.counts,
        board.unwrap_or("unknown"),
        layout.describe()
    );
    let original_counts = *saved.entry(device_key(&device.path)).or_insert(info.counts);
    let session = Session {
        link,
        label: label.clone(),
        orders: orders.map(|o| o.unwrap_or(Order::GRB)),
        counts: info.counts,
        original_counts,
        sent: State::default(),
        pending: None,
        last_write: None,
        strip_bits: 0,
        strips_touched: false,
        counts_touched: false,
        fixed_touched: 0,
        refresh_at: Instant::now() + REFRESH,
        recount: false,
        failures: 0,
        _claim: claim,
    };
    Ok((session, Found { label, chip, layout }))
}

/// The worker of one controller (all devices that use it).
#[derive(Debug)]
pub(crate) struct Fusion2 {
    select: Selector,
    /// The LED count classes from before Tessera raised any, by device (kept across
    /// reconnects, when the controller has Tessera's classes).
    saved: HashMap<String, [u8; 3]>,
}

impl Fusion2 {
    pub(crate) fn new(select: Selector) -> Self {
        Self { select, saved: HashMap::new() }
    }

    /// Opens the first matching controller that answers.
    fn connect(&mut self, bus: &dyn HidBus, claims: &Claims, owner: &str) -> Result<(Session, Found), WorkerError> {
        let filter = HidFilter {
            vid: Some(VID),
            pids: Chip::PIDS.to_vec(),
            usage_page: Some(USAGE_PAGE),
            usage: Some(USAGE),
            interface: None,
        };
        let all = bus
            .devices(&filter)
            .map_err(|e| WorkerError::problem(crate::Problem::Internal, format!("cannot list the HID devices: {e}")))?;
        let board = bus.mainboard();
        let mut problems = Vec::new();
        let mut kinds = Vec::new();
        let mut skipped = Vec::new();
        for device in all.iter().filter(|d| self.select.wants(d)) {
            let Some(chip) = Chip::from_ids(device.vid, device.pid) else { continue };
            let label = format!("Gigabyte RGB Fusion 2 ({:04x}:{:04x})", device.vid, device.pid);
            if usize::from(device.feature_len) < REPORT_LEN {
                problems
                    .push(format!("{label}: its feature reports have {} bytes, not {REPORT_LEN}", device.feature_len));
                continue;
            }
            let claim = match self.select.claim(claims, device, owner) {
                Ok(claim) => claim,
                Err(why) => {
                    skipped.push((label, why));
                    continue;
                }
            };
            match handshake(bus, device, chip, board.as_deref(), &mut self.saved, claim) {
                Ok(opened) => return Ok(opened),
                Err(e) => {
                    debug!("Fusion 2 controller {}: {e}", device.path);
                    kinds.push(e.problem);
                    problems.push(format!("{label}: {e}"));
                }
            }
        }
        let matching = self.select.matcher.as_deref().map(|m| format!(" matching '{m}'")).unwrap_or_default();
        Err(if !problems.is_empty() {
            WorkerError::problem(crate::worker::found_but_failed(&kinds), problems.join("; "))
        } else if let Some(skipped) = skipped_message(&skipped) {
            WorkerError::problem(
                Problem::NotFound,
                format!("no other Gigabyte RGB Fusion 2 controller{matching} found: {skipped}"),
            )
        } else {
            WorkerError::problem(
                Problem::NotFound,
                format!(
                    "no Gigabyte RGB Fusion 2 controller{matching} found (older boards without the USB controller \
                     are not supported, see docs/rgb.md) – `tesserac fx usb-devices` lists the USB devices"
                ),
            )
        })
    }
}

impl Backend for Fusion2 {
    type Session = Session;

    fn open(&mut self, ctx: &mut Ctx) -> Result<Session, WorkerError> {
        let bus = ctx.timing.hid_bus.clone();
        let owner = ctx.specs().first().map(|s| s.name.clone()).unwrap_or_default();
        let (session, found) = self.connect(bus.0.as_ref(), &ctx.timing.hid_claims, &owner)?;
        ctx.set_discovered(Discovered::Fusion2(Arc::new(found)));
        Ok(session)
    }

    fn send(&mut self, session: &mut Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError> {
        let (targets, generation) = ctx.targets();
        if targets.is_empty() {
            return Ok(());
        }
        let total: usize = targets.iter().map(|t| t.led_count).sum();
        match frame {
            Some(f) if f.topo_gen == generation && f.colors.len() == total => {
                session.show(State::of(&targets, &f.colors)).map_err(WorkerError::no_reply)
            }
            Some(_) => Ok(()),
            // Off: black now, so it was sent when this returns (`DeviceManager::wait_off`).
            None => session.show_now(State::of(&targets, &vec![[0; 3]; total]), ctx),
        }
    }

    fn tick(&mut self, session: &mut Session, _ctx: &mut Ctx, _specs_changed: bool) -> Result<(), WorkerError> {
        session.tick().map_err(WorkerError::no_reply)
    }

    fn next_tick(&self, session: &Session) -> Option<Instant> {
        session.next_tick()
    }

    fn close(&mut self, mut session: Session, _ctx: &mut Ctx) {
        session.restore();
    }

    fn abort(&mut self, mut session: Session, _ctx: &mut Ctx) {
        // The controller may still answer (a few failed reports): hand it back all the same.
        session.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Calibration;
    use crate::mapping::{Placement, Rect};

    #[test]
    fn requests_are_byte_exact() {
        let mut expected = [0u8; REPORT_LEN];
        expected[..2].copy_from_slice(&[0xCC, 0x60]);
        assert_eq!(info_request(), expected);
        expected[1] = 0x61;
        assert_eq!(calibration_request(), expected);

        // Fixed zone LED5 (index 4) in orange: mask 0x10, static, brightness FF, colour b g r.
        let r = static_color(4, [0xFF, 0x80, 0x01]);
        let mut expected = [0u8; REPORT_LEN];
        expected[..18]
            .copy_from_slice(&[0xCC, 0x24, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0xFF, 0x00, 0x01, 0x80, 0xFF, 0x00]);
        assert_eq!(r, expected);
        assert_eq!(&static_color(7, [1, 2, 3])[..6], &[0xCC, 0x27, 0x80, 0, 0, 0]);

        let mut expected = [0u8; REPORT_LEN];
        expected[..6].copy_from_slice(&[0xCC, 0x28, 0x1B, 0, 0, 0]);
        assert_eq!(apply(0x1B), expected);
        let mut expected = [0u8; REPORT_LEN];
        expected[..3].copy_from_slice(&[0xCC, 0x32, 0x03]);
        assert_eq!(strip_mode(0x03), expected);
        let mut expected = [0u8; REPORT_LEN];
        expected[..5].copy_from_slice(&[0xCC, 0x34, 0x21, 0x00, 0x04]);
        assert_eq!(led_counts([0x21, 0x00, 0x04]), expected);
    }

    #[test]
    fn strip_reports_are_byte_exact() {
        let colors: Vec<Rgb> = (0..25u8).map(|i| [i, 100 + i, 200 + i]).collect();
        // The second report of D_LED2: LEDs 19–24, byte offset 57, 18 bytes, GRB.
        let r = strip_colors(1, Order::GRB, 19, &colors[19..]);
        assert_eq!(&r[..5], &[0xCC, 0x59, 57, 0, 18]);
        assert_eq!(&r[5..11], &[119, 19, 219, 120, 20, 220], "green, red, blue");
        assert!(r[5 + 18..].iter().all(|b| *b == 0));
        // At most 19 LEDs; RGB order; D_LED3 and D_LED4 of the 5711.
        let rgb = Order { r: 0, g: 1, b: 2 };
        let r = strip_colors(0, rgb, 0, &colors);
        assert_eq!(&r[..8], &[0xCC, 0x58, 0, 0, 57, 0, 100, 200]);
        assert_eq!(&r[59..64], &[18, 118, 218, 0, 0], "the 19th LED, then the padding");
        assert_eq!(strip_colors(2, rgb, 0, &colors[..1])[1], 0x62);
        assert_eq!(&strip_colors(3, rgb, 1000, &colors[..1])[1..5], &[0x63, 0xB8, 0x0B, 3]);
    }

    #[test]
    fn info_replies_are_parsed() {
        let mut r = [0u8; REPORT_LEN];
        r[1] = 0x01;
        r[4..8].copy_from_slice(&[1, 0, 2, 3]);
        r[8..12].copy_from_slice(&[0x10, 0x00, 0x00, 0x01]);
        r[12..27].copy_from_slice(b"IT8297BX-GBX570");
        r[44..48].copy_from_slice(&[2, 0, 1, 0]); // GRB
        r[48..52].copy_from_slice(&[2, 1, 0, 0]); // RGB
        r[56..60].copy_from_slice(&0x0130_005F_u32.to_le_bytes());
        let info = Info::parse(&r).unwrap();
        assert_eq!(info.name, "IT8297BX-GBX570");
        assert_eq!(info.firmware_text(), "1.0.2.3");
        assert_eq!((info.product, info.device_num, info.support), (1, 0, 1));
        assert_eq!(info.counts, [0x10, 0, 0]);
        assert_eq!(info.orders, [Some(Order::GRB), Some(Order { r: 0, g: 1, b: 2 })]);
        assert_eq!(info.chip_id, 0x0130_005F);
        r[0] = 0xCC;
        assert!(Info::parse(&r).is_some(), "the report id may be CC or 00");
        r[0] = 0x5A;
        assert_eq!(Info::parse(&r), None);
        assert_eq!(Info::parse(&[0xCC; 40]), None, "too short");
    }

    #[test]
    fn colour_orders_and_count_classes() {
        assert_eq!(Order::decode([2, 0, 1, 0]), Some(Order::GRB));
        assert_eq!(Order::GRB.name(), "GRB");
        assert_eq!(Order::decode([0, 1, 2, 0]).map(Order::name).as_deref(), Some("BGR"));
        for bad in [[0, 0, 0, 0], [0, 1, 1, 0], [3, 1, 0, 0], [2, 1, 0, 1]] {
            assert_eq!(Order::decode(bad), None, "{bad:?}");
        }
        let classes: Vec<u8> = [1, 32, 33, 64, 65, 256, 257, 512, 513, 1024].map(count_class).to_vec();
        assert_eq!(classes, [0, 0, 1, 1, 2, 2, 3, 3, 4, 4]);
        let counts = [0x21, 0x43, 0x00];
        assert_eq!([0, 1, 2, 3].map(|s| class_of(counts, s)), [1, 2, 3, 4]);
        assert_eq!(with_class(counts, 1, 4), [0x41, 0x43, 0x00]);
        assert_eq!(with_class(counts, 2, 0), [0x21, 0x40, 0x00]);
    }

    #[test]
    fn boards_have_their_layouts() {
        let elite = layout(Chip::It8297, 0, Some(" x570 aorus elite "));
        assert_eq!(elite.board, Some("X570 AORUS ELITE"));
        assert_eq!(
            elite.describe(),
            "D_LED1, D_LED2, LED1 (I/O cover), LED2 (LED_CPU header), LED4 (PCIe accent), LED5 (LED_C1/LED_C2 \
             headers)"
        );
        let master = layout(Chip::It8297, 0, Some("X570 AORUS MASTER"));
        assert_eq!(master.strips[1], strip(1, "I/O cover", Some(6)));
        // The second controller of a board, other chips and unknown boards.
        assert_eq!(layout(Chip::It8297, 1, Some("TRX40 AORUS XTREME")).fixed.len(), 3);
        let generic = layout(Chip::It8297, 0, Some("B550 SOMETHING"));
        assert_eq!(generic.describe(), "D_LED1, D_LED2, LED1, LED2, LED3, LED4, LED5, LED8");
        assert_eq!(layout(Chip::It5702, 0, Some("X570 AORUS ELITE")).board, None, "the table is for the 8297");
        assert_eq!(
            layout(Chip::It5711, 0, None).describe(),
            "D_LED1, D_LED2, D_LED3, D_LED4, LED1, LED2, LED3, LED4, LED5"
        );
        assert_eq!(layout(Chip::It8950, 0, None).describe(), "D_LED1, D_LED2");
        assert_eq!(layout(Chip::It8297, 1, None).fixed.len(), 8);
        // Every zone of the table exists on the chip, once.
        for board in &BOARDS {
            let strips: Vec<u8> = board.strips.iter().map(|z| z.index).collect();
            let fixed: Vec<u8> = board.fixed.iter().map(|z| z.index).collect();
            assert!(strips.iter().all(|i| *i < 2) && fixed.iter().all(|i| *i < 8), "{:?}", board.names);
            assert!(
                strips.windows(2).all(|w| w[0] < w[1]) && fixed.windows(2).all(|w| w[0] < w[1]),
                "{:?}",
                board.names
            );
            // A fixed zone on a D_LED header's effect register only where that header is unused.
            assert!(!fixed.iter().any(|i| *i == 5 || (*i == 6 && strips.contains(&1))), "{:?}", board.names);
        }
    }

    fn spec(index: usize, zone: Option<&str>, led_count: Option<u32>) -> DeviceSpec {
        DeviceSpec {
            index,
            name: format!("d{index}"),
            placement: Placement::new(Rect::new(0.0, 0.0, 1.0, 1.0), Default::default(), false),
            calibration: Calibration::NEUTRAL,
            matcher: String::new(),
            zone: zone.map(str::to_owned),
            led_count,
            razer: None,
            token: None,
            hid_match: None,
            layout_file: None,
        }
    }

    #[test]
    fn devices_are_assigned_their_zones() {
        let found =
            Found { label: "c".into(), chip: Chip::It8297, layout: layout(Chip::It8297, 0, Some("X570 AORUS ELITE")) };
        let specs = [
            spec(0, None, None),
            spec(1, Some("led2"), None),
            spec(2, Some("D_LED1"), Some(30)),
            spec(3, Some("D_LED2"), None),
            spec(4, Some("LED3"), None),
            spec(5, Some("D_LED1"), Some(5)),
        ];
        let a = assign(&specs, &found);
        assert_eq!(a[0], Ok((Part::Fixed(0b1_1001), 3)), "LED1, LED4 and LED5; LED2 has its own device");
        assert_eq!(a[1], Ok((Part::Fixed(0b10), 1)));
        assert_eq!(a[2], Ok((Part::Strip(0), 30)));
        assert!(a[3].as_ref().unwrap_err().contains("D_LED2 needs led_count"), "{a:?}");
        let e = a[4].as_ref().unwrap_err();
        assert!(e.contains("has no zone LED3 on the X570 AORUS ELITE") && e.contains("LED1 (I/O cover)"), "{e}");
        assert_eq!(a[5], Err("zone D_LED1 of the controller is already driven by another device".into()));
        let a = assign(&[spec(0, Some("D_LED2"), Some(1025))], &found);
        assert!(a[0].as_ref().unwrap_err().contains("drives 1–1024 LEDs"), "{a:?}");
        // P5v5-N2: IT57xx chips drive at most 256 LEDs per header (OpenRGB).
        let ite5702 = Found { chip: Chip::It5702, layout: layout(Chip::It5702, 0, None), ..found.clone() };
        assert_eq!(assign(&[spec(0, Some("D_LED1"), Some(256))], &ite5702)[0], Ok((Part::Strip(0), 256)));
        let e = assign(&[spec(0, Some("D_LED1"), Some(257))], &ite5702).remove(0).unwrap_err();
        assert!(e.contains("a D_LED header of the ITE 5702 drives 1–256 LEDs"), "{e}");

        // The I/O cover of a Master is a D_LED header with a known LED count.
        let master = Found { layout: layout(Chip::It8297, 0, Some("X570 AORUS MASTER")), ..found.clone() };
        assert_eq!(assign(&[spec(0, Some("D_LED2"), None)], &master)[0], Ok((Part::Strip(1), 6)));
        let ite8950 = Found { chip: Chip::It8950, layout: layout(Chip::It8950, 0, None), ..found };
        let e = assign(&[spec(0, None, None)], &ite8950).remove(0).unwrap_err();
        assert!(e.contains("has no fixed zones: set zone = \"D_LED1\""), "{e}");
        assert!(assign(&[spec(0, Some("D_LED2"), Some(257))], &ite8950)[0].as_ref().unwrap_err().contains("1–256"));
    }

    #[test]
    fn known_controllers() {
        let k = identify(0x048D, 0x8297).unwrap();
        assert_eq!(k.model, "Gigabyte RGB Fusion 2 controller (ITE 8297)");
        assert_eq!(k.backend, Some(RgbBackend::GigabyteFusion2));
        assert!(k.note.starts_with("backend = \"gigabyte-fusion2\" (zones D_LED1, D_LED2"), "{k:?}");
        assert!(identify(0x048D, 0x5711).unwrap().note.contains("D_LED1–D_LED4"));
        assert_eq!(identify(0x048D, 0xC965), None, "other ITE devices");
        assert_eq!(identify(0x1B1C, 0x8297), None);
    }
}
