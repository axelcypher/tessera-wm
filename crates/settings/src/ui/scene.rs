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
use tessera_config::fx::{MAX_SCENE_LAYERS, Parallax, WallpaperLayer};
use tessera_config::parallax::{self, Smoothed};
use toml::{Table, Value};

use crate::keypath::KeyPath;
use crate::packages::{Package, ParamType};
use crate::strings as s;
use crate::value;

use super::fx::{package_combo, params};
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

/// The live preview: a stand-in for the background with the layers, which follow the pointer
/// while it is over the preview (and return to the centre when it leaves).
fn preview(ui: &mut Ui, editor: &mut SceneEditor, scene: &Value, package: Option<&Package>, aspect: f32, base: &Path) {
    let width = ui.available_width().clamp(160.0, PREVIEW_WIDTH);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, width / aspect), Sense::hover());
    let painter = ui.painter_at(rect);
    let (top, bottom) = background_colors(package, scene);
    let mut mesh = Mesh::default();
    for (pos, color) in
        [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)]
    {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
    // A grid on the background makes the motion of the layers against it visible.
    let grid = Stroke::new(1.0_f32, Color32::from_white_alpha(18));
    for i in 1..8 {
        let x = rect.left() + rect.width() * i as f32 / 8.0;
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], grid);
        let y = rect.top() + rect.height() * i as f32 / 8.0;
        painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], grid);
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
    let mut problems = Vec::new();
    // What is not drawn yet, shown in the corner of the preview.
    let mut pending = Vec::new();
    // Textures of images no longer used are released.
    let used: Vec<PathBuf> = layers.iter().map(|l| l.resolve_image(base)).collect();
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
    let caption = if response.hovered() {
        "Move the mouse over the preview: the layers follow it like on the desktop."
    } else {
        "Point at the preview to try the parallax. The background is a stand-in in its colours."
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
        ui.label(RichText::new(format!("⚠ {problem}")).color(widgets::WARNING));
    }
}

/// A slider value as written to the file: rounded to `decimals` (no `0.5199999809265137` from
/// the `f32` the slider works with).
fn rounded(v: f32, decimals: i32) -> Value {
    let k = 10f64.powi(decimals);
    Value::Float((f64::from(v) * k).round() / k)
}

/// A slider that stores its value at `path` (one undo step per drag).
fn slider(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: f32, range: std::ops::RangeInclusive<f32>) {
    let mut v = current;
    let resp = ui.add(egui::Slider::new(&mut v, range).max_decimals(2));
    if resp.changed() {
        ctx.set(path, rounded(v, 2));
    }
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

fn checkbox(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: bool, text: &str) {
    let mut v = current;
    if ui.checkbox(&mut v, text).changed() {
        ctx.set(path, Value::Boolean(v));
    }
}

fn layer_table(image: &str) -> Value {
    let mut t = Table::new();
    t.insert("image".into(), Value::String(image.to_owned()));
    Value::Table(t)
}

/// The editor of one layer.
fn layer_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, layer: &WallpaperLayer) {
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
                slider(ui, ctx, &p, layer.depth, parallax::DEPTH_RANGE.0..=parallax::DEPTH_RANGE.1);
            },
        );
        let p = path.key("opacity");
        widgets::row(ui, ctx, &p, "Opacity", None, |ui, ctx| slider(ui, ctx, &p, layer.opacity, 0.0..=1.0));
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
                slider(ui, ctx, &p, layer.scale, parallax::SCALE_RANGE.0..=3.0);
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
                ui.horizontal(|ui| {
                    for (v, axis) in offset.iter_mut().zip(["x", "y"]) {
                        let resp = ui.add(
                            egui::DragValue::new(v)
                                .range(-1.0..=1.0)
                                .speed(0.005)
                                .max_decimals(3)
                                .prefix(format!("{axis} ")),
                        );
                        changed |= resp.changed();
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
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(s::NEW_LAYER);
            let field = egui::TextEdit::singleline(&mut editor.new_layer)
                .hint_text(s::NEW_LAYER_PLACEHOLDER)
                .desired_width(360.0);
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
            Some(e) => RichText::new(e).color(widgets::ERROR),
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

/// The scene editor (a tab of the wallpaper page).
pub(crate) fn editor(ui: &mut Ui, ctx: &mut Ctx<'_>, packages: &[Package]) {
    let mut editor = std::mem::take(&mut ctx.state.scene);
    editor_body(ui, ctx, &mut editor, packages);
    ctx.state.scene = editor;
}

#[allow(clippy::too_many_lines)]
fn editor_body(ui: &mut Ui, ctx: &mut Ctx<'_>, editor: &mut SceneEditor, packages: &[Package]) {
    let wp = KeyPath::parse("wallpaper");
    let scenes_path = wp.key("scenes");
    widgets::hint(
        ui,
        "A scene is a background with images on top that move with the mouse (parallax). Use its name \
         like a wallpaper name: as the default, per monitor or in schedules.",
    );
    let names: Vec<String> =
        ctx.value(&scenes_path).and_then(|v| v.as_table().map(|t| t.keys().cloned().collect())).unwrap_or_default();
    if editor.selected.as_ref().is_none_or(|s| !names.contains(s)) {
        editor.selected = names.first().cloned();
    }
    let locked = ctx.locked(&scenes_path);

    ui.horizontal(|ui| {
        ui.label("Scene");
        let shown = editor.selected.clone().unwrap_or_else(|| "(none yet)".into());
        egui::ComboBox::from_id_salt("scene-select").selected_text(shown).width(180.0).show_ui(ui, |ui| {
            for name in &names {
                if ui.selectable_label(editor.selected.as_ref() == Some(name), name).clicked() {
                    editor.selected = Some(name.clone());
                }
            }
        });
        ui.add_enabled_ui(!locked, |ui| {
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut editor.new_name).hint_text("new-scene").desired_width(120.0));
            let name = editor.new_name.trim().to_owned();
            let ok = valid_name(&name) && !names.contains(&name);
            let resp = ui.add_enabled(ok, egui::Button::new(format!("{} scene", s::ADD)));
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
    let Some(scene) = ctx.value(&path) else { return };

    // Is it shown?
    ui.horizontal(|ui| {
        let default = ctx.value(&wp.key("default")).and_then(|v| v.as_str().map(str::to_owned));
        let enabled = ctx.value(&wp.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(false);
        if default.as_deref() == Some(name.as_str()) && enabled {
            ui.label(RichText::new("✔ This scene is the default wallpaper").color(widgets::OK));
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

    let background = scene.get("background").and_then(Value::as_str).unwrap_or_default().to_owned();
    let package = packages.iter().find(|p| p.name == background);
    let aspect = ctx
        .live
        .snapshot
        .as_ref()
        .and_then(|s| s.monitors.first())
        .filter(|m| m.rect.width > 0 && m.rect.height > 0)
        .map_or(16.0 / 9.0, |m| m.rect.width as f32 / m.rect.height as f32);
    let base = config_dir(ctx);
    ui.add_space(4.0);
    preview(ui, editor, &scene, package, aspect, &base);
    let layers = layers_of(&scene);
    if !locked {
        take_dropped_files(ui, ctx, &path, layers.len(), &base);
    }

    ui.add_enabled_ui(!locked, |ui| {
        ui.add_space(6.0);
        widgets::grid(ui, "scene-background", |ui| {
            let p = path.key("background");
            widgets::row(ui, ctx, &p, "Background", Some("The wallpaper package drawn behind the layers."), |ui, ctx| {
                package_combo(ui, ctx, &p, packages, &[]);
            });
        });
        egui::CollapsingHeader::new(format!("Background parameters ({background})")).id_salt((&path, "params")).show(
            ui,
            |ui| params(ui, ctx, &path.key("params"), package),
        );

        ui.add_space(4.0);
        ui.label(RichText::new("Parallax").strong());
        let parallax = parallax_of(&scene);
        let pp = path.key("parallax");
        widgets::grid(ui, "scene-parallax", |ui| {
            let p = pp.key("strength");
            widgets::row(ui, ctx, &p, "Strength", Some("How far a layer at depth 1 moves at most, in percent of the screen size."), |ui, ctx| {
                let mut pct = parallax.strength * 100.0;
                let resp = ui.add(egui::Slider::new(&mut pct, 0.0..=parallax::MAX_STRENGTH * 100.0).suffix(" %").max_decimals(1));
                if resp.changed() {
                    ctx.set(&p, rounded(pct / 100.0, 3));
                }
                if resp.drag_stopped() || resp.lost_focus() {
                    ctx.doc.end_edit();
                }
            });
            let p = pp.key("smoothing");
            widgets::row(ui, ctx, &p, "Smoothing", Some("Seconds the layers take to catch up with the mouse (about two thirds of the way); 0 follows immediately."), |ui, ctx| {
                slider(ui, ctx, &p, parallax.smoothing, 0.0..=2.0);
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

        ui.add_space(4.0);
        ui.label(RichText::new("Layers").strong()).on_hover_text("Drawn over the background, the first one at the back.");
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
            ui.indent((&p, "layer"), |ui| layer_editor(ui, ctx, &p, layer));
        }
        if len < MAX_SCENE_LAYERS {
            new_layer_row(ui, ctx, editor, &list, len, &base);
        } else {
            widgets::hint(ui, &format!("A scene has at most {MAX_SCENE_LAYERS} layers."));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
