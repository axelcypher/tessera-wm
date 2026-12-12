//! The scene editor of the wallpaper page: a background package with image layers that follow
//! the mouse (`[wallpaper.scenes.<name>]`), with a live preview that moves the layers with the
//! same parallax math as the renderer (`tessera_config::parallax`).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Align2, Color32, FontId, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2};
use tessera_config::fx::{MAX_SCENE_LAYERS, MediaFit, MediaKind, Parallax, WallpaperConfig, WallpaperLayer};
use tessera_config::parallax::{self, Smoothed};
use toml::{Table, Value};

use crate::keypath::KeyPath;
use crate::packages::{Package, ParamType};
use crate::strings as s;
use crate::value;

use super::fx::{package_combo, params};
use super::icons::{self, Symbol};
use super::theme;
use super::widgets::{self, Ctx};

/// Largest image file the preview decodes.
const MAX_PREVIEW_FILE: u64 = 128 * 1024 * 1024;
/// Largest image the preview decodes, in pixels per side.
const MAX_PREVIEW_SIDE: u32 = 16_384;
/// Most memory the decoder may use for one image.
const MAX_PREVIEW_ALLOC: u64 = 512 * 1024 * 1024;
/// Preview textures are scaled down to at most this many pixels per side.
const PREVIEW_TEXTURE: u32 = 1024;
/// Width of the preview in points (at most).
const PREVIEW_WIDTH: f32 = 640.0;
/// How often the preview checks whether an image file changed (while it is drawn).
const RECHECK: Duration = Duration::from_secs(1);

/// A layer image decoded for the preview.
struct PreviewImage {
    texture: egui::TextureHandle,
    /// Size of the original image in pixels (the layer placement depends on it).
    size: [f32; 2],
}

/// An image decoded (and scaled down) on a background thread, ready to become a texture.
struct Decoded {
    image: egui::ColorImage,
    /// Size of the original image in pixels.
    size: [f32; 2],
}

/// The preview of a layer image.
enum Preview {
    /// Being decoded on a background thread.
    Loading(Receiver<Result<Decoded, String>>),
    Ready(PreviewImage),
    /// Why it cannot be shown.
    Failed(String),
}

/// The preview of an image file and the version of the file it shows.
struct CachedImage {
    modified: Option<SystemTime>,
    /// When the modification time was last read.
    checked: Instant,
    preview: Preview,
}

/// Where the answer of a file dialog arrives (see [crate::platform::pick_file]).
type PickedFile = Receiver<Result<Option<PathBuf>, String>>;

/// State of the scene editor (not part of the configuration).
#[derive(Default)]
pub(crate) struct SceneEditor {
    /// The scene being edited.
    pub selected: Option<String>,
    /// Name typed for a new scene.
    pub new_name: String,
    /// The image path typed into the "New layer" row.
    new_layer: String,
    /// Why the image typed into the "New layer" row cannot be added (after Add was pressed).
    new_layer_error: Option<String>,
    /// The preview's smoothed parallax position.
    smoothed: Smoothed,
    /// Preview images by path.
    images: HashMap<PathBuf, CachedImage>,
    /// A file dialog that is open: the key it fills in and where its answer arrives.
    picking: Option<(KeyPath, PickedFile)>,
}

impl fmt::Debug for SceneEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SceneEditor")
            .field("selected", &self.selected)
            .field("new_name", &self.new_name)
            .field("new_layer", &self.new_layer)
            .field("smoothed", &self.smoothed)
            .field("images", &self.images.len())
            .finish_non_exhaustive()
    }
}

/// Scene names follow the package name rules (checked again by the validation).
fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        && name.bytes().next().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn number(table: Option<&Value>, key: &str, default: f32) -> f32 {
    table.and_then(|t| t.get(key)).and_then(value::as_f64).map_or(default, |v| v as f32)
}

fn flag(table: Option<&Value>, key: &str, default: bool) -> bool {
    table.and_then(|t| t.get(key)).and_then(Value::as_bool).unwrap_or(default)
}

/// The parallax settings of a scene table (defaults for missing or unusable values).
pub(crate) fn parallax_of(scene: &Value) -> Parallax {
    let p = scene.get("parallax");
    let d = Parallax::default();
    Parallax {
        strength: number(p, "strength", d.strength),
        invert: flag(p, "invert", d.invert),
        smoothing: number(p, "smoothing", d.smoothing),
        x: flag(p, "x", d.x),
        y: flag(p, "y", d.y),
    }
}

/// The layers of a scene table (defaults for missing or unusable values).
pub(crate) fn layers_of(scene: &Value) -> Vec<WallpaperLayer> {
    let Some(list) = scene.get("layers").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .map(|l| {
            let offset = l.get("offset").and_then(Value::as_array);
            let axis = |i: usize| offset.and_then(|o| o.get(i)).and_then(value::as_f64).map_or(0.0, |v| v as f32);
            WallpaperLayer {
                image: l.get("image").and_then(Value::as_str).unwrap_or_default().into(),
                depth: number(Some(l), "depth", 1.0),
                opacity: number(Some(l), "opacity", 1.0),
                scale: number(Some(l), "scale", 1.0),
                offset: [axis(0), axis(1)],
            }
        })
        .collect()
}

/// The directory relative image paths are resolved against: the directory of `tessera.toml`.
fn config_dir(ctx: &Ctx<'_>) -> PathBuf {
    ctx.doc
        .disk()
        .path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(tessera_config::paths::config_dir, Path::to_path_buf)
}

/// Why a file cannot be read, in words (no "Is a directory (os error 21)").
fn file_problem(path: &Path, meta: &std::io::Result<std::fs::Metadata>) -> Option<String> {
    match meta {
        Ok(m) if m.is_dir() => Some(format!("{} is a folder, not an image file", path.display())),
        Ok(_) => None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(format!("{} does not exist", path.display())),
        Err(e) => Some(format!("{}: {e}", path.display())),
    }
}

/// Reads and decodes an image file for the preview (on a background thread): at most
/// [`MAX_PREVIEW_FILE`] bytes and [`MAX_PREVIEW_SIDE`] pixels per side, scaled down to
/// [`PREVIEW_TEXTURE`] pixels per side.
fn decode_preview(path: &Path) -> Result<Decoded, String> {
    let meta = std::fs::metadata(path);
    if let Some(problem) = file_problem(path, &meta) {
        return Err(problem);
    }
    if meta.is_ok_and(|m| m.len() > MAX_PREVIEW_FILE) {
        return Err(format!("{} is larger than {} MiB", path.display(), MAX_PREVIEW_FILE / (1024 * 1024)));
    }
    let mut reader = image::ImageReader::open(path)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PREVIEW_SIDE);
    limits.max_image_height = Some(MAX_PREVIEW_SIDE);
    limits.max_alloc = Some(MAX_PREVIEW_ALLOC);
    reader.limits(limits);
    let image = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => format!("{} is too large for the preview", path.display()),
        e => format!("{}: {e}", path.display()),
    })?;
    let size = [image.width() as f32, image.height() as f32];
    let image = if image.width() > PREVIEW_TEXTURE || image.height() > PREVIEW_TEXTURE {
        image.thumbnail(PREVIEW_TEXTURE, PREVIEW_TEXTURE)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let pixels = [rgba.width() as usize, rgba.height() as usize];
    Ok(Decoded { image: egui::ColorImage::from_rgba_unmultiplied(pixels, rgba.as_raw()), size })
}

/// Starts decoding `path` on a background thread, which asks for a repaint when it is done.
fn start_decoding(egui_ctx: &egui::Context, path: &Path) -> Preview {
    let (tx, rx) = mpsc::channel();
    let path = path.to_path_buf();
    let repaint = egui_ctx.clone();
    let thread = std::thread::Builder::new().name("scene-preview".into()).spawn(move || {
        // The editor may have moved on (another file); then nobody receives the result.
        let _ = tx.send(decode_preview(&path));
        repaint.request_repaint();
    });
    match thread {
        Ok(_) => Preview::Loading(rx),
        Err(e) => Preview::Failed(format!("cannot decode the image: {e}")),
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl SceneEditor {
    /// The preview image of `path`. It is decoded on a background thread on first use, and again
    /// when the file changes (checked at most every [`RECHECK`], and not while it is decoded).
    fn image(&mut self, egui_ctx: &egui::Context, path: &Path) -> &Preview {
        let now = Instant::now();
        let cached = match self.images.entry(path.to_path_buf()) {
            Entry::Occupied(entry) => {
                let cached = entry.into_mut();
                if !matches!(cached.preview, Preview::Loading(_)) && now.duration_since(cached.checked) >= RECHECK {
                    cached.checked = now;
                    let modified = modified(path);
                    if modified != cached.modified {
                        cached.modified = modified;
                        cached.preview = start_decoding(egui_ctx, path);
                    }
                }
                cached
            }
            Entry::Vacant(entry) => entry.insert(CachedImage {
                modified: modified(path),
                checked: now,
                preview: start_decoding(egui_ctx, path),
            }),
        };
        if let Preview::Loading(rx) = &cached.preview {
            cached.preview = match rx.try_recv() {
                Ok(Ok(decoded)) => {
                    let name = format!("scene-layer:{}", path.display());
                    let texture = egui_ctx.load_texture(name, decoded.image, egui::TextureOptions::LINEAR);
                    Preview::Ready(PreviewImage { texture, size: decoded.size })
                }
                Ok(Err(e)) => Preview::Failed(e),
                Err(TryRecvError::Empty) => return &cached.preview,
                Err(TryRecvError::Disconnected) => Preview::Failed(format!("{}: cannot be decoded", path.display())),
            };
        }
        &cached.preview
    }
}

/// The colours of the background package (its colour parameters, overridden by the scene), for
/// the stand-in background of the preview.
fn background_colors(package: Option<&Package>, scene: &Value) -> (Color32, Color32) {
    let overrides = scene.get("params");
    let colors: Vec<Color32> = package
        .map(|p| p.params.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|spec| spec.ty == ParamType::Color)
        .filter_map(|spec| {
            let v = overrides.and_then(|o| o.get(&spec.id)).or(spec.default.as_ref())?;
            let c: tessera_core::Color = v.clone().try_into().ok()?;
            Some(Color32::from_rgb(c.r, c.g, c.b))
        })
        .collect();
    match colors.as_slice() {
        [] => (Color32::from_rgb(0x1b, 0x23, 0x3a), Color32::from_rgb(0x0b, 0x0d, 0x14)),
        [one] => (*one, Color32::from_rgb(0x0b, 0x0d, 0x14)),
        [a, b, ..] => (*a, *b),
    }
}

/// The image or video background of a scene, as the preview shows it.
struct MediaView {
    kind: MediaKind,
    /// The file (absolute).
    path: PathBuf,
    fit: MediaFit,
    color: Color32,
    /// The area the background fills, in screen pixels (the monitor, or the desktop canvas).
    area: [f64; 2],
}

/// The image or video of a scene table (`None` for a package background or without a file).
fn media_of(scene: &Value, base: &Path, area: [f64; 2]) -> Option<MediaView> {
    let bg = scene.get("background")?.as_table()?;
    let (kind, file) = match (bg.get("image").and_then(Value::as_str), bg.get("video").and_then(Value::as_str)) {
        (Some(f), _) if !f.trim().is_empty() => (MediaKind::Image, f),
        (_, Some(f)) if !f.trim().is_empty() => (MediaKind::Video, f),
        _ => return None,
    };
    let fit = bg
        .get("fit")
        .and_then(Value::as_str)
        .and_then(|name| match name {
            "fill" => Some(MediaFit::Cover),
            "fit" => Some(MediaFit::Contain),
            other => MediaFit::ALL.iter().find(|(_, n, _)| *n == other).map(|(f, ..)| *f),
        })
        .unwrap_or_default();
    let color = bg
        .get("color")
        .and_then(|c| c.clone().try_into::<tessera_core::Color>().ok())
        .map_or(Color32::BLACK, |c| Color32::from_rgb(c.r, c.g, c.b));
    let path = Path::new(file.trim());
    let path = if path.is_absolute() { path.to_path_buf() } else { base.join(path) };
    Some(MediaView { kind, path, fit, color, area })
}

/// Paints the stand-in background: a gradient in the package's colours with a grid that makes
/// the motion of the layers against it visible.
fn paint_stand_in(painter: &egui::Painter, rect: Rect, (top, bottom): (Color32, Color32)) {
    let mut mesh = Mesh::default();
    for (pos, color) in
        [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)]
    {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
    let grid = Stroke::new(1.0_f32, Color32::from_white_alpha(18));
    for i in 1..8 {
        let x = rect.left() + rect.width() * i as f32 / 8.0;
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], grid);
        let y = rect.top() + rect.height() * i as f32 / 8.0;
        painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], grid);
    }
}

/// Paints an image background with its fit (the same geometry as the renderer,
/// `tessera_config::media`) over its colour.
fn paint_image(painter: &egui::Painter, rect: Rect, media: &MediaView, image: &PreviewImage) {
    painter.rect_filled(rect, 0.0, media.color);
    let size = [f64::from(image.size[0]), f64::from(image.size[1])];
    let placed = tessera_config::media::placement(media.fit, size, media.area);
    // Screen pixels of the area to points of the preview.
    let k = f64::from(rect.width()) / media.area[0].max(1.0);
    let at = |x: f64, y: f64, w: f64, h: f64| {
        Rect::from_min_size(
            rect.min + Vec2::new((x * k) as f32, (y * k) as f32),
            Vec2::new((w * k) as f32, (h * k) as f32),
        )
    };
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    if tessera_config::media::tiled(media.fit) {
        let (w, h) = (placed[2].max(1.0), placed[3].max(1.0));
        let (columns, rows) = ((media.area[0] / w).ceil() as usize, (media.area[1] / h).ceil() as usize);
        // A tiny picture would need thousands of tiles: the preview stops at a few hundred.
        for i in 0..(columns * rows).min(400) {
            let (c, r) = (i % columns.max(1), i / columns.max(1));
            painter.image(image.texture.id(), at(c as f64 * w, r as f64 * h, w, h), uv, Color32::WHITE);
        }
    } else {
        painter.image(image.texture.id(), at(placed[0], placed[1], placed[2], placed[3]), uv, Color32::WHITE);
    }
}

/// The live preview: the background (an image with its fit, or a stand-in for a package or a
/// video) with the layers, which follow the pointer while it is over the preview (and return to
/// the centre when it leaves).
fn preview(
    ui: &mut Ui,
    editor: &mut SceneEditor,
    scene: &Value,
    package: Option<&Package>,
    (aspect, area): (f32, [f64; 2]),
    base: &Path,
) {
    let width = ui.available_width().clamp(160.0, PREVIEW_WIDTH);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, width / aspect), Sense::hover());
    let painter = ui.painter_at(rect);
    let media = media_of(scene, base, area);
    let mut pending = Vec::new();
    let mut problems = Vec::new();
    match &media {
        Some(m) if m.kind == MediaKind::Image => match editor.image(ui.ctx(), &m.path) {
            Preview::Ready(image) => paint_image(&painter, rect, m, image),
            Preview::Loading(_) => {
                painter.rect_filled(rect, 0.0, m.color);
                pending.push("Background: loading…".to_owned());
            }
            Preview::Failed(e) => {
                painter.rect_filled(rect, 0.0, m.color);
                problems.push(format!("Background: {e}"));
            }
        },
        Some(m) => {
            paint_stand_in(&painter, rect, (m.color, Color32::from_rgb(0x0b, 0x0d, 0x14)));
            pending.push("Background: the video plays on the desktop".to_owned());
        }
        None => paint_stand_in(&painter, rect, background_colors(package, scene)),
    }

    let p = parallax_of(scene);
    let layers = layers_of(scene);
    let size = [rect.width(), rect.height()];
    let area = [f64::from(rect.left()), f64::from(rect.top()), f64::from(rect.width()), f64::from(rect.height())];
    let target = response
        .hover_pos()
        .map_or([0.0, 0.0], |pos| parallax::cursor_position([f64::from(pos.x), f64::from(pos.y)], area));
    let dt = ui.input(|i| i.unstable_dt).clamp(0.0, 0.1);
    let max = parallax::max_shift_px(&p, &layers, size);
    if editor.smoothed.step(target, dt, p.smoothing, max) {
        ui.ctx().request_repaint();
    }
    let position = editor.smoothed.position;
    // Textures of images no longer used are released (the background's is kept).
    let mut used: Vec<PathBuf> = layers.iter().map(|l| l.resolve_image(base)).collect();
    used.extend(media.as_ref().filter(|m| m.kind == MediaKind::Image).map(|m| m.path.clone()));
    editor.images.retain(|path, _| used.contains(path));
    for (i, layer) in layers.iter().enumerate().take(MAX_SCENE_LAYERS) {
        if layer.image.as_os_str().is_empty() {
            pending.push(format!("Layer {}: no image yet", i + 1));
            continue;
        }
        match editor.image(ui.ctx(), &layer.resolve_image(base)) {
            Preview::Ready(image) => {
                let r = parallax::layer_rect(&p, layer, image.size, size, position);
                let at = Rect::from_min_size(rect.min + Vec2::new(r[0], r[1]), Vec2::new(r[2], r[3]));
                let alpha = (parallax::opacity(layer) * 255.0).round() as u8;
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter.image(image.texture.id(), at, uv, Color32::from_white_alpha(alpha));
            }
            Preview::Loading(_) => pending.push(format!("Layer {}: loading…", i + 1)),
            Preview::Failed(e) => problems.push(format!("Layer {}: {e}", i + 1)),
        }
    }
    if !pending.is_empty() {
        painter.text(
            rect.left_top() + Vec2::new(8.0, 6.0),
            Align2::LEFT_TOP,
            pending.join("\n"),
            FontId::proportional(12.0),
            Color32::from_white_alpha(200),
        );
    }
    let caption = match (response.hovered(), &media) {
        (true, _) => "Move the mouse over the preview: the layers follow it like on the desktop.",
        (false, Some(m)) if m.kind == MediaKind::Image => "Point at the preview to try the parallax.",
        _ => "Point at the preview to try the parallax. The background is a stand-in in its colours.",
    };
    painter.text(
        rect.left_bottom() + Vec2::new(8.0, -6.0),
        Align2::LEFT_BOTTOM,
        caption,
        FontId::proportional(12.0),
        Color32::from_white_alpha(170),
    );
    if ui.input(|i| !i.raw.hovered_files.is_empty()) {
        painter.rect_filled(rect, 4.0, Color32::from_black_alpha(120));
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Drop to add a layer",
            FontId::proportional(18.0),
            Color32::WHITE,
        );
    }
    for problem in problems {
        icons::label(ui, Symbol::TriangleAlert, widgets::warning(), RichText::new(problem).color(widgets::warning()));
    }
}

/// A slider value as written to the file: rounded to `decimals` (no `0.5199999809265137` from
/// the `f32` the slider works with).
fn rounded(v: f32, decimals: i32) -> Value {
    let k = 10f64.powi(decimals);
    Value::Float((f64::from(v) * k).round() / k)
}

/// A slider that stores its value at `path` (one undo step per drag). The range is the one the
/// configuration allows (`logarithmic` for ranges over orders of magnitude); a value outside it
/// is shown as it is and only changed when the slider is used (the problems list reports it).
fn slider(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    current: f32,
    range: std::ops::RangeInclusive<f32>,
    logarithmic: bool,
) {
    let mut v = current;
    let slider = egui::Slider::new(&mut v, range).clamping(egui::SliderClamping::Edits).logarithmic(logarithmic);
    let resp = widgets::add_value(ui, widgets::is_unset(ctx, path), slider.max_decimals(2));
    if resp.changed() && v.to_bits() != current.to_bits() {
        ctx.set(path, rounded(v, 2));
    }
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

fn checkbox(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: bool, text: &str) {
    let mut v = current;
    if widgets::checkbox(ui, &mut v, text).changed() {
        ctx.set(path, Value::Boolean(v));
    }
}

fn layer_table(image: &str) -> Value {
    let mut t = Table::new();
    t.insert("image".into(), Value::String(image.to_owned()));
    Value::Table(t)
}

/// The file kinds a layer image can be (the preview and the renderer read PNG and JPEG).
const LAYER_IMAGES: &[&str] = &["png", "jpg", "jpeg"];

/// The editor of one layer.
fn layer_editor(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    picking: &mut Option<(KeyPath, PickedFile)>,
    path: &KeyPath,
    layer: &WallpaperLayer,
) {
    widgets::grid(ui, (path, "layer"), |ui| {
        let image = path.key("image");
        widgets::row(
            ui,
            ctx,
            &image,
            "Image",
            Some(
                "A PNG (transparency is kept) or JPEG file. Relative paths are relative to the folder of tessera.toml. You can also drop a file onto this window.",
            ),
            |ui, ctx| {
                widgets::edit_string(
                    ui,
                    ctx,
                    &image,
                    &layer.image.to_string_lossy(),
                    "C:\\Users\\me\\Pictures\\foreground.png",
                );
                if ui.add_enabled(picking.is_none(), egui::Button::new("Browse…")).clicked() {
                    let dialog = crate::platform::pick_file("Choose the image of the layer", "Images", LAYER_IMAGES);
                    *picking = Some((image.clone(), dialog));
                }
            },
        );
        let p = path.key("depth");
        widgets::row(
            ui,
            ctx,
            &p,
            "Depth",
            Some(
                "How strongly the layer follows the mouse: 1 = the parallax strength, 0 = not at all, negative = the other way round. Layers with different depths look three-dimensional.",
            ),
            |ui, ctx| {
                slider(ui, ctx, &p, layer.depth, parallax::DEPTH_RANGE.0..=parallax::DEPTH_RANGE.1, false);
            },
        );
        let p = path.key("opacity");
        widgets::row(ui, ctx, &p, "Opacity", None, |ui, ctx| slider(ui, ctx, &p, layer.opacity, 0.0..=1.0, false));
        let p = path.key("scale");
        widgets::row(
            ui,
            ctx,
            &p,
            "Size",
            Some(
                "1 covers the whole screen (plus a margin for the parallax shift); smaller values leave the background visible around the image.",
            ),
            |ui, ctx| {
                slider(ui, ctx, &p, layer.scale, parallax::SCALE_RANGE.0..=parallax::SCALE_RANGE.1, true);
            },
        );
        let p = path.key("offset");
        widgets::row(
            ui,
            ctx,
            &p,
            "Position",
            Some(
                "Offset of the image centre from the screen centre, as a fraction of the screen size (x to the right, y down).",
            ),
            |ui, ctx| {
                let mut offset = layer.offset;
                let mut changed = false;
                let mut stopped = false;
                let unset = widgets::is_unset(ctx, &p);
                ui.horizontal(|ui| {
                    for (v, axis) in offset.iter_mut().zip(["x", "y"]) {
                        let before = *v;
                        // A value outside the range stays as it is until it is edited.
                        let resp = widgets::add_value(
                            ui,
                            unset,
                            egui::DragValue::new(v)
                                .range(-1.0..=1.0)
                                .clamp_existing_to_range(false)
                                .speed(0.005)
                                .max_decimals(3)
                                .prefix(format!("{axis} ")),
                        );
                        changed |= resp.changed() && v.to_bits() != before.to_bits();
                        stopped |= resp.drag_stopped() || resp.lost_focus();
                    }
                });
                if changed {
                    ctx.set(&p, Value::Array(offset.iter().map(|v| rounded(*v, 3)).collect()));
                }
                if stopped {
                    ctx.doc.end_edit();
                }
            },
        );
    });
}

/// The image path a "New layer" row or a dropped file adds (as typed, without the quotes of a
/// path copied in Explorer), or why it cannot be added: a layer is only added with an existing
/// PNG or JPEG file. Relative paths are relative to `base` (the folder of `tessera.toml`).
pub(crate) fn check_layer_image(text: &str, base: &Path) -> Result<String, String> {
    let text = text.trim();
    let text = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text).trim();
    if text.is_empty() {
        return Err(s::NEW_LAYER_HINT.to_owned());
    }
    let path = Path::new(text);
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    if !matches!(ext.as_deref(), Some("png" | "jpg" | "jpeg")) {
        return Err(format!("{text} is not a PNG or JPEG file (.png, .jpg)"));
    }
    let full = if path.is_absolute() { path.to_path_buf() } else { base.join(path) };
    match file_problem(&full, &std::fs::metadata(&full)) {
        Some(problem) => Err(problem),
        None => Ok(text.to_owned()),
    }
}

/// Adds the dropped image files as layers of the scene at `scene` (up to the layer limit); other
/// files are refused with a message.
fn take_dropped_files(ui: &Ui, ctx: &mut Ctx<'_>, scene: &KeyPath, count: usize, base: &Path) {
    let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
    let list = scene.key("layers");
    let mut len = count;
    for path in dropped {
        if len >= MAX_SCENE_LAYERS {
            ctx.error(format!("A scene has at most {MAX_SCENE_LAYERS} layers"));
            break;
        }
        match check_layer_image(&path.to_string_lossy(), base) {
            Ok(image) => {
                ctx.insert(&list, len, layer_table(&image));
                len += 1;
            }
            Err(e) => ctx.error(e),
        }
    }
}

/// The "New layer" row: an image path and **Add layer**, which adds the layer only with an
/// existing image file (also with Enter in the field).
fn new_layer_row(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut SceneEditor, list: &KeyPath, len: usize, base: &Path) {
    let mut add = false;
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(s::NEW_LAYER);
            let field = widgets::field(&mut editor.new_layer).hint_text(s::NEW_LAYER_PLACEHOLDER).desired_width(360.0);
            let field = ui.add(field);
            if field.changed() {
                editor.new_layer_error = None;
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let filled = !editor.new_layer.trim().is_empty();
            let button = ui.add_enabled(filled, egui::Button::new(s::ADD_LAYER));
            add = button.on_hover_text(s::NEW_LAYER_DROP).clicked() || (enter && filled);
        });
        // Why it was not added, or what to do (always one line, so that nothing below moves).
        let line = match &editor.new_layer_error {
            Some(e) => RichText::new(e).color(widgets::error()),
            None => RichText::new(s::NEW_LAYER_HINT).weak(),
        };
        ui.add(egui::Label::new(line).truncate());
    });
    if add {
        match check_layer_image(&editor.new_layer, base) {
            Ok(image) => {
                ctx.insert(list, len, layer_table(&image));
                editor.new_layer.clear();
                editor.new_layer_error = None;
            }
            Err(e) => editor.new_layer_error = Some(e),
        }
    }
}

/// What a scene's background is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BackgroundKind {
    Package,
    Image,
    Video,
}

impl BackgroundKind {
    const ALL: [Self; 3] = [Self::Package, Self::Image, Self::Video];

    const fn label(self) -> &'static str {
        match self {
            Self::Package => "Wallpaper package",
            Self::Image => "Image",
            Self::Video => "Video",
        }
    }

    /// The key of the file in the background table.
    const fn key(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Package | Self::Image => "image",
        }
    }
}

/// The kind of a scene table's background (a table without `video` counts as an image).
fn background_kind(scene: &Value) -> BackgroundKind {
    match scene.get("background") {
        Some(Value::Table(t)) if t.contains_key("video") => BackgroundKind::Video,
        Some(Value::Table(_)) => BackgroundKind::Image,
        _ => BackgroundKind::Package,
    }
}

/// The package a scene table renders: its background package, or the fallback of its image or
/// video (empty without one).
pub(crate) fn background_package(scene: &Value) -> String {
    match scene.get("background") {
        Some(Value::String(name)) => name.trim().to_owned(),
        Some(Value::Table(t)) => t.get("fallback").and_then(Value::as_str).unwrap_or_default().trim().to_owned(),
        _ => String::new(),
    }
}

/// The background table for `kind`, keeping what the current background says: the fit, the
/// colour and the fallback of a table, and a package becomes the fallback of an image or video
/// (so switching back loses nothing). Switching to a package uses the fallback, or `default`.
fn switched_background(current: Option<&Value>, kind: BackgroundKind, default: &str) -> Value {
    let mut table = Table::new();
    match current {
        Some(Value::Table(t)) => {
            for key in ["fit", "color", "fallback"] {
                if let Some(v) = t.get(key) {
                    table.insert(key.into(), v.clone());
                }
            }
            // Image and video keep their file while switching between them.
            if let Some(file) = t.get("image").or_else(|| t.get("video")) {
                table.insert(kind.key().into(), file.clone());
            }
        }
        Some(Value::String(name)) if !name.trim().is_empty() => {
            table.insert("fallback".into(), Value::String(name.clone()));
        }
        _ => {}
    }
    match kind {
        BackgroundKind::Package => {
            let name = table.get("fallback").and_then(Value::as_str).map_or_else(|| default.to_owned(), str::to_owned);
            Value::String(name)
        }
        BackgroundKind::Image | BackgroundKind::Video => {
            table.entry(kind.key()).or_insert_with(|| Value::String(String::new()));
            Value::Table(table)
        }
    }
}

/// The file kinds the "Browse…" dialog of an image or a video offers.
const fn file_kinds(kind: BackgroundKind) -> (&'static str, &'static [&'static str]) {
    match kind {
        BackgroundKind::Video => ("Videos", tessera_config::media::VIDEO_EXTENSIONS),
        BackgroundKind::Package | BackgroundKind::Image => ("Images", tessera_config::media::IMAGE_EXTENSIONS),
    }
}

/// Takes the answer of an open file dialog.
fn take_picked_file(ui: &Ui, ctx: &mut Ctx<'_>, editor: &mut SceneEditor) {
    let Some((key, rx)) = editor.picking.as_ref() else { return };
    match rx.try_recv() {
        Ok(Ok(Some(path))) => {
            ctx.set(key, Value::String(path.display().to_string()));
            editor.picking = None;
        }
        Ok(Ok(None)) => editor.picking = None,
        Ok(Err(e)) => {
            ctx.error(e);
            editor.picking = None;
        }
        // The dialog is still open: look again in a moment.
        Err(TryRecvError::Empty) => ui.ctx().request_repaint_after(Duration::from_millis(150)),
        Err(TryRecvError::Disconnected) => editor.picking = None,
    }
}

/// The area a background fills in screen pixels, for the preview (see [`preview_area_of`]).
fn preview_area(ctx: &Ctx<'_>) -> [f64; 2] {
    let monitors: Vec<(usize, tessera_core::Rect)> = ctx
        .live
        .snapshot
        .as_ref()
        .map(|s| s.monitors.iter().map(|m| (m.index, m.rect)).filter(|(_, r)| r.width > 0 && r.height > 0).collect())
        .unwrap_or_default();
    let mut wallpaper = WallpaperConfig::default();
    if let Some(span) = ctx.value(&KeyPath::parse("wallpaper.span")).and_then(|v| v.try_into().ok()) {
        wallpaper.span = span;
    }
    // Only the entries that can be read; the others are reported by the configuration check.
    wallpaper.monitors = match ctx.value(&KeyPath::parse("wallpaper.monitors")) {
        Some(Value::Array(entries)) => entries.into_iter().filter_map(|e| e.try_into().ok()).collect(),
        _ => Vec::new(),
    };
    preview_area_of(&wallpaper, &monitors)
}

/// The area a background fills, for the preview: the desktop canvas, like the renderer builds
/// it from `[wallpaper] span` and the `span` of the `[[wallpaper.monitors]]` entries, when any
/// monitor takes part in it; otherwise the first monitor (1920 × 1080 without Tessera).
fn preview_area_of(wallpaper: &WallpaperConfig, monitors: &[(usize, tessera_core::Rect)]) -> [f64; 2] {
    let canvas = wallpaper.desktop_canvas(monitors.iter().copied()).rect;
    let rect = if canvas.is_empty() { monitors.first().map(|(_, r)| *r).unwrap_or_default() } else { canvas };
    if rect.width > 0 && rect.height > 0 { [f64::from(rect.width), f64::from(rect.height)] } else { [1920.0, 1080.0] }
}

/// The background of a scene: a package, or an image or video with its file ("Browse…"), how it
/// fills the screen, its colour and a fallback package.
fn background_editor(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    editor: &mut SceneEditor,
    path: &KeyPath,
    scene: &Value,
    packages: &[Package],
) {
    let bg = path.key("background");
    let kind = background_kind(scene);
    let current = scene.get("background").cloned();
    widgets::grid(ui, (path, "scene-background"), |ui| {
        widgets::row(
            ui,
            ctx,
            &bg,
            "Background",
            Some(
                "What is drawn behind the layers: a wallpaper package, or an image or a video (shown at the monitor's \
                 resolution; with span = \"desktop\" across all monitors).",
            ),
            |ui, ctx| {
                let mut chosen = kind;
                widgets::combo((&bg, "kind")).selected_text(kind.label()).width(150.0).show_ui(ui, |ui| {
                    for k in BackgroundKind::ALL {
                        ui.selectable_value(&mut chosen, k, k.label());
                    }
                });
                if chosen != kind {
                    let default =
                        ctx.value(&KeyPath::parse("wallpaper.default")).and_then(|v| v.as_str().map(str::to_owned));
                    let default =
                        default.filter(|d| packages.iter().any(|p| p.name == *d)).unwrap_or_else(|| "aurora".into());
                    ctx.set(&bg, switched_background(current.as_ref(), chosen, &default));
                }
                if kind == BackgroundKind::Package {
                    package_combo(ui, ctx, &bg, packages, &[]);
                }
            },
        );
        if kind == BackgroundKind::Package {
            return;
        }
        let table = current.as_ref().and_then(Value::as_table);
        let file = bg.key(kind.key());
        let (label, extensions) = file_kinds(kind);
        let help = match kind {
            BackgroundKind::Video => {
                "A video Windows can play (MP4 with H.264 everywhere; HEVC, VP9 or AV1 with their codec extensions). \
                 It loops without sound and pauses with the wallpaper. Relative paths are relative to the folder of \
                 tessera.toml."
            }
            _ => {
                "PNG, JPEG, BMP, GIF, TIFF or ICO; WebP, HEIF and AVIF with their codec extensions. Relative paths are \
                 relative to the folder of tessera.toml."
            }
        };
        widgets::row(ui, ctx, &file, "File", Some(help), |ui, ctx| {
            let text = table.and_then(|t| t.get(kind.key())).and_then(Value::as_str).unwrap_or_default();
            widgets::edit_string(ui, ctx, &file, text, "C:\\Users\\me\\Pictures\\lake.jpg");
            let open = editor.picking.is_some();
            if ui.add_enabled(!open, egui::Button::new("Browse…")).clicked() {
                let title = format!("Choose the {} of the scene", label.trim_end_matches('s').to_lowercase());
                editor.picking = Some((file.clone(), crate::platform::pick_file(&title, label, extensions)));
            }
        });
        let fit = bg.key("fit");
        widgets::row(
            ui,
            ctx,
            &fit,
            "Fit",
            Some("How the picture fills the screen (with span = \"desktop\": all monitors)."),
            |ui, ctx| {
                let current = table.and_then(|t| t.get("fit")).and_then(Value::as_str).unwrap_or("cover").to_owned();
                let options: Vec<(String, Option<String>)> =
                    MediaFit::ALL.iter().map(|(_, name, doc)| ((*name).to_owned(), Some((*doc).to_owned()))).collect();
                widgets::edit_enum(ui, ctx, &fit, &current, &options);
            },
        );
        let color = bg.key("color");
        widgets::row(
            ui,
            ctx,
            &color,
            "Colour",
            Some(
                "Around the picture (contain, center), behind transparent images, and while the picture cannot be shown.",
            ),
            |ui, ctx| {
                let current = table.and_then(|t| t.get("color")).cloned().unwrap_or(Value::String("#000000".into()));
                widgets::edit_color(ui, ctx, &color, Some(&current));
            },
        );
        let fallback = bg.key("fallback");
        widgets::row(
            ui,
            ctx,
            &fallback,
            "Fallback",
            Some("A wallpaper package shown instead while the file is missing or cannot be decoded."),
            |ui, ctx| {
                super::fx::package_combo_with(ui, ctx, &fallback, packages, &[], Some("none: the colour"));
            },
        );
    });
}

/// The description of the subpage "Scenes" of the Wallpaper page.
pub(crate) const DESCRIPTION: &str = "A scene is a background with images on top that move with the mouse \
     (parallax). Use its name like a wallpaper name: as the default, per monitor or in schedules.";

/// The scene editor (the subpage "Scenes" of the Wallpaper page).
pub(crate) fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>, packages: &[Package]) {
    let mut editor = std::mem::take(&mut ctx.state.scene);
    editor_body(ui, ctx, &mut editor, packages);
    ctx.state.scene = editor;
}

#[allow(clippy::too_many_lines)]
fn editor_body(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut SceneEditor, packages: &[Package]) {
    let wp = KeyPath::parse("wallpaper");
    let scenes_path = wp.key("scenes");
    // A jump (search, problems) into a scene selects it.
    if let Some(name) = ctx
        .state
        .highlight
        .as_ref()
        .filter(|h| h.starts_with(&scenes_path))
        .and_then(|h| h.without_indices().get(2).map(|n| (*n).to_owned()))
    {
        editor.selected = Some(name);
    }
    let names: Vec<String> =
        ctx.value(&scenes_path).and_then(|v| v.as_table().map(|t| t.keys().cloned().collect())).unwrap_or_default();
    if editor.selected.as_ref().is_none_or(|s| !names.contains(s)) {
        editor.selected = names.first().cloned();
    }
    let locked = ctx.locked(&scenes_path);

    super::kit::section_title(ui, Some((ctx, &scenes_path)), "Scene", None);
    super::kit::card(ui, |ui| scene_row(ui, ctx, editor, &names, packages));
    let Some(name) = editor.selected.clone() else {
        return;
    };
    let path = scenes_path.key(name.clone());
    let Some(scene) = ctx.value(&path) else { return };

    take_picked_file(ui, ctx, editor);
    // The package that is rendered: the background, or the fallback of an image or video.
    let background = background_package(&scene);
    let package = packages.iter().find(|p| p.name == background);
    let area = preview_area(ctx);
    let base = config_dir(ctx);
    ui.add_space(theme::GAP_L);
    preview(ui, editor, &scene, package, ((area[0] / area[1]) as f32, area), &base);
    let layers = layers_of(&scene);
    if !locked {
        take_dropped_files(ui, ctx, &path, layers.len(), &base);
    }

    ui.add_enabled_ui(!locked, |ui| {
        super::kit::section(ui, "Background", None, |ui| {
            background_editor(ui, ctx, editor, &path, &scene, packages);
            let title = if background.is_empty() {
                "Background parameters (an image or video has none)".to_owned()
            } else {
                format!("Background parameters ({background})")
            };
            widgets::accordion(ui, title, (&path, "params")).show(ui, |ui| {
                params(ui, ctx, &path.key("params"), package);
            });
        });

        let parallax = parallax_of(&scene);
        let pp = path.key("parallax");
        super::kit::section(ui, "Parallax", None, |ui| {
        widgets::grid(ui, "scene-parallax", |ui| {
            let p = pp.key("strength");
            widgets::row(ui, ctx, &p, "Strength", Some("How far a layer at depth 1 moves at most, in percent of the screen size."), |ui, ctx| {
                let before = parallax.strength * 100.0;
                let mut pct = before;
                let slider = egui::Slider::new(&mut pct, 0.0..=parallax::MAX_STRENGTH * 100.0)
                    .clamping(egui::SliderClamping::Edits)
                    .suffix(" %")
                    .max_decimals(1);
                let resp = widgets::add_value(ui, widgets::is_unset(ctx, &p), slider);
                if resp.changed() && pct.to_bits() != before.to_bits() {
                    ctx.set(&p, rounded(pct / 100.0, 3));
                }
                if resp.drag_stopped() || resp.lost_focus() {
                    ctx.doc.end_edit();
                }
            });
            let p = pp.key("smoothing");
            widgets::row(ui, ctx, &p, "Smoothing", Some("Seconds the layers take to catch up with the mouse (about two thirds of the way); 0 follows immediately."), |ui, ctx| {
                slider(ui, ctx, &p, parallax.smoothing, 0.0..=parallax::MAX_SMOOTHING, false);
                ui.label(RichText::new("s").weak());
            });
            let p = pp.key("invert");
            widgets::row(ui, ctx, &p, "Direction", Some("Normally the layers move away from the mouse, as if you looked past them; inverted, they move towards it."), |ui, ctx| {
                checkbox(ui, ctx, &p, parallax.invert, "move towards the mouse");
            });
            widgets::row(ui, ctx, &pp.key("x"), "Follow", None, |ui, ctx| {
                ui.horizontal(|ui| {
                    checkbox(ui, ctx, &pp.key("x"), parallax.x, "horizontally");
                    checkbox(ui, ctx, &pp.key("y"), parallax.y, "vertically");
                });
            });
        });
        });

        super::kit::section(ui, "Layers", Some("Drawn over the background, the first one at the back."), |ui| {
        let list = path.key("layers");
        let len = layers.len();
        for (i, layer) in layers.iter().enumerate() {
            let p = list.index(i);
            let file = layer.image.file_name().map_or_else(|| "(no image)".into(), |f| f.to_string_lossy().into_owned());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Layer {}: {file}", i + 1)).strong());
                widgets::problem_icon(ui, ctx, &p);
                if let Some(op) = widgets::menu(ui, &widgets::element_items(i, len, "Remove layer")) {
                    widgets::apply_element_op(ctx, &list, i, op);
                }
            });
            ui.indent((&p, "layer"), |ui| layer_editor(ui, ctx, &mut editor.picking, &p, layer));
        }
        if len < MAX_SCENE_LAYERS {
            new_layer_row(ui, ctx, editor, &list, len, &base);
        } else {
            widgets::hint(ui, &format!("A scene has at most {MAX_SCENE_LAYERS} layers."));
        }
        });
    });
}

/// The first card of the scene editor: the scene shown, a new scene, whether it is the default
/// wallpaper and deleting it.
fn scene_row(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut SceneEditor, names: &[String], packages: &[Package]) {
    let wp = KeyPath::parse("wallpaper");
    let scenes_path = wp.key("scenes");
    let locked = ctx.locked(&scenes_path);
    ui.horizontal(|ui| {
        ui.label("Scene");
        let shown = editor.selected.clone().unwrap_or_else(|| "(none yet)".into());
        widgets::combo("scene-select").selected_text(shown).width(180.0).show_ui(ui, |ui| {
            for name in names {
                if ui.selectable_label(editor.selected.as_ref() == Some(name), name).clicked() {
                    editor.selected = Some(name.clone());
                }
            }
        });
        ui.add_enabled_ui(!locked, |ui| {
            ui.separator();
            ui.add(widgets::field(&mut editor.new_name).hint_text("new-scene").desired_width(120.0));
            let name = editor.new_name.trim().to_owned();
            let ok = valid_name(&name) && !names.contains(&name);
            let resp = icons::button(ui, ok, Symbol::Plus, format!("{} scene", s::ADD), false);
            let resp = if valid_name(&name) || name.is_empty() {
                resp
            } else {
                resp.on_disabled_hover_text("1-64 characters from a-z, 0-9, _ and -")
            };
            if resp.clicked() {
                let mut t = Table::new();
                let default = ctx.value(&wp.key("default")).and_then(|v| v.as_str().map(str::to_owned));
                let background =
                    default.filter(|d| packages.iter().any(|p| p.name == *d)).unwrap_or_else(|| "aurora".into());
                t.insert("background".into(), Value::String(background));
                ctx.set(&scenes_path.key(name.clone()), Value::Table(t));
                editor.selected = Some(name);
                editor.new_name.clear();
            }
        });
    });
    let Some(name) = editor.selected.clone() else {
        widgets::hint(ui, "Type a name and add a scene to start.");
        return;
    };
    let path = scenes_path.key(name.clone());

    // Is it shown?
    ui.horizontal(|ui| {
        let default = ctx.value(&wp.key("default")).and_then(|v| v.as_str().map(str::to_owned));
        let enabled = ctx.value(&wp.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(false);
        if default.as_deref() == Some(name.as_str()) && enabled {
            let text = RichText::new("This scene is the default wallpaper").color(widgets::ok());
            icons::label(ui, Symbol::CircleCheck, widgets::ok(), text);
        } else if ui
            .add_enabled(!ctx.locked(&wp.key("default")), egui::Button::new("Use as the default wallpaper"))
            .on_hover_text("Sets [wallpaper] default to this scene and enables wallpapers. Save to apply.")
            .clicked()
        {
            ctx.set(&wp.key("default"), Value::String(name.clone()));
            if !enabled {
                ctx.set(&wp.key("enabled"), Value::Boolean(true));
            }
        }
        ui.add_enabled_ui(!locked, |ui| {
            if ui.button("Delete scene").clicked() {
                ctx.reset(&path);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ui::test_support::{doc, render, shows};
    use crate::ui::widgets::{Live, UiState};

    /// C6/C12: the sliders cover the whole range of their value and no slider or number field
    /// clamps a value by showing it: a size of 5 (allowed, beyond the old slider end of 3), and
    /// values outside the ranges stay as they are.
    #[test]
    fn scene_values_are_kept_by_showing_them() {
        let text = "[wallpaper.scenes.lake]\nbackground = \"aurora\"\nparallax = { strength = 0.6, smoothing = 4.0 }\n\
                    [[wallpaper.scenes.lake.layers]]\nimage = \"a.png\"\nscale = 5.0\noffset = [3.0, -2.0]\ndepth = 7.0\n\
                    [[wallpaper.scenes.lake.layers]]\nimage = \"b.png\"\nscale = 20.0\nopacity = 2.0\n";
        let mut d = doc(text);
        let mut state = UiState::default();
        let texts = render(&mut d, &mut state, &Live::default(), |ui, ctx| editor(ui, ctx, &[]));
        assert!(shows(&texts, "Size") && shows(&texts, "Position"), "{texts:?}");
        assert!(!d.is_dirty(), "the values stay as they are");
        let scale = KeyPath::parse("wallpaper.scenes.lake.layers[0].scale");
        assert_eq!(d.user_value(&scale).and_then(value::as_f64), Some(5.0));
    }

    /// C11: a layer image has Browse…; the chosen file becomes the image of that layer.
    #[test]
    fn a_layer_image_can_be_chosen() {
        let mut d =
            doc("[wallpaper.scenes.lake]\nbackground = \"aurora\"\n[[wallpaper.scenes.lake.layers]]\nimage = \"\"\n");
        let image = KeyPath::parse("wallpaper.scenes.lake.layers[0].image");
        let mut state = UiState::default();
        let texts = render(&mut d, &mut state, &Live::default(), |ui, ctx| editor(ui, ctx, &[]));
        assert_eq!(texts.iter().filter(|t| *t == "Browse…").count(), 1, "the layer's image: {texts:?}");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(Some(PathBuf::from("C:\\pictures\\hills.png")))).unwrap();
        state.scene.picking = Some((image.clone(), rx));
        render(&mut d, &mut state, &Live::default(), |ui, ctx| editor(ui, ctx, &[]));
        assert_eq!(d.user_value(&image).and_then(Value::as_str), Some("C:\\pictures\\hills.png"));
        assert!(state.scene.picking.is_none());
    }

    #[test]
    fn scene_tables_are_read_with_defaults() {
        let scene: Value = toml::from_str::<Table>(
            "background = \"aurora\"\nparallax = { strength = 0.1, x = false }\n\
             [[layers]]\nimage = \"a.png\"\ndepth = -1\noffset = [0.25, -0.5]\n[[layers]]\nopacity = \"bad\"\n",
        )
        .map(Value::Table)
        .unwrap();
        let p = parallax_of(&scene);
        assert_eq!((p.strength, p.x, p.y, p.invert, p.smoothing), (0.1, false, true, false, 0.3));
        let layers = layers_of(&scene);
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].image, PathBuf::from("a.png"));
        assert_eq!((layers[0].depth, layers[0].offset), (-1.0, [0.25, -0.5]));
        assert_eq!(layers[1].opacity, 1.0, "unusable values fall back to the default");
        assert!(layers[1].image.as_os_str().is_empty());
        assert!(valid_name("lake-2") && !valid_name("Lake") && !valid_name("-x") && !valid_name(""));
        assert_eq!(rounded(0.52, 2), Value::Float(0.52));
        assert_eq!(rounded(0.051_234, 3), Value::Float(0.051));
    }

    /// Switching the kind of a background keeps what can be kept: a package becomes the
    /// fallback of an image or video and comes back from it; image and video swap their file.
    #[test]
    fn backgrounds_switch_between_package_image_and_video() {
        let scene = |s: &str| toml::from_str::<Table>(s).map(Value::Table).unwrap();
        let package = scene("background = \"plasma\"");
        assert_eq!(
            (background_kind(&package), background_package(&package)),
            (BackgroundKind::Package, "plasma".into())
        );
        let image = switched_background(package.get("background"), BackgroundKind::Image, "aurora");
        assert_eq!(image, scene("image = \"\"\nfallback = \"plasma\""));
        let picked =
            scene("background = { image = \"a.png\", fit = \"tile\", color = \"#123456\", fallback = \"plasma\" }");
        assert_eq!(background_kind(&picked), BackgroundKind::Image);
        let video = switched_background(picked.get("background"), BackgroundKind::Video, "aurora");
        assert_eq!(video, scene("video = \"a.png\"\nfit = \"tile\"\ncolor = \"#123456\"\nfallback = \"plasma\""));
        let back = switched_background(picked.get("background"), BackgroundKind::Package, "aurora");
        assert_eq!(back, Value::String("plasma".into()), "the fallback becomes the package again");
        let plain = scene("background = { video = \"v.mp4\" }");
        assert_eq!(background_kind(&plain), BackgroundKind::Video);
        assert_eq!(background_package(&plain), "", "an image or video without fallback renders no package");
        assert_eq!(
            switched_background(plain.get("background"), BackgroundKind::Package, "aurora"),
            Value::String("aurora".into())
        );
        // The preview reads the file, the fit (with its aliases) and the colour.
        let base = Path::new("C:\\cfg");
        let m = media_of(
            &scene("background = { image = \"p\\\\lake.jpg\", fit = \"fill\", color = \"#ff0000\" }"),
            base,
            [1920.0, 1080.0],
        )
        .unwrap();
        assert_eq!((m.kind, m.fit, m.color), (MediaKind::Image, MediaFit::Cover, Color32::from_rgb(255, 0, 0)));
        assert_eq!(m.path, base.join("p\\lake.jpg"));
        assert!(
            media_of(&package, base, [1.0, 1.0]).is_none()
                && media_of(&scene("background = { fit = \"tile\" }"), base, [1.0, 1.0]).is_none()
        );
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tessera-settings-scene-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A PNG of `w` × `h` pixels.
    fn png(path: &Path, w: u32, h: u32) {
        image::RgbaImage::from_pixel(w, h, image::Rgba([200, 100, 50, 128])).save(path).unwrap();
    }

    /// The "New layer" row (and a dropped file) adds only an existing PNG or JPEG file; the
    /// reasons are in words (no "Is a directory (os error 21)").
    #[test]
    fn new_layers_need_an_existing_image_file() {
        let dir = tmpdir("check");
        png(&dir.join("hills.png"), 4, 4);
        std::fs::create_dir_all(dir.join("folder.png")).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let check = |text: &str| check_layer_image(text, &dir);
        assert_eq!(check("hills.png"), Ok("hills.png".to_owned()), "relative to the folder of tessera.toml");
        let full = dir.join("hills.png").display().to_string();
        assert_eq!(check(&format!("  \"{full}\" ")), Ok(full.clone()), "quotes of a copied path are removed");
        assert_eq!(check(""), Err(s::NEW_LAYER_HINT.to_owned()));
        assert_eq!(check("   "), Err(s::NEW_LAYER_HINT.to_owned()));
        assert!(check("notes.txt").unwrap_err().contains("not a PNG or JPEG"));
        assert!(check("missing.jpg").unwrap_err().ends_with("does not exist"));
        assert!(check("folder.png").unwrap_err().ends_with("is a folder, not an image file"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The preview decodes on a background thread ("loading…" until then), scales large images
    /// down and keeps their original size for the placement.
    #[test]
    fn preview_images_are_decoded_in_the_background_and_scaled_down() {
        let dir = tmpdir("decode");
        let big = dir.join("big.png");
        png(&big, 2048, 512);
        let decoded = decode_preview(&big).unwrap();
        assert_eq!(decoded.size, [2048.0, 512.0]);
        assert_eq!(decoded.image.size, [1024, 256]);
        let small = dir.join("small.png");
        png(&small, 10, 20);
        assert_eq!(decode_preview(&small).unwrap().image.size, [10, 20]);
        assert!(decode_preview(&dir).err().unwrap().ends_with("is a folder, not an image file"));
        assert!(decode_preview(&dir.join("gone.png")).err().unwrap().ends_with("does not exist"));
        std::fs::write(dir.join("broken.png"), "not an image").unwrap();
        assert!(decode_preview(&dir.join("broken.png")).is_err());

        let ctx = egui::Context::default();
        let mut editor = SceneEditor::default();
        assert!(matches!(editor.image(&ctx, &big), Preview::Loading(_)), "the UI thread does not decode");
        let start = Instant::now();
        loop {
            match editor.image(&ctx, &big) {
                Preview::Ready(image) => {
                    assert_eq!(image.size, [2048.0, 512.0]);
                    break;
                }
                Preview::Failed(e) => panic!("{e}"),
                Preview::Loading(_) => {
                    assert!(start.elapsed() < Duration::from_secs(20), "decoding takes too long");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The preview shows the area the renderer fills: the canvas of the monitors that take part
    /// in it, also when only `[[wallpaper.monitors]]` entries build it or one keeps its own.
    #[test]
    fn preview_area_follows_the_canvas_of_the_renderer() {
        use tessera_core::Rect as R;
        let monitors =
            [(0, R::new(0, 0, 1920, 1080)), (1, R::new(1920, 0, 2560, 1440)), (2, R::new(-1080, 0, 1080, 1920))];
        let wallpaper = |text: &str| toml::from_str::<WallpaperConfig>(text).unwrap();
        assert_eq!(preview_area_of(&wallpaper(""), &monitors), [1920.0, 1080.0], "first monitor");
        assert_eq!(preview_area_of(&wallpaper("span = true"), &monitors), [1920.0, 1080.0], "not the canvas");
        assert_eq!(preview_area_of(&wallpaper("span = \"desktop\""), &monitors), [5560.0, 1920.0]);
        let own = "span = \"desktop\"\n[[monitors]]\nmonitor = 2\nspan = \"monitor\"\n";
        assert_eq!(preview_area_of(&wallpaper(own), &monitors), [4480.0, 1440.0], "monitor 2 keeps its own");
        let entries = "[[monitors]]\nmonitor = 0\nspan = \"desktop\"\n[[monitors]]\nmonitor = 2\nspan = \"desktop\"\n";
        assert_eq!(preview_area_of(&wallpaper(entries), &monitors), [3000.0, 1920.0], "only per monitor entries");
        assert_eq!(preview_area_of(&wallpaper("span = \"desktop\""), &[]), [1920.0, 1080.0], "without Tessera");
    }
}
