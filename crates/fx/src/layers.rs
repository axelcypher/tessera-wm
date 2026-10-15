//! Surfaces with image layers (scenes), platform independent.
//!
//! A layered surface renders its background program into a texture at the program's own frame
//! rate and composites the layers over it at the window's resolution. The layers follow the
//! smoothed cursor position ([`tessera_config::parallax`]), so between two background frames a
//! frame is only composited when the layers moved, and nothing at all happens on the GPU while
//! the cursor rests and the smoothing has settled over a static background ([`plan_tick`]).
//! The cursor is only looked at while the surface ticks, i.e. while it is visible and not
//! paused, and only if the layers can move at all (parallax strength, an axis and a layer depth
//! other than 0): over a static background such a surface checks the cursor
//! [`IDLE_POLL_FPS`] times a second, one whose layers cannot move ticks [`STILL_FPS`] times a
//! second without looking at it.

use std::time::Instant;

use tessera_config::desktop_space::CanvasView;
use tessera_config::parallax::{self, Smoothed};

use crate::plan::LayerPlan;
use crate::shader::{LayerConstants, MAX_LAYERS};

/// The tick rate of a surface whose layers rest over a static background: how often it looks
/// whether the cursor moved (no GPU work).
pub const IDLE_POLL_FPS: u32 = 15;

/// The tick rate of a surface whose layers cannot move, over a static background (it does not
/// look at the cursor; a loaded or edited layer wakes it at once).
pub const STILL_FPS: u32 = 1;

/// Longest smoothing step in seconds (a stalled thread does not make the layers jump).
const MAX_STEP: f32 = 0.25;

/// The motion of one surface's layers.
#[derive(Debug, Clone, Default)]
pub struct LayerMotion {
    smoothed: Smoothed,
    last: Option<Instant>,
    /// The position of the last composited frame.
    drawn: Option<[f32; 2]>,
    moving: bool,
}

impl LayerMotion {
    /// Follows the cursor `target` (from [`parallax::cursor_position`]) up to `now` on a
    /// surface of `size` pixels; returns whether the layers still move.
    pub fn update(&mut self, plan: &LayerPlan, target: [f32; 2], size: [f32; 2], now: Instant) -> bool {
        let dt = self.last.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32().min(MAX_STEP));
        self.last = Some(now);
        let max = parallax::max_shift_px(&plan.parallax, &plan.layers, size);
        self.moving = self.smoothed.step(target, dt, plan.parallax.smoothing, max);
        self.moving
    }

    /// Where the cursor was at the last update (-1..1 per axis).
    #[must_use]
    pub const fn target(&self) -> [f32; 2] {
        self.smoothed.target
    }

    /// The position to draw (-1..1 per axis).
    #[must_use]
    pub const fn position(&self) -> [f32; 2] {
        self.smoothed.position
    }

    /// Whether the layers still move (smoothing not settled).
    #[must_use]
    pub const fn moving(&self) -> bool {
        self.moving
    }

    /// Whether the position differs visibly from the last composited frame.
    #[must_use]
    pub fn changed(&self, plan: &LayerPlan, size: [f32; 2]) -> bool {
        let max = parallax::max_shift_px(&plan.parallax, &plan.layers, size);
        self.drawn.is_none_or(|d| !parallax::settled(d, self.smoothed.position, max))
    }

    /// A frame with the current position was composited.
    pub const fn drawn(&mut self) {
        self.drawn = Some(self.smoothed.position);
    }

    /// The surface paused: the next update starts a new smoothing step (no jump for the time
    /// spent paused), and the next frame is composited.
    pub const fn pause(&mut self) {
        self.last = None;
        self.drawn = None;
    }
}

/// The inputs of one tick of a layered surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct TickInputs {
    /// A frame must be presented (new or resized swap chain, new program, layers loaded).
    pub needs_frame: bool,
    /// The background texture is missing or outdated (new program, new size).
    pub needs_background: bool,
    /// The background changes by itself (a shader program; the fallback colour does not).
    pub animated: bool,
    /// The background's own frame is due.
    pub background_due: bool,
    /// The layers moved visibly since the last composited frame.
    pub moved: bool,
    /// The layers are still moving.
    pub moving: bool,
    /// Frame rate of the background.
    pub background_fps: u32,
    /// Frame rate while the layers move.
    pub layer_fps: u32,
    /// The layers can move at all (otherwise the cursor does not matter).
    pub can_move: bool,
    /// Widgets over the wallpaper change from frame to frame (see [`crate::widgets`]): every
    /// tick composites, at the layer rate.
    pub overlay_animating: bool,
    /// A widget waits for audio: while nothing else ticks, the surface ticks at
    /// [`IDLE_POLL_FPS`] to notice it.
    pub overlay_listening: bool,
}

/// What a layered surface does at one tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerTick {
    /// Render the background program into its texture.
    pub background: bool,
    /// Composite and present a frame.
    pub composite: bool,
    /// The tick rate from now on.
    pub fps: u32,
}

/// Decides one tick: the background renders when it is due (or outdated), a frame is
/// composited when anything visible changed, and the tick rate is the layers' rate while they
/// (or widgets) move, the background's rate while it animates, [`IDLE_POLL_FPS`] while the
/// layers rest (or widgets wait for audio) and [`STILL_FPS`] otherwise.
#[must_use]
pub fn plan_tick(i: &TickInputs) -> LayerTick {
    let background = i.needs_background || (i.animated && i.background_due);
    let composite = background || i.needs_frame || i.moved || i.overlay_animating;
    let fps = if i.moving || i.overlay_animating {
        i.layer_fps.max(i.background_fps)
    } else if i.animated {
        i.background_fps
    } else if i.can_move || i.overlay_listening {
        IDLE_POLL_FPS.min(i.layer_fps)
    } else {
        STILL_FPS
    };
    LayerTick { background, composite, fps: fps.max(1) }
}

/// The composite constants for a surface of `size` pixels: every layer whose image (of the
/// given size) is loaded gets its texture transform and opacity; the others stay transparent.
///
/// With a canvas `view` (`span = "desktop"`) the layers are placed on the whole canvas, and the
/// surface shows its part of them: two monitors show the two halves of one layer.
#[must_use]
pub fn composite_constants(
    plan: &LayerPlan,
    images: &[Option<[u32; 2]>],
    size: [u32; 2],
    position: [f32; 2],
    view: Option<&CanvasView>,
) -> LayerConstants {
    let size = [size[0].max(1) as f32, size[1].max(1) as f32];
    // Where the layers are placed (the canvas, or the surface itself) and where the surface lies
    // in it.
    let (area, offset, shown) = match view {
        Some(v) => (
            [(v.canvas[0] as f32).max(1.0), (v.canvas[1] as f32).max(1.0)],
            [v.offset[0] as f32, v.offset[1] as f32],
            [(v.size[0] as f32).max(1.0), (v.size[1] as f32).max(1.0)],
        ),
        None => (size, [0.0; 2], size),
    };
    let mut c = LayerConstants::default();
    for (i, (layer, image)) in plan.layers.iter().zip(images).take(MAX_LAYERS).enumerate() {
        let Some([w, h]) = image else { continue };
        let rect = parallax::layer_rect(&plan.parallax, layer, [*w as f32, *h as f32], area, position);
        c.transform[i] = view_transform(rect, offset, shown);
        c.opacity[i] = parallax::opacity(layer);
    }
    c
}

/// The texture transform of a layer drawn at `rect` (pixels of the area the layers are placed
/// on) for a surface that shows the part `shown` pixels large at `offset` of that area:
/// `layer_uv = uv * [x, y] + [z, w]`, `uv` 0..1 over the surface. For the whole area this is
/// [`parallax::uv_transform`].
#[must_use]
pub fn view_transform(rect: [f32; 4], offset: [f32; 2], shown: [f32; 2]) -> [f32; 4] {
    let (w, h) = (rect[2].max(1e-3), rect[3].max(1e-3));
    [shown[0] / w, shown[1] / h, (offset[0] - rect[0]) / w, (offset[1] - rect[1]) / h]
}

/// Premultiplies RGBA8 pixels by their alpha (in place), so that filtering and mipmaps do not
/// bleed the colour of transparent pixels into the edges of an overlay.
pub fn premultiply(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tessera_config::fx::{Parallax, WallpaperLayer};

    use super::*;

    fn plan(layers: usize) -> LayerPlan {
        LayerPlan {
            scene: "s".into(),
            parallax: Parallax::default(),
            layers: (0..layers).map(|i| WallpaperLayer::new(format!("{i}.png"))).collect(),
            modified: Vec::new(),
            fps: 30,
        }
    }

    fn inputs() -> TickInputs {
        TickInputs {
            needs_frame: false,
            needs_background: false,
            animated: true,
            background_due: false,
            moved: false,
            moving: false,
            background_fps: 20,
            layer_fps: 30,
            can_move: true,
            overlay_animating: false,
            overlay_listening: false,
        }
    }

    /// Widgets that animate composite every tick at the layer rate; idle ones that wait for
    /// audio keep a slow tick; nothing else changes.
    #[test]
    fn widgets_tick_at_the_layer_rate_while_they_animate() {
        let still = TickInputs { animated: false, can_move: false, ..inputs() };
        let tick = plan_tick(&TickInputs { overlay_animating: true, ..still });
        assert_eq!(tick, LayerTick { background: false, composite: true, fps: 30 });
        let tick = plan_tick(&TickInputs { overlay_animating: true, ..inputs() });
        assert_eq!(tick, LayerTick { background: false, composite: true, fps: 30 }, "faster than the background");
        let tick = plan_tick(&TickInputs { overlay_listening: true, ..still });
        assert_eq!(tick, LayerTick { background: false, composite: false, fps: IDLE_POLL_FPS }, "idle: nothing drawn");
        assert_eq!(plan_tick(&TickInputs { overlay_listening: true, ..inputs() }).fps, 20, "the background's rate");
    }

    #[test]
    fn idle_static_backgrounds_render_nothing() {
        let tick = plan_tick(&TickInputs { animated: false, ..inputs() });
        assert_eq!(tick, LayerTick { background: false, composite: false, fps: IDLE_POLL_FPS });
        // A moving cursor composites at the layer rate, without touching the background.
        let tick = plan_tick(&TickInputs { animated: false, moved: true, moving: true, ..inputs() });
        assert_eq!(tick, LayerTick { background: false, composite: true, fps: 30 });
        // The last step onto the target is still drawn, then the rate drops.
        let tick = plan_tick(&TickInputs { animated: false, moved: true, ..inputs() });
        assert_eq!(tick, LayerTick { background: false, composite: true, fps: IDLE_POLL_FPS });
        // A layer that finished loading needs one frame.
        let tick = plan_tick(&TickInputs { animated: false, needs_frame: true, ..inputs() });
        assert!(tick.composite && !tick.background);
        // A low frame rate is not raised by the idle poll.
        assert_eq!(plan_tick(&TickInputs { animated: false, layer_fps: 5, ..inputs() }).fps, 5);
        // Layers that cannot move do not need the cursor: the surface nearly sleeps.
        let tick = plan_tick(&TickInputs { animated: false, can_move: false, ..inputs() });
        assert_eq!(tick, LayerTick { background: false, composite: false, fps: STILL_FPS });
        assert_eq!(plan_tick(&TickInputs { can_move: false, ..inputs() }).fps, 20, "the background's rate");
    }

    #[test]
    fn animated_backgrounds_render_at_their_rate() {
        let tick = plan_tick(&inputs());
        assert_eq!(tick, LayerTick { background: false, composite: false, fps: 20 }, "between background frames");
        let tick = plan_tick(&TickInputs { background_due: true, ..inputs() });
        assert_eq!(tick, LayerTick { background: true, composite: true, fps: 20 });
        let tick = plan_tick(&TickInputs { moved: true, moving: true, ..inputs() });
        assert_eq!(
            tick,
            LayerTick { background: false, composite: true, fps: 30 },
            "layers faster than the background"
        );
        let tick = plan_tick(&TickInputs { needs_background: true, ..inputs() });
        assert!(tick.background && tick.composite, "a new program or size renders the background");
    }

    #[test]
    fn motion_settles_and_only_changes_are_drawn() {
        let p = plan(1);
        let size = [1920.0, 1080.0];
        let t0 = Instant::now();
        let mut m = LayerMotion::default();
        assert!(!m.update(&p, [0.0, 0.0], size, t0), "at rest in the centre");
        assert!(m.changed(&p, size), "nothing drawn yet");
        m.drawn();
        assert!(!m.changed(&p, size));
        // The cursor moves to a corner: the layers follow over several frames.
        let mut t = t0;
        let (mut ticks, mut frames) = (0, 0);
        loop {
            t += Duration::from_millis(33);
            let moving = m.update(&p, [1.0, 1.0], size, t);
            // The last sub-pixel steps of the approach are not worth a frame.
            if m.changed(&p, size) {
                m.drawn();
                frames += 1;
            }
            ticks += 1;
            if !moving {
                break;
            }
            assert!(ticks < 200);
        }
        assert_eq!(m.position(), [1.0, 1.0]);
        assert!(frames > 10 && frames <= ticks, "smoothed over {frames} frames in {ticks} ticks");
        // Resting cursor: nothing to draw.
        t += Duration::from_millis(33);
        assert!(!m.update(&p, [1.0, 1.0], size, t) && !m.changed(&p, size));
        // A pause does not count as smoothing time, and the next frame is drawn.
        m.pause();
        assert!(m.update(&p, [-1.0, 1.0], size, t + Duration::from_secs(60)), "no jump after the pause");
        assert_eq!(m.position(), [1.0, 1.0]);
        assert!(m.changed(&p, size));
        // A stalled thread moves at most one long step.
        assert!(m.update(&p, [-1.0, 1.0], size, t + Duration::from_secs(70)));
        assert!(m.position()[0] > -1.0, "{:?}", m.position());
    }

    /// In the desktop canvas a layer is placed on the canvas: neighbouring monitors show the
    /// parts of it that meet at their common edge, also while the layers are shifted.
    #[test]
    fn canvas_layers_continue_across_monitors() {
        use tessera_config::desktop_space::DesktopCanvas;
        use tessera_core::Rect;
        let p = plan(1);
        let (left, right) = (Rect::new(-1920, 0, 1920, 1080), Rect::new(0, 0, 1920, 1080));
        let canvas = DesktopCanvas::bounding([left, right]);
        let (vl, vr) = (canvas.view(left), canvas.view(right));
        for position in [[0.0, 0.0], [1.0, -0.4], [-0.7, 1.0]] {
            let cl = composite_constants(&p, &[Some([3840, 1080])], [1920, 1080], position, Some(&vl));
            let cr = composite_constants(&p, &[Some([3840, 1080])], [1920, 1080], position, Some(&vr));
            let at = |t: [f32; 4], uv: [f32; 2]| [uv[0] * t[0] + t[2], uv[1] * t[1] + t[3]];
            for v in [0.0, 0.3, 1.0] {
                let (a, b) = (at(cl.transform[0], [1.0, v]), at(cr.transform[0], [0.0, v]));
                assert!((a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5, "{position:?}: {a:?} {b:?}");
            }
            // Together the two monitors show the whole layer once (no repetition).
            let width = (at(cr.transform[0], [1.0, 0.0])[0] - at(cl.transform[0], [0.0, 0.0])[0]).abs();
            assert!((width - 1.0 / 1.06).abs() < 1e-4, "{width}");
        }
        // A canvas of one monitor is that monitor: the same constants as without a canvas.
        let alone = DesktopCanvas::bounding([right]);
        let with = composite_constants(&p, &[Some([800, 600])], [1920, 1080], [0.5, 0.5], Some(&alone.view(right)));
        let without = composite_constants(&p, &[Some([800, 600])], [1920, 1080], [0.5, 0.5], None);
        for (a, b) in with.transform[0].iter().zip(without.transform[0]) {
            assert!((a - b).abs() < 1e-6, "{with:?} {without:?}");
        }
    }

    #[test]
    fn composite_constants_cover_loaded_layers_only() {
        let p = plan(3);
        let c = composite_constants(&p, &[Some([1920, 1080]), None, Some([960, 540])], [1920, 1080], [0.0, 0.0], None);
        assert_eq!(c.opacity, [1.0, 0.0, 1.0, 0.0], "the missing image and the unused slot are transparent");
        // Centred and enlarged by the overscan (1 + 2 * 0.03).
        let k = 1.0 / 1.06;
        let t = c.transform[0];
        assert!((t[0] - k).abs() < 1e-4 && (t[1] - k).abs() < 1e-4, "{t:?}");
        assert!((t[2] - (1.0 - k) / 2.0).abs() < 1e-4, "{t:?}");
        assert_eq!(c.transform[2], c.transform[0], "a smaller image of the same aspect is scaled up alike");
        let many = composite_constants(&plan(6), &[Some([8, 8]); 6], [100, 100], [0.0, 0.0], None);
        assert_eq!(many.opacity, [1.0; 4], "at most four layers");
    }

    #[test]
    fn premultiplied_alpha() {
        let mut px = [255, 128, 0, 128, 10, 20, 30, 255, 200, 200, 200, 0];
        premultiply(&mut px);
        assert_eq!(px, [128, 64, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }
}
