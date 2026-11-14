//! # tessera-rgb
//!
//! Drives RGB peripherals from a 2D colour canvas, in the spirit of SignalRGB: every configured
//! device occupies a rectangle on a normalized canvas (`0.0..=1.0` in both axes) and each of
//! its LEDs takes the colour of the canvas at the LED's position. The canvas is whatever the
//! caller samples — an effect shader or the live wallpaper — so this crate knows nothing about
//! rendering.
//!
//! Supported backends: the [OpenRGB](https://openrgb.org) SDK server (binary protocol,
//! versions 0–3), [WLED](https://kno.wled.ge) (realtime UDP: DRGB/DNRGB), the Razer Chroma
//! SDK REST API, Nanoleaf and Govee, and USB HID devices on Windows (QMK keyboards, Roccat Kone
//! Aimo mice, Corsair Hydro Platinum and CoolIT-made coolers, HyperX QuadCast S, DuoCast and
//! QuadCast 2 S microphones, the RGB Fusion 2 controllers of Gigabyte mainboards;
//! [`hid_devices`] and [`usb_devices`] list the devices for `tesserac fx usb-devices`). All
//! networking is plain `std`; there is no async runtime.
//!
//! ## Architecture
//!
//! ```text
//!  FX render thread                       worker threads, one per connection
//!  ────────────────                       ──────────────────────────────────
//!  DeviceManager::render(sample, b)       rgb-openrgb-127.0.0.1:6742 ── TCP ──▶ OpenRGB server
//!   │ for each connected worker:          rgb-wled-192.168.1.50:21324 ─ UDP ──▶ WLED
//!   │  sample every LED position once,    rgb-razer ────────────────── HTTP ─▶ Chroma SDK
//!   │  run the colour pipeline into a
//!   │  reused frame buffer,
//!   └─ swap it into the worker's          worker wakes up, drops frames rendered for
//!      "latest value wins" slot ────────▶ an outdated topology, rate-limits to `fps`,
//!                                         sends only devices whose colours changed
//! ```
//!
//! * **One worker per connection.** An OpenRGB worker serves all controllers of its server, a
//!   WLED worker one controller, the Razer worker the whole Chroma session. Workers connect,
//!   stream and reconnect with exponential backoff (1 s doubling to 30 s) on their own thread;
//!   they are named (`rgb-openrgb-…`, `rgb-wled-…`, `rgb-razer`) and joined on shutdown with a
//!   bounded wait.
//! * **Latest value wins.** The manager and a worker share one frame slot (mutex + condition
//!   variable). Publishing swaps buffers, so frames never queue up, a slow device never adds
//!   latency, and the render loop does not allocate once warmed up. No lock is held across I/O,
//!   so [`DeviceManager::render`] never blocks on the network.
//! * **Topology.** Workers publish what they discover (OpenRGB controllers and zones, the WLED
//!   LED count). Render targets and device statuses are derived from that, the configuration
//!   and the connection state under the worker's lock, and carry a generation counter. The
//!   manager recomputes LED positions only when the generation (or the canvas aspect) changes.
//! * **Status.** [`DeviceManager::devices`] reports every configured device (and automatically
//!   added OpenRGB controllers) with its [`ConnectionState`], LED count and last error, the kind
//!   of [`Problem`] (and so its [`Cause`]: the network, the device, another program, the
//!   configuration or Tessera) and the [`Activity`] of its connection: since when the state
//!   holds, the last frame delivered, failed attempts and the next one. [`DeviceStatus::summary`]
//!   puts it in words. [`DeviceManager::status_generation`] changes whenever a state or error
//!   may have changed (not with every frame). Each state change is logged once; repeated
//!   identical failures are not, not even across the reconnects of a flapping connection.
//!   [`DeviceManager::retry`] ends the wait of failed connections ("Retry now").
//! * **Reachability.** UDP gives no answer, so a connected WLED controller is asked for
//!   `/json/info` now and then (every 30 s, every 5 s doubling to 60 s while it does not answer,
//!   not while the LEDs are off), on a thread of its own so that it never delays a frame. Its
//!   answer also tells whether the controller shows Tessera's frames (`live`) and from whom
//!   (`lip`). The other backends notice a problem from the traffic they have anyway.
//! * **Configuration changes.** [`DeviceManager::update_config`] keeps every worker whose
//!   connection (backend and address; for Razer the announced device types) is unchanged and
//!   hands it the new placement and calibration. Removed workers turn their LEDs off and exit
//!   in the background; a replacement for the same peer (for a USB device: any stopping worker
//!   of its backend) waits for its predecessors first. A USB device is driven by one session
//!   at a time, told apart by its device path, whatever the configured devices are called.
//! * **Off and shutdown.** [`DeviceManager::all_off`] (and `source = "off"`) shows black until
//!   the next [`render`](DeviceManager::render). WLED gets black with the realtime timeout
//!   255 ("stay in realtime mode"), so the strip stays dark without keepalives, also while the
//!   PC sleeps; [`DeviceManager::wait_off`] waits (bounded) until every connected device was
//!   sent its black. While off, workers sleep until the next frame; only the Razer session
//!   keeps its heartbeat. [`DeviceManager::resumed`] (the PC woke up) opens the USB devices
//!   anew, which may have been reset, and sends them the last frame again. Dropping the manager
//!   (or [`DeviceManager::shutdown`]) sets OpenRGB devices to black, sends WLED a final black
//!   frame with a one second timeout and deletes the Razer session (both hand the devices back
//!   to their own lighting); it waits at most about three seconds for the workers.
//! * **Robustness.** Every socket operation has a timeout; network input is parsed with bounds
//!   checks and size limits; a malformed packet fails the connection (which is retried), never
//!   the process. With RGB disabled no socket is opened and no thread is started.
//!
//! ## Protocols
//!
//! * OpenRGB: protocol version 3 announced, `min(3, server)` used, protocol 0 servers detected by
//!   their silence; whole controllers are updated with `UPDATELEDS`, devices restricted to a
//!   zone with `UPDATEZONELEDS`.
//! * WLED: DRGB up to 490 LEDs, DNRGB (489 LEDs per packet) beyond; 2 s realtime timeout with a
//!   keepalive every second while active, timeout 255 (no expiry) while off; LED count from the
//!   configuration or `GET /json/info` (once, kept across reconnects).
//! * Razer: one Chroma SDK REST session for all Razer devices, `CHROMA_CUSTOM`/`CHROMA_CUSTOM2`
//!   effects with BGR colours, a heartbeat every 5 s.
//!
//! ## Colour pipeline
//!
//! Per LED: `sample(x, y)` → clamp to `0..=1` (NaN → 0) → × global brightness × device
//! brightness × `render` brightness → × `white_point / 255` per channel → `powf(gamma)` →
//! round to `u8`.
//!
//! ## LED placement
//!
//! LED positions are LED centres inside the device rectangle: `horizontal` (left to right),
//! `vertical` (top to bottom), `ring` (clockwise around the edge from the top-left corner,
//! evenly spaced along the physical perimeter, see [`DeviceManager::set_canvas_aspect`]),
//! `circle`, `matrix`, `point`, `custom` or `auto` (the device's own geometry where it has
//! one — OpenRGB matrix zones, Razer grids, key and LED positions — otherwise a horizontal
//! line). `reverse` inverts the LED order. The geometry is shared with the settings app's
//! device layout editor (`tessera_config::rgb_layout`).
//!
//! A device rectangle is given in canvas coordinates (`x`, `y`, `width`, `height`) or in desktop
//! pixels (`position`, `size`). Once a device uses desktop pixels, the FX service tells the
//! manager where the canvas lies on the desktop ([`DeviceManager::set_canvas_frame`]) and every
//! LED is mapped through that frame. All positions are computed when the configuration, the LED
//! count or the frame changes, never per frame.
//!
//! See `docs/rgb.md` for the user documentation.

#![warn(missing_docs)]

mod color;
mod coolit;
mod corsair;
mod fusion2;
mod govee;
mod hid;
#[cfg(windows)]
mod hid_windows;
mod http;
mod hyperx;
mod manager;
mod mapping;
mod nanoleaf;
mod net;
mod openrgb;
mod qmk;
mod razer;
mod roccat;
mod spec;
mod status;
mod this_pc;
mod wled;
mod worker;

#[cfg(test)]
mod test_tracing;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use tessera_config::fx::RgbBackend;

pub use hid::{HidDevice, Known, UsbDevice, hid_devices, identify, usb_devices};
pub use manager::{DeviceLeds, DeviceManager};
pub use status::{Activity, Cause, Level, Problem, RECONNECTING_FOR_MS, Summary, ago, now_ms, until};

/// Connection state of one device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectionState {
    /// The device is disabled in the configuration.
    Disabled,
    /// Connecting, or waiting before the next reconnect attempt.
    Connecting,
    /// Frames are being delivered.
    Connected,
    /// The last attempt failed; see [`DeviceStatus::error`]. Reconnect attempts continue in
    /// the background with exponential backoff.
    Failed,
}

/// Status of one device as reported to clients (`tesserac fx devices`, the settings GUI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceStatus {
    /// Display name (from the configuration or, for auto-added OpenRGB controllers, the
    /// controller name).
    pub name: String,
    /// Backend driving the device.
    pub backend: RgbBackend,
    /// Connection state.
    pub state: ConnectionState,
    /// Number of LEDs, once known.
    pub led_count: Option<u32>,
    /// The last error, if any (human-readable).
    pub error: Option<String>,
    /// OpenRGB controllers that were added automatically (`auto_add`): the controller's name as
    /// OpenRGB reports it. `name` is that name too, with ` #2`, ` #3` … appended for identical
    /// controllers. `None` for configured devices and everything else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controller: Option<String>,
    /// What kind of problem [`error`](Self::error) describes, and so where its cause lies
    /// ([`Problem::cause`]). Set together with `error`; also while `connected` (the device is
    /// driven, but has a problem nevertheless: a WLED controller that does not answer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
    /// Timing of the connection: since when the state holds, the last frame, the next attempt.
    #[serde(default, flatten)]
    pub activity: Activity,
}
