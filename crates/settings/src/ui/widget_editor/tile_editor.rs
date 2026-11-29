//! The status tiles of the widgets tab (`kubernetes`, `glances`, `crontab-ui`, `backup-ui`,
//! `gatus`, `argocd`, `komodo`): the preview, laid out like on the wallpaper
//! ([`tessera_homelab::tile_layout`]) with example figures, and the settings of a tile.

use std::sync::Arc;

use chrono::Utc;
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{self, Align2, Color32, FontId, Galley, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use tessera_config::widget::{LEVEL_RANGE, REFRESH_RANGE, TILE_SCALE_RANGE, WallpaperWidget, WidgetKind};
use tessera_homelab::layout::{self, Align, ICON_BOX, Rgba, Run, Shape as TileShape, TileLayout, icon_strokes, place};
use tessera_homelab::{TileResult, sample, tile_layout};

use super::{UNIT, color_row, place_on_click, position_editor, preview_canvas, preview_caption, slider};
use crate::keypath::KeyPath;
use crate::ui::widgets::{self, Ctx};

/// The choices of `anchor`: value and label.
const ANCHOR_CHOICES: [(&str, &str); 9] = [
    ("top-left", "its top left corner"),
    ("top", "the middle of its top edge"),
    ("top-right", "its top right corner"),
    ("left", "the middle of its left edge"),
    ("center", "its centre"),
    ("right", "the middle of its right edge"),
    ("bottom-left", "its bottom left corner"),
    ("bottom", "the middle of its bottom edge"),
    ("bottom-right", "its bottom right corner"),
];

/// The choices of `language`: value and label.
const LANGUAGE_CHOICES: [(&str, &str); 3] =
    [("auto", "like Windows (German or English)"), ("de", "German"), ("en", "English")];

/// The help on secret references.
const REFERENCE_HELP: &str = "A reference, never the secret itself: vault:<mount>/<path>#<FIELD> for a field in \
     Vault (read from the Credential Manager entry <mount>/<path>/<FIELD>, which Castellan creates), credman:<name> \
     for any generic credential of the Windows Credential Manager (a name apps/<path>/<FIELD> counts as \
     vault:apps/<path>#<FIELD>, another name under apps/ is refused), or env:<NAME> for an environment variable. Left empty, the tile reads its standard \
     entry (the empty field shows its field in Vault); without Castellan, store its value under System › \
     Credentials. An empty field removes the key.";

/// The placeholder of the token of a `kubernetes` tile whose standard entry needs a name: neither
/// a name written nor a host name in its address (an IP), or a name that is no path segment.
const KUBERNETES_HINT: &str = "Default: apps/server/<name>/api-tessera#TOKEN (give the tile a name)";

/// The placeholder of a credential field without a standard entry.
const REFERENCE_HINT: &str = "vault:…, credman:… or env:…";

/// The placeholder of the empty credential field `key` of `w`: the Vault field of the standard
/// entry it reads ("Default: apps/server/argocd/api-tessera#TOKEN"; the entry's name with `/` is
/// shown only under System › Credentials), else an example of a reference.
pub(crate) fn credential_hint(w: &WallpaperWidget, key: &str) -> String {
    match tessera_config::credentials::empty_field_source(w, key) {
        Some(source) => format!("Default: {}", source.display()),
        None if w.kind == WidgetKind::Kubernetes && key == "token" => KUBERNETES_HINT.to_owned(),
        None => REFERENCE_HINT.to_owned(),
    }
}

/// An address to show as the example of a kind.
const fn example_url(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Kubernetes => "https://k3s.example.internal:6443",
        WidgetKind::Glances => "http://vm-docker-01.example.internal:61208",
        WidgetKind::CrontabUi => "https://crontab.example.internal",
        WidgetKind::BackupUi => "https://backup.example.internal",
        WidgetKind::Gatus => "https://gatus.example.internal",
        WidgetKind::ArgoCd => "https://argocd.example.internal",
        WidgetKind::Komodo => "https://komodo.example.internal",
        WidgetKind::AudioTrace | WidgetKind::Lyrics => "",
    }
}

/// The ground of the previews for light figures (the default): dark like a wallpaper.
const DARK_GROUND: Color32 = Color32::from_rgb(0x1b, 0x23, 0x3a);
/// The ground of the previews for dark figures.
const LIGHT_GROUND: Color32 = Color32::from_rgb(0xcb, 0xd5, 0xe1);

/// Whether the figures of `w` are dark (a dark `color`, for a light wallpaper): the tile has no
/// card of its own, so the previews then show it on [`LIGHT_GROUND`].
fn dark_figures(w: &WallpaperWidget) -> bool {
    let c = w.color();
    0.2126 * f32::from(c.r) + 0.7152 * f32::from(c.g) + 0.0722 * f32::from(c.b) < 128.0
}

fn color32(c: Rgba) -> Color32 {
    let [r, g, b, a] = c.0;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// The runs on one line at `k` points per pixel, cut with an ellipsis at `max_width` points
/// (`None`: whole).
fn line(painter: &Painter, runs: &[Run], k: f32, max_width: Option<f32>) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    for run in runs.iter().filter(|r| !r.text.is_empty()) {
        let format = TextFormat {
            font_id: FontId::proportional((run.size * k).max(1.0)),
            color: color32(run.color),
            valign: egui::Align::BOTTOM,
            ..TextFormat::default()
        };
        job.append(&run.text, 0.0, format);
    }
    job.wrap = TextWrapping {
        max_width: max_width.map_or(f32::INFINITY, |w| w.max(1.0)),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    painter.layout_job(job)
}

/// Draws a line of text in `area`, vertically centred, clipped to the area.
fn put(painter: &Painter, area: Rect, galley: Arc<Galley>, align: Align) {
    let size = galley.size();
    let x = match align {
        Align::Left => area.left(),
        Align::Right => area.right() - size.x,
        Align::Center => area.center().x - size.x / 2.0,
    };
    let pos = Pos2::new(x, area.center().y - size.y / 2.0);
    painter.with_clip_rect(area.expand(1.0)).galley(pos, galley, Color32::WHITE);
}

/// Draws a value and its tag as the wallpaper does ([`TileShape::Pair`]): the value whole and the
/// tag cut to fit after it, or with `cut_value` the tag whole (at most half the width) and the
/// value cut before it.
fn put_pair(painter: &Painter, area: Rect, k: f32, (value, tag): (&Run, &Run), gap: f32, cut_value: bool) {
    let (value, tag) = (std::slice::from_ref(value), std::slice::from_ref(tag));
    let has = |runs: &[Run]| runs.iter().any(|r| !r.text.is_empty());
    if cut_value {
        let mut taken = 0.0;
        if has(tag) {
            let galley = line(painter, tag, k, Some(area.width() / 2.0));
            taken = galley.size().x + gap;
            put(painter, area, galley, Align::Right);
        }
        put(painter, area, line(painter, value, k, Some(area.width() - taken)), Align::Left);
        return;
    }
    let mut taken = 0.0;
    if has(value) {
        let galley = line(painter, value, k, None);
        taken = galley.size().x + gap;
        put(painter, area, galley, Align::Left);
    }
    let room = area.width() - taken;
    if has(tag) && room >= k {
        put(painter, area, line(painter, tag, k, Some(room)), Align::Right);
    }
}

/// Paints a tile laid out in pixels at `origin`, `k` points per pixel.
fn paint_tile(painter: &Painter, origin: Pos2, k: f32, tile: &TileLayout) {
    let at = |x: f32, y: f32| origin + Vec2::new(x * k, y * k);
    let rect = |r: [f32; 4]| Rect::from_min_size(at(r[0], r[1]), Vec2::new(r[2] * k, r[3] * k));
    for shape in &tile.shapes {
        match shape {
            TileShape::Rule { rect: r, color } => {
                painter.rect_filled(rect(*r), 0.0, color32(*color));
            }
            TileShape::Bar { rect: r, fraction, track, fill } => {
                let whole = rect(*r);
                let radius = whole.height() / 2.0;
                painter.rect_filled(whole, radius, color32(*track));
                let width = whole.width() * fraction.clamp(0.0, 1.0);
                if width > 0.0 {
                    let part = Rect::from_min_size(whole.min, Vec2::new(width.max(whole.height()), whole.height()));
                    painter.rect_filled(part, radius, color32(*fill));
                }
            }
            TileShape::Icon { rect: r, icon, color, stroke } => {
                let s = Stroke::new(stroke * k, color32(*color));
                let unit = r[2].min(r[3]) / ICON_BOX;
                let p = |q: [f32; 2]| at(r[0] + q[0] * unit, r[1] + q[1] * unit);
                for line in icon_strokes(*icon) {
                    match *line {
                        layout::Stroke::Line(points) => {
                            painter.add(Shape::line(points.iter().map(|q| p(*q)).collect(), s));
                        }
                        layout::Stroke::Closed(points) => {
                            painter.add(Shape::closed_line(points.iter().map(|q| p(*q)).collect(), s));
                        }
                        layout::Stroke::Fill(points) => {
                            // egui fills only convex paths: the shape cut into triangles.
                            let mut mesh = Mesh::default();
                            for q in points {
                                mesh.colored_vertex(p(*q), color32(*color));
                            }
                            for [a, b, c] in layout::triangles(points) {
                                mesh.add_triangle(a as u32, b as u32, c as u32);
                            }
                            painter.add(Shape::mesh(mesh));
                        }
                        layout::Stroke::Circle(c, radius) => {
                            painter.circle_stroke(p(c), radius * unit * k, s);
                        }
                        layout::Stroke::Rect([x, y, w, h], radius) => {
                            let r = Rect::from_min_max(p([x, y]), p([x + w, y + h]));
                            painter.rect_stroke(r, radius * unit * k, s, egui::StrokeKind::Middle);
                        }
                    }
                }
            }
            TileShape::Text { rect: r, runs, align } => {
                let area = rect(*r);
                put(painter, area, line(painter, runs, k, Some(area.width())), *align);
            }
            TileShape::Pair { rect: r, value, tag, gap, cut_value } => {
                put_pair(painter, rect(*r), k, (value, tag), gap * k, *cut_value);
            }
        }
    }
}

/// The preview of a status tile: a stand-in monitor with the tile at its position, laid out with
/// example figures, and the tile at its real size below. A click or a drag on the monitor moves
/// the tile.
pub(super) fn tile_preview(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    widget: &WallpaperWidget,
    path: &KeyPath,
    (monitor, dpi_scale): ([f32; 2], f32),
) {
    let now = Utc::now();
    let result = sample(widget.kind, now).map(|data| TileResult { data: Ok(data), at: now, failing_since: None });
    let (rect, response, painter) = preview_canvas(ui, monitor);
    let dark = dark_figures(widget);
    // The ring and the caption.
    let ink = if dark { Color32::from_black_alpha(170) } else { Color32::from_white_alpha(170) };
    if dark {
        painter.rect_filled(rect, 0.0, LIGHT_GROUND);
    }
    let k = rect.width() / monitor[0];
    let [x, y] = widget.position();
    let anchor = Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    if widget.enabled {
        let tile = tile_layout(widget, result.as_ref(), dpi_scale, now);
        let at = place([0.0, 0.0, monitor[0], monitor[1]], widget.position(), widget.anchor.fraction(), tile.size);
        paint_tile(&painter, rect.min + Vec2::new(at[0] * k, at[1] * k), k, &tile);
    }
    painter.circle_stroke(anchor, 3.0, Stroke::new(1.0_f32, ink));
    preview_caption(
        &painter,
        rect,
        Align2::LEFT_BOTTOM,
        "Preview with example figures. Click to place the tile (the ring marks its position).",
        ink,
    );
    place_on_click(ctx, path, &response, rect);
    // The tile at its real size (at 100 % scaling, with the widget's own size).
    if widget.enabled {
        let tile = tile_layout(widget, result.as_ref(), 1.0, now);
        let k = 1.0 / ui.ctx().pixels_per_point();
        ui.add_space(6.0);
        ui.label(egui::RichText::new("At its real size:").weak());
        let (area, _) = ui.allocate_exact_size(Vec2::new(tile.size[0] * k, tile.size[1] * k), Sense::hover());
        let painter = ui.painter_at(area.expand(1.0));
        painter.rect_filled(area.expand(1.0), 0.0, if dark { LIGHT_GROUND } else { DARK_GROUND });
        paint_tile(&painter, area.min, k, &tile);
    }
}

/// A row with a secret reference (`vault:`, `credman:` or `env:`); the field shows what the file
/// holds, the empty one the standard entry it reads (`hint`).
fn secret_row(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, key: &str, label: &str, help: &str, hint: &str) {
    let p = path.key(key);
    let current = ctx.value(&p).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    widgets::row_with_help(ui, ctx, &p, label, Some(help), Some(REFERENCE_HELP), |ui, ctx| {
        edit_optional(ui, ctx, &p, &current, hint);
    });
}

/// A text field whose key is removed when it is emptied (an empty secret reference or link
/// would mean something else than "not set").
fn edit_optional(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, current: &str, hint: &str) {
    let mut v = current.to_owned();
    let unset = widgets::is_unset(ctx, p);
    let mut edit = widgets::field(&mut v).hint_text(widgets::unset_text(hint)).desired_width(260.0);
    if unset {
        edit = edit.text_color(crate::ui::theme::palette().unset);
    }
    let resp = ui.add(edit);
    if resp.changed() {
        if v.trim().is_empty() {
            ctx.reset(p);
        } else {
            ctx.set(p, toml::Value::String(v));
        }
    }
    if resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

/// The settings of a status tile: where and how it shows, and where its figures come from.
#[allow(clippy::too_many_lines)]
pub(super) fn tile_settings(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, w: &WallpaperWidget) {
    let kind = w.kind;
    crate::ui::kit::section(ui, "Tile", None, |ui| {
        widgets::grid(ui, (path, "tile"), |ui| {
            let p = path.key("position");
            widgets::row_with_help(
                ui,
                ctx,
                &p,
                "Position",
                Some("Where the tile sits; click the preview to place it."),
                Some("Fractions of the monitor: x from the left, y from the top. The tile stays inside its monitor."),
                |ui, ctx| position_editor(ui, ctx, &p, w),
            );
            let p = path.key("anchor");
            widgets::row(ui, ctx, &p, "Anchor", Some("Which point of the tile sits at the position."), |ui, ctx| {
                widgets::edit_choice(ui, ctx, &p, w.anchor.as_str(), &ANCHOR_CHOICES);
            });
            let p = path.key("scale");
            widgets::row(
                ui,
                ctx,
                &p,
                "Size",
                Some("On top of the monitor's scaling; 1 = 212 pixels wide."),
                |ui, ctx| {
                    slider(ui, ctx, &p, w.scale, TILE_SCALE_RANGE, "×");
                },
            );
            color_row(ui, ctx, path, w);
            let p = path.key("opacity");
            widgets::row(ui, ctx, &p, "Opacity", Some("Of the whole tile."), |ui, ctx| {
                slider(ui, ctx, &p, w.opacity, UNIT, "");
            });
            let p = path.key("language");
            widgets::row(ui, ctx, &p, "Language", Some("Of the labels."), |ui, ctx| {
                widgets::edit_choice(ui, ctx, &p, w.language.as_str(), &LANGUAGE_CHOICES);
            });
            if matches!(kind, WidgetKind::Kubernetes | WidgetKind::Glances | WidgetKind::BackupUi) {
                let p = path.key("warn_at");
                widgets::row(
                    ui,
                    ctx,
                    &p,
                    "Yellow from",
                    Some("Load in percent; bars and values turn yellow."),
                    |ui, ctx| {
                        slider(ui, ctx, &p, w.warn_at, LEVEL_RANGE, " %");
                    },
                );
                let p = path.key("critical_at");
                widgets::row(ui, ctx, &p, "Red from", Some("Load in percent; bars and values turn red."), |ui, ctx| {
                    slider(ui, ctx, &p, w.critical_at, LEVEL_RANGE, " %");
                });
            }
        });
    });
    let intro = "The tile asks the system every few seconds while it is visible. Credentials stay in the Windows \
                 Credential Manager; the file only names them.";
    crate::ui::kit::section(ui, "Source", Some(intro), |ui| {
        widgets::grid(ui, (path, "source"), |ui| {
            let p = path.key("url");
            widgets::row_with_help(
                ui,
                ctx,
                &p,
                "Address",
                Some("Where the system answers (http:// or https://); no credentials in it."),
                Some(
                    "A certificate must be trusted by Windows: import the authority of a self-signed one (k3s) into \"Trusted Root Certification Authorities\" of your user.",
                ),
                |ui, ctx| widgets::edit_string(ui, ctx, &p, &w.url, example_url(kind)),
            );
            let p = path.key("link");
            let never = w.link.as_deref().is_some_and(|l| l.trim().is_empty());
            let default = if never {
                "nothing"
            } else if kind.links_to_url() {
                "empty: the address"
            } else {
                "empty: nothing"
            };
            widgets::row_with_help(
                ui,
                ctx,
                &p,
                "Opens",
                Some("The page a click on the tile opens."),
                Some(
                    "Empty: the address for systems with a web interface, nothing for the others. Open nothing \
                      writes link = \"\".",
                ),
                |ui, ctx| {
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!never, |ui| {
                            edit_optional(ui, ctx, &p, w.link.as_deref().unwrap_or_default(), default);
                        });
                        let mut off = never;
                        if widgets::checkbox(ui, &mut off, "Open nothing").changed() {
                            if off {
                                ctx.set(&p, toml::Value::String(String::new()));
                            } else {
                                ctx.reset(&p);
                            }
                            ctx.doc.end_edit();
                        }
                    });
                },
            );
            let p = path.key("refresh");
            widgets::row(ui, ctx, &p, "Every", Some("Seconds between two requests."), |ui, ctx| {
                slider(ui, ctx, &p, w.refresh, REFRESH_RANGE, " s");
            });
            match kind {
                WidgetKind::Komodo => {
                    let hint = credential_hint(w, "api_key");
                    secret_row(ui, ctx, path, "api_key", "API key", "A read-only key of Komodo.", &hint);
                    let hint = credential_hint(w, "api_secret");
                    secret_row(ui, ctx, path, "api_secret", "API secret", "Its secret.", &hint);
                }
                _ => {
                    let token_help = match kind {
                        WidgetKind::Kubernetes => {
                            "The token of a service account that may read nodes and their metrics."
                        }
                        WidgetKind::ArgoCd => "The token of a read-only account of Argo CD.",
                        _ => "A bearer token, if the system wants one.",
                    };
                    secret_row(ui, ctx, path, "token", "Token", token_help, &credential_hint(w, "token"));
                    let p = path.key("username");
                    let user_hint = tessera_config::credentials::empty_field_source(w, "username")
                        .map(|s| format!("Default: {}", s.display()))
                        .unwrap_or_default();
                    widgets::row(
                        ui,
                        ctx,
                        &p,
                        "User",
                        Some("For basic authentication, with the password."),
                        |ui, ctx| {
                            widgets::edit_string(ui, ctx, &p, &w.username, &user_hint);
                        },
                    );
                    let hint = credential_hint(w, "password");
                    secret_row(ui, ctx, path, "password", "Password", "For basic authentication.", &hint);
                }
            }
            if kind == WidgetKind::Kubernetes {
                let p = path.key("longhorn");
                widgets::row(ui, ctx, &p, "Longhorn", Some("Show the free space of Longhorn."), |ui, ctx| {
                    widgets::edit_bool(ui, ctx, &p, w.longhorn);
                });
            }
            if kind == WidgetKind::Glances {
                let p = path.key("mounts");
                let current = ctx.value(&p);
                widgets::row_with_help(
                    ui,
                    ctx,
                    &p,
                    "Disks",
                    Some("Mount points in this order, e.g. [\"/\", \"/data\"]; empty: every real disk (at most 4)."),
                    None,
                    |ui, ctx| widgets::edit_inline_toml(ui, ctx, &p, current.as_ref()),
                );
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use tessera_config::widget::{TileAnchor, TileLanguage};

    use super::super::editor;
    use super::*;
    use crate::ui::test_support::{doc, render, shows};
    use crate::ui::widgets::{Ctx, Live, UiState};

    /// Light figures (the default) are previewed on a dark ground, dark ones on a light ground.
    #[test]
    fn dark_figures_get_a_light_ground() {
        let w = WallpaperWidget { kind: WidgetKind::Gatus, ..WallpaperWidget::default() };
        assert!(!dark_figures(&w), "the default text colour is light");
        let dark = tessera_core::Color::rgba(0x1e, 0x29, 0x3b, 0xff);
        assert!(dark_figures(&WallpaperWidget { color: Some(dark), ..w }));
    }

    /// The editor of a status tile shows its preview with example figures and the settings of
    /// its kind; a secret is shown as the reference the file holds.
    #[test]
    fn a_tile_is_edited_with_a_preview() {
        let mut d = doc("[[wallpaper.widgets]]\nkind = \"komodo\"\nurl = \"https://komodo.example.internal\"\n\
             api_key = \"credman:tessera/komodo-key\"\nlanguage = \"en\"\n");
        let mut state = UiState::default();
        state.widget_editor.selected = Some(0);
        let texts = render(&mut d, &mut state, &Live::default(), editor);
        for text in
            ["At its real size:", "Address", "API key", "API secret", "credman:tessera/komodo-key", "17/18", "stacks"]
        {
            assert!(shows(&texts, text), "{text}: {texts:?}");
        }
        assert!(!shows(&texts, "Token") && !shows(&texts, "Longhorn"), "{texts:?}");

        let mut d = doc("[[wallpaper.widgets]]\nkind = \"kubernetes\"\n");
        let texts = render(&mut d, &mut state, &Live::default(), editor);
        for text in ["Token", "Longhorn", "Yellow from", "Red from"] {
            assert!(shows(&texts, text), "{text}: {texts:?}");
        }
        assert!(!shows(&texts, "API key"), "{texts:?}");
    }

    /// An empty credential field shows the Vault field of the standard entry it reads; a written
    /// reference is shown as it is.
    #[test]
    fn empty_credential_fields_name_their_standard_entry() {
        let mut d = doc("[[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://argocd.example.internal\"\n\
                         [[wallpaper.widgets]]\nkind = \"backup-ui\"\nurl = \"https://backup.example.internal\"\n\
                         [[wallpaper.widgets]]\nkind = \"kubernetes\"\nurl = \"https://k3s.example.internal:6443\"\n\
                         [[wallpaper.widgets]]\nkind = \"kubernetes\"\nname = \"k3s\"\nurl = \"https://k3s.example.internal:6443\"\n\
                         token = \"vault:apps/server/k3s/api-reader#TOKEN\"\n");
        let mut state = UiState::default();
        state.widget_editor.selected = Some(0);
        let texts = render(&mut d, &mut state, &Live::default(), editor);
        assert!(shows(&texts, "Default: apps/server/argocd/api-tessera#TOKEN"), "{texts:?}");
        assert!(!shows(&texts, "Default: apps/server/argocd/api-tessera/TOKEN"), "{texts:?}");
        state.widget_editor.selected = Some(1);
        let texts = render(&mut d, &mut state, &Live::default(), editor);
        for text in [
            "Default: apps/server/backup-ui/api-tessera#USERNAME",
            "Default: apps/server/backup-ui/api-tessera#PASSWORD",
        ] {
            assert!(shows(&texts, text), "{text}: {texts:?}");
        }
        // Without a name, the name the tile shows from its host fills the standard (as Komodo or
        // Argo CD, the field reads from Vault without anything written).
        state.widget_editor.selected = Some(2);
        let texts = render(&mut d, &mut state, &Live::default(), editor);
        assert!(shows(&texts, "Default: apps/server/k3s/api-tessera#TOKEN"), "{texts:?}");
        state.widget_editor.selected = Some(3);
        let texts = render(&mut d, &mut state, &Live::default(), editor);
        assert!(shows(&texts, "vault:apps/server/k3s/api-reader#TOKEN"), "{texts:?}");
        assert!(!d.is_dirty());

        let komodo = WallpaperWidget { kind: WidgetKind::Komodo, ..WallpaperWidget::default() };
        assert_eq!(credential_hint(&komodo, "api_secret"), "Default: apps/server/komodo/api-tessera#API_SECRET");
        let glances = WallpaperWidget { kind: WidgetKind::Glances, ..WallpaperWidget::default() };
        assert_eq!(credential_hint(&glances, "token"), REFERENCE_HINT);
        // An address (IP) names no system: the field says what the standard needs.
        let k8s = WallpaperWidget {
            kind: WidgetKind::Kubernetes,
            url: "https://192.0.2.10:6443".into(),
            ..WallpaperWidget::default()
        };
        assert_eq!(credential_hint(&k8s, "token"), KUBERNETES_HINT);
        assert!(KUBERNETES_HINT.starts_with("Default: apps/server/<name>/api-tessera#TOKEN"));
        assert!(!REFERENCE_HELP.contains("cmdkey"));
    }

    /// Emptying a secret reference removes the key: `token = ""` would read as a secret written
    /// into the file. "Open nothing" writes `link = ""`.
    #[test]
    fn emptied_fields_remove_their_key() {
        let mut d = doc("[[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://gatus.example.internal\"\n\
                         token = \"credman:tessera/gatus\"\n");
        let token = KeyPath::parse("wallpaper.widgets[0].token");
        let mut state = UiState::default();
        state.widget_editor.selected = Some(0);
        let c = egui::Context::default();
        crate::ui::theme::install(&c);
        let frame =
            |c: &egui::Context, events: Vec<egui::Event>, d: &mut crate::document::Document, state: &mut UiState| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 4000.0))),
                    events,
                    ..egui::RawInput::default()
                };
                let live = Live::default();
                let out = c.run(input, |c| {
                    egui::CentralPanel::default().show(c, |ui| {
                        let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                        editor(ui, &mut ctx);
                    });
                });
                crate::ui::test_support::drawn_texts(&out).into_iter().map(|(t, _, r)| (t, r)).collect::<Vec<_>>()
            };
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = frame(&c, Vec::new(), &mut d, &mut state);
        }
        let at = |texts: &[(String, egui::Rect)], text: &str| {
            texts
                .iter()
                .find(|(t, _)| t == text)
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("{text}: {texts:?}"))
        };
        // Select the reference and delete it.
        for events in crate::ui::test_support::click(at(&texts, "credman:tessera/gatus")) {
            frame(&c, events, &mut d, &mut state);
        }
        let select_all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        let delete = egui::Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&c, vec![select_all, delete], &mut d, &mut state);
        texts = frame(&c, Vec::new(), &mut d, &mut state);
        assert_eq!(d.user_value(&token), None, "the key is removed, not set to \"\"");
        // Open nothing.
        for events in crate::ui::test_support::click(at(&texts, "Open nothing")) {
            frame(&c, events, &mut d, &mut state);
        }
        let link = d.user_value(&KeyPath::parse("wallpaper.widgets[0].link")).cloned();
        assert_eq!(link, Some(toml::Value::String(String::new())));
    }

    #[test]
    fn every_anchor_and_language_has_a_label() {
        for a in TileAnchor::ALL {
            assert!(ANCHOR_CHOICES.iter().any(|(v, _)| *v == a.as_str()), "{a:?}");
        }
        for l in TileLanguage::ALL {
            assert!(LANGUAGE_CHOICES.iter().any(|(v, _)| *v == l.as_str()), "{l:?}");
        }
        for kind in WidgetKind::TILES {
            assert!(example_url(kind).contains("example.internal"), "{kind:?}");
        }
    }
}
