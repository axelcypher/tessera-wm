//! Messages between the controller (which owns the state) and the platform threads.
//!
//! The controller computes a declarative [`RenderPlan`] — which program each surface shows,
//! with which parameters, whether it is paused, and what the RGB canvas shows — and sends it
//! whenever it changes. The render thread reconciles its GPU objects with the plan, so a plan
//! that only differs in parameter values updates constant buffers without recompiling.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use serde::Serialize;
use tessera_config::RgbConfig;
use tessera_core::MonitorInfo;
use tessera_rgb::DeviceStatus;

use crate::package::params::PackedParams;
use crate::package::{PackageKind, Program};
use crate::pause::{NotificationState, PauseReason};

/// Identifies a wallpaper surface (one window).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SurfaceKey {
    /// The window of one monitor (by monitor id).
    Monitor(String),
    /// One window spanning all monitors.
    Span,
}

/// What one surface shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfacePlan {
    /// The surface.
    pub key: SurfaceKey,
    /// `monitor_index` passed to the shader.
    pub monitor_index: u32,
    /// The program to run.
    pub program: Arc<Program>,
    /// Parameter values.
    pub params: PackedParams,
    /// Frame rate (`min(wallpaper.fps, package fps)`).
    pub fps: u32,
    /// Keep the last frame instead of rendering.
    pub paused: bool,
    /// The RGB canvas samples this surface (keep a readable copy of each frame).
    pub rgb_sample: bool,
}

/// What the RGB canvas shows.
#[derive(Debug, Clone, PartialEq)]
pub enum CanvasSource {
    /// An effect package rendered offscreen.
    Effect {
        /// The effect program.
        program: Arc<Program>,
        /// Parameter values (boxed: the array is large compared to the other variant).
        params: Box<PackedParams>,
        /// Render rate of the effect (`min(rgb.fps, package fps)`).
        fps: u32,
    },
    /// The live (or, while paused, the last) frame of a wallpaper surface.
    Wallpaper {
        /// The sampled surface.
        key: SurfaceKey,
        /// The sampled part of the surface: offset (`x`, `y`) and size (`z`, `w`) in normalized
        /// surface coordinates. The whole surface for per-monitor windows; the area of
        /// `rgb.sample_monitor` inside a spanned wallpaper.
        region: [f32; 4],
    },
}

/// The whole surface as a sampling region.
pub const FULL_REGION: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// A workspace flash.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlashPlan {
    /// Colour (alpha scales the strength).
    pub color: [f32; 4],
    /// When it started.
    pub started: Instant,
}

/// RGB part of the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct RgbPlan {
    /// Configuration for `DeviceManager::update_config`.
    pub config: Arc<RgbConfig>,
    /// `None` = all LEDs off (source off, or idle).
    pub canvas: Option<CanvasSource>,
    /// Device update rate.
    pub fps: u32,
    /// The latest workspace flash.
    pub flash: Option<FlashPlan>,
}

/// The complete desired render state.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPlan {
    /// Internal resolution relative to the window size (0.1–1.0).
    pub render_scale: f32,
    /// Wallpaper surfaces.
    pub surfaces: Vec<SurfacePlan>,
    /// `None` when RGB is disabled.
    pub rgb: Option<RgbPlan>,
}

impl Default for RenderPlan {
    fn default() -> Self {
        Self { render_scale: 1.0, surfaces: Vec::new(), rgb: None }
    }
}

impl RenderPlan {
    /// Whether a GPU device is needed (anything to render at all).
    #[must_use]
    pub fn needs_gpu(&self) -> bool {
        !self.surfaces.is_empty() || self.rgb.as_ref().is_some_and(|r| r.canvas.is_some())
    }
}

/// Window related configuration for the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct WindowConfig {
    /// Create wallpaper windows.
    pub enabled: bool,
    /// One window spanning all monitors.
    pub span: bool,
    /// Poll window coverage once per second (fallback without the daemon).
    pub poll_coverage: bool,
    /// Track the foreground window for the fullscreen pause.
    pub track_fullscreen: bool,
}

/// Desktop observations of the UI thread (monitors are identified by id).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct DesktopState {
    /// The shell's notification state.
    pub notification: NotificationState,
    /// Monitor of the foreground window.
    pub foreground_monitor: Option<String>,
    /// Monitors covered by a fullscreen foreground window.
    pub fullscreen: Vec<String>,
    /// Monitors whose work area is covered by windows (only with `poll_coverage`).
    pub covered: Vec<String>,
}

/// A change of machine state reported by the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemUpdate {
    /// AC/DC power source.
    OnBattery(bool),
    /// Session lock state.
    Locked(bool),
    /// Console display power.
    DisplayOff(bool),
    /// Suspend / resume.
    Suspended(bool),
}

/// Result of preparing a program on the render thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderStatus {
    /// Wallpaper or effect.
    pub kind: PackageKind,
    /// Package name.
    pub name: String,
    /// [`Program::hash`] of the program the status is about.
    pub hash: u64,
    /// `None` if the program runs, otherwise why it shows the fallback colour.
    pub error: Option<String>,
}

/// What the render thread publishes for `tesserac fx status` and `devices`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Telemetry {
    /// GPU state.
    pub gpu: GpuTelemetry,
    /// Per surface measurements.
    pub surfaces: Vec<SurfaceTelemetry>,
    /// RGB device update rate.
    pub rgb_fps: f32,
    /// RGB devices (from `DeviceManager::devices`, refreshed about once per second while RGB
    /// is active and whenever the render thread handles a command).
    pub devices: Vec<DeviceStatus>,
}

/// GPU state.
#[derive(Debug, Clone, Default, Serialize)]
pub struct GpuTelemetry {
    /// Adapter description.
    pub adapter: Option<String>,
    /// The software rasterizer (WARP) is used.
    pub software: bool,
    /// A device exists.
    pub active: bool,
    /// The last device error.
    pub error: Option<String>,
}

/// Measurements of one surface.
#[derive(Debug, Clone, Serialize)]
pub struct SurfaceTelemetry {
    /// The surface.
    pub key: SurfaceKey,
    /// Render target size in pixels (after `render_scale`).
    pub width: u32,
    /// See `width`.
    pub height: u32,
    /// Measured frames per second (0 while paused).
    pub fps: f32,
    /// Average CPU time per frame in milliseconds.
    pub frame_ms: f32,
    /// Frames rendered since the surface was created.
    pub frames: u64,
}

/// Telemetry shared between the render thread (writer) and the controller (reader).
#[derive(Debug, Clone, Default)]
pub struct SharedTelemetry(Arc<Mutex<Telemetry>>);

impl SharedTelemetry {
    /// A copy of the current telemetry.
    #[must_use]
    pub fn get(&self) -> Telemetry {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Updates the telemetry in place.
    pub fn update(&self, f: impl FnOnce(&mut Telemetry)) {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// Monitor information reported by the UI thread.
pub type Monitors = Vec<MonitorInfo>;

/// A reason RGB output is off, for the status.
pub type RgbOffReason = Option<PauseReason>;
