//! Where the RGB canvas lies on the desktop ([`CanvasFrame`]), once a device is placed in desktop
//! coordinates (`position` in `[[rgb.devices]]`, see `tessera_config::rgb_layout`).
//!
//! The canvas is a small image (128 × 64 pixels) of one desktop rectangle, its *area*:
//!
//! * **Effect**: the bounding box of all monitors and devices. An effect is a picture of its
//!   own, so it simply continues beyond the monitors and every device gets a real part of it.
//!   The 128 × 64 pixels are stretched over that box, so the effect is drawn with its aspect
//!   ratio ([`effect_aspect`]): a round shape stays round on the desktop.
//! * **Wallpaper spanning all monitors**: the bounding box of the monitors (the area of the
//!   spanned wallpaper). A device beside or below the monitors takes the colour of the nearest
//!   point of the nearest monitor, like an ambient light, and not of a corner of the bounding
//!   box that no monitor shows.
//! * **Wallpaper of one monitor, or the picture of one monitor (`source = "screen"`)**: that
//!   monitor (`rgb.sample_monitor`); devices elsewhere take the colour of its nearest edge.
//!
//! Devices with canvas coordinates (`x`, `y`, `width`, `height`) keep referring to the sampled
//! monitor. Without any desktop placement there is no frame, and everything stays exactly as it
//! was before desktop placement existed.

use tessera_config::RgbConfig;
use tessera_config::desktop_space::{CanvasView, DesktopRect};
use tessera_config::rgb_layout::{CanvasFrame, Placement};

use crate::canvas::{CANVAS_HEIGHT, CANVAS_WIDTH};

/// What the RGB canvas shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// An effect (a picture of its own, everywhere).
    Effect,
    /// A wallpaper spanning the bounding box of all monitors.
    Span,
    /// The wallpaper or the picture of the sampled monitor.
    Monitor,
}

/// Whether an enabled device of `config` is placed in desktop coordinates.
#[must_use]
pub fn uses_desktop(config: &RgbConfig) -> bool {
    config.devices.iter().any(|d| d.enabled && d.position.is_some())
}

/// The frame of the canvas: `monitors` are the monitor rectangles, `sampled` the rectangle of
/// the sampled monitor (`rgb.sample_monitor`; `None` without monitors). `None` while no enabled
/// device uses desktop coordinates, or when there is nothing to frame.
#[must_use]
pub fn canvas_frame(
    config: &RgbConfig,
    monitors: &[DesktopRect],
    sampled: Option<DesktopRect>,
    shows: Shows,
) -> Option<CanvasFrame> {
    if !uses_desktop(config) {
        return None;
    }
    let screens = || DesktopRect::bounding_box(monitors.iter().copied());
    match shows {
        Shows::Effect => {
            // Without monitors, canvas coordinates refer to a 1080p monitor at the origin.
            let legacy = sampled.unwrap_or(DesktopRect::new(0.0, 0.0, 1920.0, 1080.0));
            let devices = config.devices.iter().filter(|d| d.enabled).map(|d| {
                let p = Placement::from_device(d);
                p.desktop_rect(&legacy).rotated_bounds(p.rotation)
            });
            let area = DesktopRect::bounding_box(monitors.iter().copied().chain(devices))?;
            Some(CanvasFrame { area, legacy, visible: Vec::new() })
        }
        Shows::Span => {
            let legacy = sampled?;
            let area = screens()?;
            Some(CanvasFrame { area, legacy, visible: monitors.iter().copied().filter(|m| !m.is_empty()).collect() })
        }
        Shows::Monitor => {
            let legacy = sampled.filter(|s| !s.is_empty())?;
            Some(CanvasFrame { area: legacy, legacy, visible: vec![legacy] })
        }
    }
}

/// The aspect ratio (width / height) an effect is drawn with, its shader input `aspect`. The
/// canvas image is stretched over the area of `frame` (the bounding box of the monitors and the
/// devices), so an effect gets that area's aspect ratio and its shapes keep their proportions on
/// the desktop (a circle is not drawn 1.8 times as wide over three monitors). Without a frame
/// (every device uses canvas coordinates) it is the canvas' own 2:1, as it always was.
#[must_use]
pub fn effect_aspect(frame: Option<&CanvasFrame>) -> f32 {
    effect_view(frame)
        .map_or(CANVAS_WIDTH as f32 / CANVAS_HEIGHT as f32, |v| ((v.canvas[0] / v.canvas[1]) as f32).clamp(0.1, 10.0))
}

/// Where an effect lies in the desktop canvas ([`CanvasView`], the shader inputs `canvas_rect`
/// and `canvas_size`): with a frame the RGB canvas is the whole of its area, so `canvas_size` is
/// that area in desktop pixels (its proportions on the desktop) and `canvas_uv(uv) == uv`.
/// `None` without a frame: the canvas is its own 128 × 64 pixel canvas, as always.
#[must_use]
pub fn effect_view(frame: Option<&CanvasFrame>) -> Option<CanvasView> {
    let area = frame.map(|f| f.area).filter(|a| !a.is_empty())?;
    Some(CanvasView::whole([f64::from(area.width), f64::from(area.height)]))
}

/// The frame the device layout preview of the settings app samples the canvas image with: the
/// real frame, or without one (every device uses canvas coordinates) the sampled monitor, which
/// is what canvas coordinates refer to.
#[must_use]
pub fn preview_frame(frame: Option<&CanvasFrame>, sampled: Option<DesktopRect>, shows: Shows) -> Option<CanvasFrame> {
    if let Some(frame) = frame {
        return Some(frame.clone());
    }
    let legacy = sampled.filter(|s| !s.is_empty())?;
    let visible = if shows == Shows::Effect { Vec::new() } else { vec![legacy] };
    Some(CanvasFrame { area: legacy, legacy, visible })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(json: serde_json::Value) -> RgbConfig {
        serde_json::from_value(json).unwrap()
    }

    /// The owner's arrangement: a monitor left of the primary one (negative coordinates), the
    /// primary one, and a portrait monitor on the right.
    fn monitors() -> Vec<DesktopRect> {
        vec![
            DesktopRect::new(-1920.0, 200.0, 1920.0, 1080.0),
            DesktopRect::new(0.0, 0.0, 2560.0, 1440.0),
            DesktopRect::new(2560.0, -500.0, 1440.0, 2560.0),
        ]
    }

    fn desktop_config() -> RgbConfig {
        config(serde_json::json!({
            "enabled": true,
            "devices": [
                { "name": "Keyboard", "backend": "qmk", "position": [400.0, 1700.0], "size": [1800.0, 600.0] },
                { "name": "Mic", "backend": "openrgb", "position": [-2400.0, 600.0], "size": [200.0, 400.0], "rotation": 90.0 },
                { "name": "Old", "backend": "wled", "host": "10.0.0.2" },
                { "name": "Off", "backend": "wled", "host": "10.0.0.3", "enabled": false, "position": [0.0, 9000.0], "size": [10.0, 10.0] }
            ]
        }))
    }

    #[test]
    fn canvas_coordinates_alone_need_no_frame() {
        let old = config(
            serde_json::json!({ "enabled": true, "devices": [{ "name": "s", "backend": "wled", "host": "h" }] }),
        );
        assert!(!uses_desktop(&old));
        for shows in [Shows::Effect, Shows::Span, Shows::Monitor] {
            assert_eq!(canvas_frame(&old, &monitors(), Some(monitors()[1]), shows), None);
        }
        // A disabled desktop device does not change anything either.
        let mut disabled = desktop_config();
        disabled.devices.retain(|d| !d.enabled || d.position.is_none());
        assert!(!uses_desktop(&disabled));
    }

    #[test]
    fn effects_cover_the_monitors_and_every_device() {
        let cfg = desktop_config();
        let frame = canvas_frame(&cfg, &monitors(), Some(monitors()[1]), Shows::Effect).unwrap();
        // Left: the microphone turned upright (400 x 200 around its centre at -2300, 800).
        // Bottom: the keyboard (1700 + 600). Top and right: the portrait monitor. The disabled
        // device far below is not part of it.
        assert_eq!(frame.area, DesktopRect::new(-2500.0, -500.0, 6500.0, 2800.0));
        assert!(frame.visible.is_empty(), "an effect is a picture everywhere");
        assert_eq!(frame.legacy, monitors()[1]);
    }

    #[test]
    fn spanned_wallpapers_cover_the_monitors_and_pull_devices_onto_them() {
        let cfg = desktop_config();
        let frame = canvas_frame(&cfg, &monitors(), Some(monitors()[0]), Shows::Span).unwrap();
        assert_eq!(frame.area, DesktopRect::new(-1920.0, -500.0, 5920.0, 2560.0));
        assert_eq!(frame.visible, monitors());
        assert_eq!(frame.legacy, monitors()[0], "canvas coordinates refer to the sampled monitor");
        // The keyboard below the primary monitor samples its bottom edge.
        let u = frame.sample_point([1000.0, 1900.0]);
        assert_eq!(u, [(1000.0 + 1920.0) / 5920.0, (1440.0 + 500.0) / 2560.0]);
        assert_eq!(canvas_frame(&cfg, &[], None, Shows::Span), None, "no monitors yet");
    }

    #[test]
    fn one_monitor_is_its_own_frame() {
        let cfg = desktop_config();
        let primary = monitors()[1];
        let frame = canvas_frame(&cfg, &monitors(), Some(primary), Shows::Monitor).unwrap();
        assert_eq!(frame, CanvasFrame { area: primary, legacy: primary, visible: vec![primary] });
        // The microphone left of the left monitor samples the left edge of the sampled one.
        assert_eq!(frame.sample_point([-2300.0, 800.0]), [0.0, 800.0 / 1440.0]);
        assert_eq!(canvas_frame(&cfg, &monitors(), None, Shows::Monitor), None);
    }

    /// P12-N4: an effect is drawn with the aspect ratio of the desktop area it is stretched over;
    /// without a frame (canvas coordinates alone) it keeps the 2:1 of the canvas.
    #[test]
    fn effects_are_drawn_with_the_aspect_ratio_of_their_area() {
        assert_eq!(effect_aspect(None), 2.0, "configurations without desktop placement are unchanged");
        let old = config(
            serde_json::json!({ "enabled": true, "devices": [{ "name": "s", "backend": "wled", "host": "h" }] }),
        );
        let none = canvas_frame(&old, &monitors(), Some(monitors()[1]), Shows::Effect);
        assert_eq!(effect_aspect(none.as_ref()), 2.0);
        // Three 1920 px monitors side by side and a keyboard below them: about 3.6:1.
        let three = [0.0, 1920.0, 3840.0].map(|x| DesktopRect::new(x, 0.0, 1920.0, 1080.0));
        let keyboard = config(serde_json::json!({ "enabled": true, "devices": [
            { "name": "Keyboard", "backend": "qmk", "position": [2000.0, 1200.0], "size": [1700.0, 400.0] }
        ] }));
        let frame = canvas_frame(&keyboard, &three, Some(three[1]), Shows::Effect).unwrap();
        assert_eq!(frame.area, DesktopRect::new(0.0, 0.0, 5760.0, 1600.0));
        assert_eq!(effect_aspect(Some(&frame)), 3.6);
        // In the shared canvas definition the effect is the whole canvas, in desktop pixels.
        let view = effect_view(Some(&frame)).unwrap();
        assert!(view.is_whole() && view.canvas == [5760.0, 1600.0]);
        assert_eq!(effect_view(none.as_ref()), None);
        // A circle of the shader (`uv.x * aspect`) is as wide as high on the desktop: a radius of
        // 0.1 in units of the height covers 0.1 / aspect of the width, 160 px either way.
        let aspect = effect_aspect(Some(&frame));
        assert!((0.1 / aspect * frame.area.width - 0.1 * frame.area.height).abs() < 1e-3);
        // Odd areas are kept within limits; an empty one counts as no frame.
        let strip = CanvasFrame { area: DesktopRect::new(0.0, 0.0, 10_000.0, 10.0), ..CanvasFrame::default() };
        assert_eq!(effect_aspect(Some(&strip)), 10.0);
        assert_eq!(effect_aspect(Some(&CanvasFrame::default())), 2.0);
    }

    #[test]
    fn previews_get_a_frame_also_for_canvas_coordinates() {
        let primary = monitors()[1];
        let monitor = preview_frame(None, Some(primary), Shows::Monitor).unwrap();
        assert_eq!(monitor.visible, [primary]);
        let effect = preview_frame(None, Some(primary), Shows::Effect).unwrap();
        assert!(effect.visible.is_empty() && effect.area == primary);
        let real = CanvasFrame { area: DesktopRect::new(1.0, 2.0, 3.0, 4.0), ..CanvasFrame::default() };
        assert_eq!(preview_frame(Some(&real), Some(primary), Shows::Effect), Some(real));
        assert_eq!(preview_frame(None, None, Shows::Effect), None);
    }
}
