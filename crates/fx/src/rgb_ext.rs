//! Integration points with `tessera-rgb` beyond its basic contract (`new`, `update_config`,
//! `render`, `devices`, `all_off`). Every use of the additions goes through this module.

use tessera_rgb::DeviceManager;

/// Tells the device manager the aspect ratio (width / height) of the canvas it samples, so
/// that ring layouts are round on the real surface.
pub(crate) fn set_canvas_aspect(manager: &mut DeviceManager, aspect: f32) {
    manager.set_canvas_aspect(aspect);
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
        shutdown(manager);
    }
}
