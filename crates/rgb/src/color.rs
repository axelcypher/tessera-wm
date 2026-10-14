//! The per-LED colour pipeline.
//!
//! For every LED the canvas sample goes through, in this order:
//!
//! 1. clamp each channel to `0.0..=1.0` (NaN becomes `0.0`),
//! 2. multiply by the total brightness: global `[rgb] brightness` × device `brightness` ×
//!    the `brightness` argument of [`DeviceManager::render`](crate::DeviceManager::render),
//! 3. multiply each channel by the device `white_point` channel / 255,
//! 4. raise to the power `gamma` (`1.0` is the identity),
//! 5. scale to `0..=255` and round to the nearest integer.

use tessera_config::fx::RgbDevice;

/// Smallest accepted gamma exponent (same range as the configuration validation).
pub(crate) const MIN_GAMMA: f32 = 0.1;
/// Largest accepted gamma exponent.
pub(crate) const MAX_GAMMA: f32 = 5.0;

/// An LED colour as sent to a device.
pub(crate) type Rgb = [u8; 3];

/// Black.
pub(crate) const BLACK: Rgb = [0, 0, 0];

/// Clamps `v` to `0.0..=1.0`; NaN maps to `0.0`.
#[inline]
pub(crate) fn unit(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

/// Colour calibration of one device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Calibration {
    /// Device brightness multiplier (`0.0..=1.0`).
    pub brightness: f32,
    /// Gamma exponent (`MIN_GAMMA..=MAX_GAMMA`).
    pub gamma: f32,
    /// White point per channel as a fraction (`white_point / 255`).
    pub white: [f32; 3],
}

impl Calibration {
    /// No correction at all.
    pub(crate) const NEUTRAL: Self = Self { brightness: 1.0, gamma: 1.0, white: [1.0; 3] };

    /// Reads (and sanitizes) the calibration of a configured device. Out-of-range values that
    /// slipped past validation are clamped; a non-finite or non-positive gamma means `1.0`.
    pub(crate) fn from_device(device: &RgbDevice) -> Self {
        let gamma = if device.gamma.is_finite() && device.gamma > 0.0 {
            device.gamma.clamp(MIN_GAMMA, MAX_GAMMA)
        } else {
            1.0
        };
        let w = device.white_point;
        Self {
            brightness: unit(device.brightness),
            gamma,
            white: [f32::from(w.r) / 255.0, f32::from(w.g) / 255.0, f32::from(w.b) / 255.0],
        }
    }

    /// Total brightness for this device: `global × device × render`, each clamped to `0..=1`.
    #[inline]
    pub(crate) fn total_brightness(&self, global: f32, render: f32) -> f32 {
        unit(global) * self.brightness * unit(render)
    }

    /// Runs one canvas sample through the pipeline. `brightness` is the value returned by
    /// [`total_brightness`](Self::total_brightness).
    #[inline]
    pub(crate) fn apply(&self, sample: [f32; 3], brightness: f32) -> Rgb {
        [
            self.channel(sample[0], brightness, self.white[0]),
            self.channel(sample[1], brightness, self.white[1]),
            self.channel(sample[2], brightness, self.white[2]),
        ]
    }

    #[inline]
    fn channel(&self, sample: f32, brightness: f32, white: f32) -> u8 {
        let v = unit(sample) * brightness * white;
        // `powf(1.0)` is exact, but skipping it saves the call for the common case.
        let v = if self.gamma == 1.0 { v } else { v.powf(self.gamma) };
        // `unit` keeps the conversion in range even for nonsensical inputs.
        (unit(v) * 255.0).round() as u8
    }
}

/// `0x00BBGGRR`, the colour format of the Razer Chroma SDK.
#[inline]
pub(crate) fn to_bgr(c: Rgb) -> u32 {
    u32::from(c[2]) << 16 | u32::from(c[1]) << 8 | u32::from(c[0])
}

#[cfg(test)]
mod tests {
    use tessera_config::fx::{RgbBackend, RgbDevice};
    use tessera_core::Color;

    use super::*;

    fn device(brightness: f32, gamma: f32, white: Color) -> RgbDevice {
        let mut d: RgbDevice = serde_json::from_value(serde_json::json!({ "name": "d", "backend": "wled" })).unwrap();
        assert_eq!(d.backend, RgbBackend::Wled);
        d.brightness = brightness;
        d.gamma = gamma;
        d.white_point = white;
        d
    }

    #[test]
    fn identity_pipeline_rounds_to_nearest() {
        let c = Calibration::NEUTRAL;
        assert_eq!(c.apply([0.0, 0.5, 1.0], 1.0), [0, 128, 255]);
        // 0.5 * 255 = 127.5 rounds half away from zero; 0.75 * 255 = 191.25; 0.6 * 255 = 153
        assert_eq!(c.apply([0.2, 0.75, 0.6], 1.0), [51, 191, 153]);
        // 1/255 steps survive unchanged.
        for v in 0..=255u8 {
            let f = f32::from(v) / 255.0;
            assert_eq!(c.apply([f, f, f], 1.0), [v, v, v]);
        }
    }

    #[test]
    fn clamps_and_maps_nan_to_zero() {
        let c = Calibration::NEUTRAL;
        assert_eq!(c.apply([-1.0, 2.0, f32::NAN], 1.0), [0, 255, 0]);
        assert_eq!(c.apply([f32::INFINITY, f32::NEG_INFINITY, 0.5], 1.0), [255, 0, 128]);
        // A NaN brightness from the caller is treated as zero.
        assert_eq!(c.apply([1.0, 1.0, 1.0], c.total_brightness(f32::NAN, 1.0)), [0, 0, 0]);
    }

    #[test]
    fn brightness_is_the_product_of_all_three_factors() {
        let c = Calibration::from_device(&device(0.5, 1.0, Color::WHITE));
        let b = c.total_brightness(0.8, 0.5);
        assert!((b - 0.2).abs() < 1e-6);
        // 1.0 * 0.2 * 255 = 51, 0.25 * 0.2 * 255 = 12.75
        assert_eq!(c.apply([1.0, 0.25, 0.0], b), [51, 13, 0]);
        // Out-of-range factors are clamped.
        assert_eq!(c.total_brightness(3.0, 7.0), 0.5);
        assert_eq!(c.total_brightness(-1.0, 1.0), 0.0);
    }

    #[test]
    fn white_point_scales_each_channel() {
        let c = Calibration::from_device(&device(1.0, 1.0, Color::rgb(255, 128, 51)));
        // 255 * 128/255 = 128, 255 * 51/255 = 51
        assert_eq!(c.apply([1.0, 1.0, 1.0], 1.0), [255, 128, 51]);
        // 0.25 * 255 = 63.75, 0.25 * 128 = 32, 0.25 * 51 = 12.75
        assert_eq!(c.apply([0.25, 0.25, 0.25], 1.0), [64, 32, 13]);
    }

    #[test]
    fn gamma_is_applied_after_brightness_and_white_point() {
        let c = Calibration::from_device(&device(0.5, 2.0, Color::WHITE));
        // (0.5 * 0.5)^2 = 0.0625 -> 15.9375 -> 16 (gamma after brightness, not before)
        assert_eq!(c.apply([0.5, 0.5, 0.5], c.total_brightness(1.0, 1.0)), [16, 16, 16]);
        let c = Calibration::from_device(&device(1.0, 2.2, Color::rgb(255, 255, 128)));
        // r: 0.5^2.2 * 255 = 55.498 -> 55; b: (0.5 * 128/255)^2.2 * 255 = 12.18 -> 12
        assert_eq!(c.apply([0.5, 1.0, 0.5], 1.0), [55, 255, 12]);
        // Gamma never changes black or full white.
        assert_eq!(c.apply([0.0, 1.0, 1.0], 1.0)[..2], [0, 255]);
    }

    #[test]
    fn invalid_calibration_values_are_sanitized() {
        for gamma in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(Calibration::from_device(&device(1.0, gamma, Color::WHITE)).gamma, 1.0);
        }
        assert_eq!(Calibration::from_device(&device(1.0, 100.0, Color::WHITE)).gamma, MAX_GAMMA);
        assert_eq!(Calibration::from_device(&device(1.0, 0.01, Color::WHITE)).gamma, MIN_GAMMA);
        assert_eq!(Calibration::from_device(&device(f32::NAN, 1.0, Color::WHITE)).brightness, 0.0);
        assert_eq!(Calibration::from_device(&device(9.0, 1.0, Color::WHITE)).brightness, 1.0);
    }

    #[test]
    fn bgr_packing() {
        assert_eq!(to_bgr([0x11, 0x22, 0x33]), 0x0033_2211);
        assert_eq!(to_bgr([255, 0, 0]), 255);
        assert_eq!(to_bgr([0, 0, 255]), 0x00ff_0000);
    }
}
