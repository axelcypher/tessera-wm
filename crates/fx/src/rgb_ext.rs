//! Integration points with `tessera-rgb` beyond its five-method contract
//! (`new`, `update_config`, `render`, `devices`, `all_off`).
//!
//! The finished `tessera-rgb` adds `DeviceManager::set_canvas_aspect` (geometry of ring
//! layouts) and `DeviceManager::shutdown` (LEDs off with a bounded wait). This crate is written
//! against the contract only, so every use of an addition goes through this module; the bodies
//! below implement the same intent with contract methods and are the only place to change when
//! the additions are wired up:
//!
//! * [`set_canvas_aspect`] → `manager.set_canvas_aspect(aspect)`
//! * [`shutdown`] → `manager.shutdown()`

use tessera_rgb::DeviceManager;

/// Tells the device manager the aspect ratio (width / height) of the canvas it samples, so
/// that ring layouts are round on the real surface. Without the addition this is a no-op (the
/// manager assumes 16:9).
pub(crate) fn set_canvas_aspect(manager: &mut DeviceManager, aspect: f32) {
    let _ = (manager, aspect);
}

/// Turns every LED off and releases the device connections (used when RGB is disabled and at
/// exit).
pub(crate) fn shutdown(mut manager: DeviceManager) {
    manager.all_off();
    drop(manager);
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
