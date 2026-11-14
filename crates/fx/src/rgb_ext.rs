//! Integration points with `tessera-rgb` beyond its basic contract (`new`, `update_config`,
//! `render`, `devices`, `all_off`). Every use of the additions goes through this module.

use tessera_config::rgb_layout::CanvasFrame;
use tessera_rgb::{DeviceLeds, DeviceManager};

/// Tells the device manager the aspect ratio (width / height) of the canvas it samples, so
/// that ring layouts are round on the real surface.
pub(crate) fn set_canvas_aspect(manager: &mut DeviceManager, aspect: f32) {
    manager.set_canvas_aspect(aspect);
}

/// Tells the device manager where the canvas lies on the desktop (devices placed in desktop
/// coordinates; `None` while every device uses canvas coordinates).
pub(crate) fn set_canvas_frame(manager: &mut DeviceManager, frame: Option<&CanvasFrame>) {
    manager.set_canvas_frame(frame);
}

/// The canvas position of every LED of every device whose LED count is known (for the layout
/// preview of `tesserac fx devices --leds`).
pub(crate) fn led_positions(manager: &mut DeviceManager) -> Vec<DeviceLeds> {
    manager.led_positions()
}

/// The PC woke up from standby: USB devices that may have been reset are set up anew and get
/// the last frame again.
pub(crate) fn resumed(manager: &DeviceManager) {
    manager.resumed();
}

/// "Retry now": the connections of the named device (`None`: of every device with a problem)
/// try again at once. Returns how many were asked.
pub(crate) fn retry(manager: &DeviceManager, device: Option<&str>) -> usize {
    manager.retry(device)
}

/// Turns every LED off and releases the device connections with a bounded wait (used when RGB
/// is disabled and at exit).
pub(crate) fn shutdown(manager: DeviceManager) {
    manager.shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrappers_accept_an_idle_manager() {
        let mut manager = DeviceManager::new(&tessera_config::RgbConfig::default());
        set_canvas_aspect(&mut manager, 2.0);
        set_canvas_frame(&mut manager, Some(&CanvasFrame::default()));
        set_canvas_frame(&mut manager, None);
        resumed(&manager);
        assert_eq!(retry(&manager, None), 0);
        assert!(led_positions(&mut manager).is_empty());
        shutdown(manager);
    }
}
