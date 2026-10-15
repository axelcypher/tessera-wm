//! The scene editor of the wallpaper page: a background package with image layers that follow
//! the mouse (`[wallpaper.scenes.<name>]`), with a live preview that moves the layers with the
//! same parallax math as the renderer (`tessera_config::parallax`).

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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
/// Preview textures are scaled down to at most this many pixels per side.
const PREVIEW_TEXTURE: u32 = 1024;
/// Width of the preview in points (at most).
const PREVIEW_WIDTH: f32 = 640.0;

/// A layer image decoded for the preview.
struct PreviewImage {
    texture: egui::TextureHandle,
    /// Size of the original image in pixels (the layer placement depends on it).
    size: [f32; 2],
}

/// One version of an image file.
type ImageKey = (PathBuf, Option<SystemTime>);

/// State of the scene editor (not part of the configuration).
#[derive(Default)]
pub(crate) struct SceneEditor {
    /// The scene being edited.
    pub selected: Option<String>,
    /// Name typed for a new scene.
    pub new_name: String,
    /// The preview's smoothed parallax position.
    smoothed: Smoothed,
    /// Preview images (or why they cannot be shown).
    images: HashMap<ImageKey, Result<PreviewImage, String>>,
}

impl fmt::Debug for SceneEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SceneEditor")
            .field("selected", &self.selected)
            .field("new_name", &self.new_name)
            .field("smoothed", &self.smoothed)
            .field("images", &self.images.len())
            .finish()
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

fn load_preview(egui_ctx: &egui::Context, path: &Path) -> Result<PreviewImage, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > MAX_PREVIEW_FILE {
        return Err(format!("{} is larger than {} MiB", path.display(), MAX_PREVIEW_FILE / (1024 * 1024)));
    }
    let image = image::ImageReader::open(path)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let size = [image.width() as f32, image.height() as f32];
    let image = if image.width() > PREVIEW_TEXTURE || image.height() > PREVIEW_TEXTURE {
        image.thumbnail(PREVIEW_TEXTURE, PREVIEW_TEXTURE)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let pixels = [rgba.width() as usize, rgba.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(pixels, rgba.as_raw());
    let texture = egui_ctx.load_texture(format!("scene-layer:{}", path.display()), color, egui::TextureOptions::LINEAR);
    Ok(PreviewImage { texture, size })
}

impl SceneEditor {
    /// The preview image of `path`, decoded on first use (and again when the file changes).
    fn image(&mut self, egui_ctx: &egui::Context, path: &Path) -> Option<&Result<PreviewImage, String>> {
        if path.as_os_str().is_empty() {
            return None;
        }
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let key = (path.to_path_buf(), modified);
        if !self.images.contains_key(&key) {
            self.images.retain(|(p, _), _| p != path);
            self.images.insert(key.clone(), load_preview(egui_ctx, path));
        }
        self.images.get(&key)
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
    // Textures of images no longer used are released.
    let used: Vec<PathBuf> = layers.iter().map(|l| l.resolve_image(base)).collect();
    editor.images.retain(|(path, _), _| used.contains(path));
    for (i, layer) in layers.iter().enumerate().take(MAX_SCENE_LAYERS) {
        let path = layer.resolve_image(base);
        match editor.image(ui.ctx(), &path) {
            Some(Ok(image)) => {
                let r = parallax::layer_rect(&p, layer, image.size, size, position);
                let at = Rect::from_min_size(rect.min + Vec2::new(r[0], r[1]), Vec2::new(r[2], r[3]));
                let alpha = (parallax::opacity(layer) * 255.0).round() as u8;
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter.image(image.texture.id(), at, uv, Color32::from_white_alpha(alpha));
            }
            Some(Err(e)) => problems.push(format!("Layer {}: {e}", i + 1)),
            None => {}
        }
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

/// Adds the dropped image files as layers of the scene at `scene` (up to the layer limit).
fn take_dropped_files(ui: &Ui, ctx: &mut Ctx<'_>, scene: &KeyPath, count: usize) {
    let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
    let list = scene.key("layers");
    for (len, path) in (count..).zip(dropped) {
        if len >= MAX_SCENE_LAYERS {
            ctx.error(format!("A scene has at most {MAX_SCENE_LAYERS} layers"));
            break;
        }
        ctx.insert(&list, len, layer_table(&path.to_string_lossy()));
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
        take_dropped_files(ui, ctx, &path, layers.len());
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
            if ui.button(format!("{} layer", s::ADD)).on_hover_text("Or drop image files onto this window.").clicked() {
                ctx.insert(&list, len, layer_table(""));
            }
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
}
