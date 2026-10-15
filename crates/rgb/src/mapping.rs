//! Where each LED sits on the canvas.
//!
//! Every device occupies a rectangle (on the normalized canvas, or in desktop pixels) and its
//! LEDs are distributed inside it according to the configured layout. The geometry is shared
//! with the device layout editor of the settings app and lives in
//! [`tessera_config::rgb_layout`]; the backends use it through this module. Positions are
//! computed only when the layout, the LED count, the canvas aspect or the canvas frame changes;
//! rendering reuses them.

pub(crate) use tessera_config::rgb_layout::{
    AutoGeometry, CanvasFrame, DEFAULT_ASPECT, Matrix, Placement, Rect, ZoneGeometry, sample_positions,
};
