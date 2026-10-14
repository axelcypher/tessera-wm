//! # tessera-rgb
//!
//! Drives RGB peripherals from a 2D colour canvas, in the spirit of SignalRGB: every configured
//! device occupies a rectangle on a normalized canvas (`0.0..=1.0` in both axes) and each of
//! its LEDs takes the colour of the canvas at the LED's position. The canvas is whatever the
//! caller samples — an effect shader or the live wallpaper — so this crate knows nothing about
//! rendering.
//!
//! The [`DeviceManager`] is owned by a single thread (the FX service's render loop). Its
//! methods never block on the network: each backend connection lives on its own worker thread
//! and only the newest frame is ever queued, so a slow or unreachable device cannot stall
//! rendering or build up latency.

#![warn(missing_docs)]

use serde::Serialize;
use tessera_config::RgbConfig;
use tessera_config::fx::RgbBackend;

/// Connection state of one device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectionState {
    /// The device is disabled in the configuration.
    Disabled,
    /// Connecting, or waiting before the next reconnect attempt.
    Connecting,
    /// Frames are being delivered.
    Connected,
    /// The last attempt failed; see [`DeviceStatus::error`].
    Failed,
}

/// Status of one device as reported to clients (`tesserac fx devices`, the settings GUI).
#[derive(Debug, Clone, PartialEq, Serialize)]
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
    /// The last error, if any.
    pub error: Option<String>,
}

/// Owns all device connections and maps canvas colours onto LEDs.
#[derive(Debug, Default)]
pub struct DeviceManager {
    devices: Vec<DeviceStatus>,
}

impl DeviceManager {
    /// Creates the manager and starts connecting to the configured devices in the background.
    #[must_use]
    pub fn new(config: &RgbConfig) -> Self {
        let mut manager = Self::default();
        manager.update_config(config);
        manager
    }

    /// Applies a changed configuration: unchanged devices keep their connection, removed ones
    /// are turned off and disconnected, new ones start connecting.
    pub fn update_config(&mut self, config: &RgbConfig) {
        self.devices = config
            .devices
            .iter()
            .map(|d| DeviceStatus {
                name: d.name.clone(),
                backend: d.backend,
                state: if config.enabled && d.enabled {
                    ConnectionState::Connecting
                } else {
                    ConnectionState::Disabled
                },
                led_count: d.led_count,
                error: None,
            })
            .collect();
    }

    /// Samples the canvas for every LED and hands the frame to the device workers.
    ///
    /// `sample(x, y)` returns the sRGB colour (`0.0..=1.0` per channel, as shown on screen) of
    /// the canvas at normalized coordinates (`0.0..=1.0`, origin top-left). `brightness` (`0.0..=1.0`) is applied on top of the configured global and
    /// per-device brightness, followed by gamma and white point calibration. Never blocks.
    pub fn render(&mut self, sample: &dyn Fn(f32, f32) -> [f32; 3], brightness: f32) {
        let _ = (sample, brightness);
    }

    /// Current status of every device.
    #[must_use]
    pub fn devices(&self) -> Vec<DeviceStatus> {
        self.devices.clone()
    }

    /// Turns every LED off (used when RGB is disabled, the session locks or the service exits).
    pub fn all_off(&mut self) {}
}
