//! Messages between the controller (which owns the state) and the platform threads.
//!
//! The controller computes a declarative [`RenderPlan`] — which program each surface shows,
//! with which parameters, whether it is paused, and what the RGB canvas shows — and sends it
//! whenever it changes. The render thread reconciles its GPU objects with the plan, so a plan
//! that only differs in parameter values updates constant buffers without recompiling.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Instant, SystemTime};

use serde::Serialize;
use tessera_config::RgbConfig;
use tessera_config::desktop_space::{CanvasView, DesktopCanvas};
use tessera_config::fx::{MediaFit, MediaKind, Parallax, WallpaperLayer};
use tessera_config::rgb_layout::CanvasFrame;
use tessera_core::{MonitorInfo, Rect};
use tessera_rgb::{DeviceLeds, DeviceStatus};

use crate::package::params::PackedParams;
use crate::package::{PackageKind, Program};
use crate::pause::{NotificationState, PauseReason};
use crate::shader::WORKSPACE_CHANGED_NEVER;
use crate::widgets::{WidgetPlan, WidgetTelemetry};

/// The workspace inputs of a shader (`workspace_index`, `workspace_count`,
/// `workspace_changed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkspaceInputs {
    /// The workspace shown on the monitor.
    pub index: u32,
    /// Number of workspaces of the monitor (0 = unknown: no window manager).
    pub count: u32,
    /// When the shown workspace last changed (`None` = no switch seen yet).
    pub changed: Option<Instant>,
}

impl WorkspaceInputs {
    /// `workspace_changed` at `now`: seconds since the switch, at most
    /// [`WORKSPACE_CHANGED_NEVER`].
    #[must_use]
    pub fn seconds_since_change(&self, now: Instant) -> f32 {
        self.changed.map_or(WORKSPACE_CHANGED_NEVER, |t| {
            now.saturating_duration_since(t).as_secs_f32().min(WORKSPACE_CHANGED_NEVER)
        })
    }
}

/// Identifies a wallpaper surface (one window).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SurfaceKey {
    /// The window of one monitor (by monitor id).
    Monitor(String),
    /// One window spanning all monitors.
    Span,
}

/// Where a surface lies in the desktop canvas (`span = "desktop"`, see
/// [`tessera_config::desktop_space`]): its shaders get canvas coordinates, its scene layers are
/// placed on the canvas and follow the cursor over the whole canvas, and it shares its time with
/// the other surfaces of the canvas that show the same program.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasPlacement {
    /// The canvas: the bounding box of the monitors that share it (virtual desktop coordinates).
    pub canvas: DesktopCanvas,
    /// The part of the canvas this surface shows.
    pub view: CanvasView,
}

impl CanvasPlacement {
    /// The placement of a surface covering `area` (virtual desktop coordinates) in `canvas`.
    #[must_use]
    pub fn new(canvas: DesktopCanvas, area: Rect) -> Self {
        Self { canvas, view: canvas.view(area) }
    }
}

/// The image layers a surface draws over its program (a scene, see
/// [`tessera_config::fx::WallpaperScene`]).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerPlan {
    /// Name of the scene.
    pub scene: String,
    /// How the layers follow the mouse.
    pub parallax: Parallax,
    /// The layers, back to front (at most four), with absolute image paths.
    pub layers: Vec<WallpaperLayer>,
    /// The modification time of each layer's image file (when the plan was made), so that a
    /// replaced file is loaded again.
    pub modified: Vec<Option<SystemTime>>,
    /// Frame rate while the layers move (`[wallpaper] fps`; the background keeps its own).
    pub fps: u32,
}

/// One version of an image file: its path and modification time.
pub type ImageKey = (PathBuf, Option<SystemTime>);

impl LayerPlan {
    /// The image of every layer, in layer order.
    pub fn images(&self) -> impl Iterator<Item = ImageKey> + '_ {
        self.layers.iter().enumerate().map(|(i, l)| (l.image.clone(), self.modified.get(i).copied().flatten()))
    }
}

/// An image or video as the background of a scene (see [`tessera_config::media`]).
#[derive(Debug, Clone, PartialEq)]
pub struct MediaPlan {
    /// Image or video.
    pub kind: MediaKind,
    /// The file (absolute) and its modification time when the plan was made, so that a replaced
    /// file is loaded again.
    pub key: ImageKey,
    /// How the picture fills the surface (or, on the desktop canvas, the canvas).
    pub fit: MediaFit,
    /// The colour around the picture and behind transparent images (straight RGBA, 0..1); also
    /// shown while the picture cannot be shown and there is no fallback program.
    pub color: [f32; 4],
}

/// What one surface shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfacePlan {
    /// The surface.
    pub key: SurfaceKey,
    /// `monitor_index` passed to the shader.
    pub monitor_index: u32,
    /// The program to run: the wallpaper, the background package of a scene, or the fallback of
    /// an image or video. `None`: an image or video without a fallback.
    pub program: Option<Arc<Program>>,
    /// The image or video of the scene's background (shown instead of the program while it can
    /// be shown).
    pub media: Option<Arc<MediaPlan>>,
    /// Image layers over the program (`None` = the program alone).
    pub layers: Option<Arc<LayerPlan>>,
    /// Parameter values.
    pub params: PackedParams,
    /// Frame rate (`min(wallpaper.fps, package fps)`).
    pub fps: u32,
    /// Keep the last frame instead of rendering.
    pub paused: bool,
    /// The RGB canvas samples this surface (keep a readable copy of each frame).
    pub rgb_sample: bool,
    /// Workspace inputs of the shader.
    pub workspace: WorkspaceInputs,
    /// Widgets drawn over the wallpaper.
    pub widgets: Vec<WidgetPlan>,
    /// Frame rate while a widget animates (`[wallpaper] fps`).
    pub widget_fps: u32,
    /// Audio capture is on (`[wallpaper] audio`): audio widgets wait for audio. Without it they
    /// do not look for it at all.
    pub widget_audio: bool,
    /// The surface's part of the desktop canvas (`None`: the surface is its own canvas).
    pub canvas: Option<CanvasPlacement>,
}

/// A wallpaper program rendered straight into the RGB canvas (at a few thousand pixels),
/// used while the wallpaper's own surface is paused (covered, fullscreen, manual pause), so
/// that LEDs synchronized with the wallpaper keep animating.
#[derive(Debug, Clone, PartialEq)]
pub struct ProxyPlan {
    /// The paused surface whose wallpaper this is (its animation continues from there).
    pub key: SurfaceKey,
    /// The wallpaper program.
    pub program: Arc<Program>,
    /// Parameter values.
    pub params: PackedParams,
    /// Render rate (`min(rgb.fps, wallpaper rate)`).
    pub fps: u32,
    /// `monitor_index` passed to the shader.
    pub monitor_index: u32,
    /// Size of the surface in pixels (gives the shader the surface's aspect ratio).
    pub surface: [u32; 2],
    /// The sampled part of the surface (see [`CanvasSource::Wallpaper`]).
    pub region: [f32; 4],
    /// Workspace inputs of the shader.
    pub workspace: WorkspaceInputs,
    /// The surface's part of the desktop canvas, so that the LEDs see the same picture and time
    /// as the monitor.
    pub canvas: Option<CanvasPlacement>,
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
        /// Workspace inputs of the shader (the focused monitor's).
        workspace: WorkspaceInputs,
    },
    /// The live frames of a wallpaper surface that is rendering.
    Wallpaper {
        /// The sampled surface.
        key: SurfaceKey,
        /// The sampled part of the surface: offset (`x`, `y`) and size (`z`, `w`) in normalized
        /// surface coordinates. The whole surface for per-monitor windows; the area of
        /// `rgb.sample_monitor` inside a spanned wallpaper.
        region: [f32; 4],
    },
    /// The wallpaper of a paused surface, rendered into the canvas itself.
    Proxy(Box<ProxyPlan>),
    /// What a monitor shows (DXGI desktop duplication, scaled down on the GPU).
    Screen {
        /// The monitor (id).
        monitor: String,
        /// Its area in screen coordinates.
        rect: Rect,
        /// `false` while nothing can be captured (session locked, displays off, suspended):
        /// the last picture stays and the duplication is released.
        active: bool,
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
    /// Where the canvas lies on the desktop, for devices placed in desktop coordinates
    /// (`None` while every device uses canvas coordinates; see [`crate::rgb_frame`]).
    pub frame: Option<CanvasFrame>,
}

/// The complete desired render state.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPlan {
    /// Internal resolution relative to the window size (0.1–1.0).
    pub render_scale: f32,
    /// Upper limit of the internal render height (0 = none).
    pub max_render_height: u32,
    /// Wallpaper surfaces.
    pub surfaces: Vec<SurfacePlan>,
    /// `None` when RGB is disabled.
    pub rgb: Option<RgbPlan>,
    /// Incremented when the user asks to try the GPU again (`tesserac fx resume`): the render
    /// thread lifts its GPU lockout, quarantine and suspicions
    /// ([`crate::gpu_guard::GpuGuard::reset`]).
    pub gpu_epoch: u64,
}

impl Default for RenderPlan {
    fn default() -> Self {
        Self { render_scale: 1.0, max_render_height: 0, surfaces: Vec::new(), rgb: None, gpu_epoch: 0 }
    }
}

impl RenderPlan {
    /// Whether the render device is needed (anything to render with it at all). Screen
    /// capture has its own device.
    #[must_use]
    pub fn needs_gpu(&self) -> bool {
        !self.surfaces.is_empty()
            || self
                .rgb
                .as_ref()
                .is_some_and(|r| r.canvas.as_ref().is_some_and(|c| !matches!(c, CanvasSource::Screen { .. })))
    }

    /// The canvas source, if the RGB canvas shows anything.
    #[must_use]
    pub fn canvas(&self) -> Option<&CanvasSource> {
        self.rgb.as_ref().and_then(|r| r.canvas.as_ref())
    }
}

/// Size of the offscreen target a [`ProxyPlan`] renders into: the surface's aspect ratio,
/// scaled so that the sampled region covers at least `canvas` pixels (a few thousand pixels
/// for a monitor, more for one monitor of a wide span), at most `max` per side (keeping the
/// aspect ratio).
#[must_use]
pub fn proxy_size(surface: [u32; 2], region: [f32; 4], canvas: (u32, u32), max: u32) -> (u32, u32) {
    let w = surface[0].max(1) as f32;
    let h = surface[1].max(1) as f32;
    let rw = if region[2].is_finite() && region[2] > 0.0 { region[2] } else { 1.0 };
    let rh = if region[3].is_finite() && region[3] > 0.0 { region[3] } else { 1.0 };
    let max = max.max(1) as f32;
    let scale = (canvas.0 as f32 / (w * rw)).max(canvas.1 as f32 / (h * rh)).min(max / w).min(max / h);
    let side = |v: f32| (v * scale).ceil().clamp(1.0, max) as u32;
    (side(w), side(h))
}

/// The internal render scale of a surface `height` pixels high: `render_scale`, lowered so
/// that the render height stays at most `max_height` (0 = no limit).
#[must_use]
pub fn effective_scale(render_scale: f32, max_height: u32, height: u32) -> f32 {
    let scale = if render_scale.is_finite() { render_scale.clamp(0.1, 1.0) } else { 1.0 };
    if max_height == 0 || height == 0 {
        return scale;
    }
    scale.min(max_height as f32 / height as f32).clamp(0.1, 1.0)
}

/// Window related configuration for the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct WindowConfig {
    /// Create wallpaper windows.
    pub enabled: bool,
    /// One window spanning all monitors (`span = true`; the desktop canvas uses a window per
    /// monitor).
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

/// What the render thread reports about the GPU besides program statuses. `epoch` is the
/// [`RenderPlan::gpu_epoch`] the render thread had applied: a notice sent before it applied a
/// later epoch (`tesserac fx resume` reset everything meanwhile) is outdated and ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuNotice {
    /// Repeated device losses: GPU work is stopped for a while (see [`crate::gpu_guard`]).
    Disabled {
        /// Why, and for how long.
        reason: String,
        /// The render thread's epoch.
        epoch: u64,
    },
    /// The lockout ended (its time was up, or the GPUs of the PC changed): GPU work resumes.
    Enabled {
        /// The render thread's epoch.
        epoch: u64,
    },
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
    /// A shader rendered into the RGB canvas (effect or wallpaper proxy).
    pub canvas: Option<CanvasTelemetry>,
    /// Screen capture for `source = "screen"`.
    pub capture: Option<CaptureTelemetry>,
    /// RGB devices (from `DeviceManager::devices`, refreshed about once per second while RGB
    /// is active and whenever the render thread handles a command).
    pub devices: Vec<DeviceStatus>,
    /// The canvas position of every LED (from `DeviceManager::led_positions`, refreshed like
    /// `devices`), for `tesserac fx devices --leds`.
    pub leds: Vec<DeviceLeds>,
    /// The last canvas image the devices were fed (refreshed like `devices`; `None` while the
    /// LEDs are off), for the live preview of the settings app's device layout.
    #[serde(skip)]
    pub canvas_image: Option<crate::canvas::CpuImage>,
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
    /// Device losses since the service started.
    pub device_losses: u32,
    /// GPU work is stopped for a while after repeated device losses (the reason).
    pub disabled: Option<String>,
    /// Programs stopped for a GPU timeout (`kind/name`).
    pub quarantined: Vec<String>,
    /// Programs suspected of a GPU timeout together with others: they start again one at a
    /// time (`kind/name`).
    pub suspects: Vec<String>,
}

/// Measurements of the canvas shader.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CanvasTelemetry {
    /// Measured frames per second.
    pub fps: f32,
    /// Average GPU time per frame in milliseconds (timestamp queries; includes time the GPU
    /// spent on other applications in between).
    pub gpu_ms: Option<f32>,
}

/// State of the screen capture.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CaptureTelemetry {
    /// `capturing`, `paused` (nothing visible to capture), `waiting` (desktop switch, secure
    /// desktop, another program holds the duplication: retried) or `failed`.
    pub state: String,
    /// The adapter output being captured.
    pub output: Option<String>,
    /// Captured frames per second (only frames that changed are counted).
    pub fps: f32,
    /// The last frame contained protected content, which Windows blacks out.
    pub protected_content: bool,
    /// Why capture is not running.
    pub error: Option<String>,
}

/// Measurements of one surface.
#[derive(Debug, Clone, Serialize)]
pub struct SurfaceTelemetry {
    /// The surface.
    pub key: SurfaceKey,
    /// Render target size in pixels (after `render_scale` and `max_render_height`).
    pub width: u32,
    /// See `width`.
    pub height: u32,
    /// Measured frames per second (0 while paused).
    pub fps: f32,
    /// Average CPU time per frame in milliseconds.
    pub frame_ms: f32,
    /// Average GPU time per frame in milliseconds (timestamp queries; includes time the GPU
    /// spent on other applications in between). `None` until measured.
    pub gpu_ms: Option<f32>,
    /// Frames rendered since the surface was created.
    pub frames: u64,
    /// Image layers that cannot be shown, and why.
    pub layer_errors: Vec<String>,
    /// The widgets drawn on the surface.
    pub widgets: Vec<WidgetTelemetry>,
    /// The image or video background.
    pub media: Option<MediaTelemetry>,
}

/// The state of an image or video background.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MediaTelemetry {
    /// `loading`, `shown` (an image), `playing` or `paused` (a video), or `failed` (the fallback
    /// is shown).
    pub state: &'static str,
    /// The size of the picture in pixels, once known.
    pub size: Option<[u32; 2]>,
    /// The frame rate of a video.
    pub fps: Option<f64>,
    /// How a video is decoded: `hardware` (on the GPU) or `software`.
    pub decoder: Option<&'static str>,
    /// Why the picture cannot be shown.
    pub error: Option<String>,
}

/// An image or video that cannot be shown (reported once per file version by the render
/// thread, for the `media-error` notification).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaNotice {
    /// The file.
    pub path: PathBuf,
    /// Why.
    pub error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_height_is_capped() {
        assert_eq!(effective_scale(1.0, 1080, 2160), 0.5, "4K renders at 1080p");
        assert_eq!(effective_scale(1.0, 1080, 1080), 1.0);
        assert_eq!(effective_scale(0.5, 1080, 1440), 0.5, "render_scale is lower");
        assert_eq!(effective_scale(1.0, 0, 4320), 1.0, "0 = no limit");
        assert_eq!(effective_scale(1.0, 240, 100_000), 0.1, "never below 0.1");
        assert_eq!(effective_scale(f32::NAN, 1080, 1080), 1.0);
    }

    #[test]
    fn proxies_render_a_few_thousand_pixels_in_the_surface_aspect() {
        // A 16:9 monitor: 128 x 72 (the canvas width is the limit).
        assert_eq!(proxy_size([1920, 1080], [0.0, 0.0, 1.0, 1.0], (128, 64), 1024), (128, 72));
        // A portrait monitor: the canvas height is the limit.
        assert_eq!(proxy_size([1080, 1920], [0.0, 0.0, 1.0, 1.0], (128, 64), 1024), (128, 228));
        // One of two monitors of a span: the sampled half still gets the canvas resolution.
        assert_eq!(proxy_size([3840, 1080], [0.5, 0.0, 0.5, 1.0], (128, 64), 1024), (256, 72));
        // Tiny regions are capped; nonsense regions count as the whole surface.
        assert_eq!(proxy_size([3840, 1080], [0.0, 0.0, 0.01, 1.0], (128, 64), 1024), (1024, 288));
        assert_eq!(proxy_size([1920, 1080], [0.0, 0.0, f32::NAN, 0.0], (128, 64), 1024), (128, 72));
        assert_eq!(proxy_size([0, 0], FULL_REGION, (128, 64), 1024), (128, 128));
    }

    #[test]
    fn workspace_changes_count_from_the_switch() {
        let t0 = Instant::now();
        let ws = WorkspaceInputs { index: 2, count: 4, changed: Some(t0) };
        assert!((ws.seconds_since_change(t0 + std::time::Duration::from_millis(1500)) - 1.5).abs() < 1e-4);
        assert_eq!(WorkspaceInputs::default().seconds_since_change(t0), WORKSPACE_CHANGED_NEVER);
        let long = t0 + std::time::Duration::from_secs(200_000);
        assert_eq!(ws.seconds_since_change(long), WORKSPACE_CHANGED_NEVER);
    }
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
