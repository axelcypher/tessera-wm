//! Animated wallpapers and RGB lighting: package selection (per monitor), the parameters the
//! packages declare, and the Wallpaper page: how the wallpaper covers the monitors as its quick
//! choice, and tiles that open its subpages (the wallpaper and its parameters, the scene editor of
//! [`super::scene`], the widgets, performance and pausing, the desktop icons).

use eframe::egui::{self, RichText, Ui};
use toml::{Table, Value};

use crate::choices::Source;
use crate::keypath::KeyPath;
use crate::packages::{Package, ParamSpec, ParamType};
use crate::strings as s;
use crate::value;
use crate::worker::Job;

use super::generic;
use super::widgets::{self, Action, Ctx};

/// The subpages of the RGB pages (Lighting, Devices) of which there is only one, with the settings they show (see
/// [`super::pages::SubDef`]).
pub(crate) const RGB_SUBPAGES: &[super::pages::SubDef] = &[];

/// The subpage of the RGB pages (Lighting, Devices) that shows `path`, for subpages of list elements (`None`: the static
/// subpages decide, see [`super::pages::Page::locate`]).
pub(crate) fn rgb_locate(path: &KeyPath, doc: &crate::document::Document) -> Option<super::pages::Sub> {
    let _ = (path, doc);
    None
}

/// The title of a subpage of the RGB pages (Lighting, Devices) that shows a list element (`None`: the title of its
/// [`super::pages::SubDef`]).
pub(crate) fn rgb_sub_title(sub: &super::pages::Sub, doc: &crate::document::Document) -> Option<String> {
    let _ = (sub, doc);
    None
}

/// The id of the Wallpaper page's subpage with the desktop icons (`[desktop_icons]`).
pub(crate) const WALLPAPER_ICONS: &str = "desktop-icons";

/// The keys of `[wallpaper]` the Wallpaper page itself edits (its quick choice).
const WALLPAPER_MAIN_KEYS: [&str; 2] = ["enabled", "span"];

/// The sections of the subpage "Performance and pausing": title, explanation and keys of
/// `[wallpaper]`.
const WALLPAPER_OPTION_GROUPS: [(&str, Option<&str>, &[&str]); 5] = [
    (
        "Performance",
        Some("Fewer frames and a lower resolution cost less GPU time."),
        &["fps", "max_render_height", "render_scale"],
    ),
    (
        "Pausing",
        Some("The wallpaper stops while one of these applies."),
        &["pause_on_battery", "pause_on_fullscreen", "pause_on_lock", "pause_when_covered"],
    ),
    ("Audio", Some("The sound audio reactive wallpapers and widgets follow."), &["audio", "audio_device"]),
    ("Schedules", Some("Other wallpapers or playlists at certain times of the day."), &["schedule"]),
    ("Package folders", Some("More folders with wallpaper and effect packages."), &["directories"]),
];

/// The subpages of the Wallpaper page. Keys of `[wallpaper]` no subpage lists (newer settings) are
/// on "Performance and pausing" too (see [`wallpaper_locate`]).
pub(crate) const WALLPAPER_SUBPAGES: &[super::pages::SubDef] = &[
    super::pages::SubDef {
        id: "wallpaper",
        title: "Wallpaper and parameters",
        keys: &["wallpaper.default", "wallpaper.monitors", "wallpaper.params"],
    },
    super::pages::SubDef { id: "scenes", title: "Scenes", keys: &["wallpaper.scenes"] },
    super::pages::SubDef { id: "widgets", title: "Widgets", keys: &["wallpaper.widgets"] },
    super::pages::SubDef {
        id: "options",
        title: "Performance and pausing",
        keys: &[
            "wallpaper.fps",
            "wallpaper.max_render_height",
            "wallpaper.render_scale",
            "wallpaper.pause_on_battery",
            "wallpaper.pause_on_fullscreen",
            "wallpaper.pause_on_lock",
            "wallpaper.pause_when_covered",
            "wallpaper.audio",
            "wallpaper.audio_device",
            "wallpaper.schedule",
            "wallpaper.directories",
        ],
    },
    super::pages::SubDef { id: WALLPAPER_ICONS, title: "Desktop icons", keys: &["desktop_icons"] },
];

/// The subpage of the Wallpaper page that shows `path` when no subpage lists it: a key of
/// `[wallpaper]` newer than this page is on "Performance and pausing" (its last section shows
/// every key no other place shows); `enabled` and `span` are on the page itself.
pub(crate) fn wallpaper_locate(path: &KeyPath, doc: &crate::document::Document) -> Option<super::pages::Sub> {
    let _ = doc;
    let keys = path.without_indices();
    if keys.first().copied() != Some("wallpaper") {
        return None;
    }
    let key = keys.get(1).copied()?;
    if WALLPAPER_MAIN_KEYS.contains(&key) || super::pages::locate_in(WALLPAPER_SUBPAGES, path).is_some() {
        return None;
    }
    Some(super::pages::Sub::of("options"))
}

/// Whether the subpage with the desktop icons is shown (their status line is asked for while it
/// is, see `App::icons_tick`).
pub(crate) fn shows_desktop_icons(page: super::pages::Page, sub: Option<&super::pages::Sub>) -> bool {
    page == super::pages::Page::Wallpaper && sub.is_some_and(|s| s.id == WALLPAPER_ICONS)
}

/// The title of a subpage of the Wallpaper page that shows a list element (`None`: the title of its
/// [`super::pages::SubDef`]).
pub(crate) fn wallpaper_sub_title(sub: &super::pages::Sub, doc: &crate::document::Document) -> Option<String> {
    let _ = (sub, doc);
    None
}

/// Asks for the package lists (once per visit of the page).
fn request_packages(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    ui.horizontal(|ui| {
        let source = if ctx.live.packages.from_service {
            "Packages as reported by the running FX service."
        } else {
            "Packages found in the package folders (start Tessera with wallpapers or RGB enabled for full details)."
        };
        widgets::hint(ui, source);
        if ui.small_button(s::REFRESH).clicked() {
            let extra = directories(ctx);
            ctx.act(Action::Job(Job::Packages { extra_dirs: extra }));
        }
        if ctx.live.packages_pending {
            ui.spinner();
        }
    });
}

pub(crate) fn directories(ctx: &Ctx<'_>) -> Vec<std::path::PathBuf> {
    ctx.doc
        .effective_value(&KeyPath::parse("wallpaper.directories"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(std::path::PathBuf::from).collect())
        .unwrap_or_default()
}

/// A combo box of package names, with the `scenes` first.
pub(crate) fn package_combo(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, packages: &[Package], scenes: &[String]) {
    package_combo_with(ui, ctx, path, packages, scenes, None);
}

/// [`package_combo`] with an entry `unset` (its label) at the top that removes the value.
pub(crate) fn package_combo_with(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    packages: &[Package],
    scenes: &[String],
    unset: Option<&str>,
) {
    let current = ctx.value(path).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let shown = match unset {
        Some(label) if current.is_empty() => widgets::unset_text(label),
        // A default (e.g. the built-in wallpaper) the file does not set: in the weak colour.
        _ => widgets::value_text(current.clone(), widgets::is_unset(ctx, path)),
    };
    widgets::combo(path).selected_text(shown).width(200.0).show_ui(ui, |ui| {
        if let Some(label) = unset {
            if ui.selectable_label(current.is_empty(), widgets::unset_text(label)).clicked() && !current.is_empty() {
                ctx.reset(path);
            }
            ui.separator();
        }
        for name in scenes {
            let resp = ui.selectable_label(*name == current, format!("{name} (scene)"));
            if resp.on_hover_text("A scene: a background with layers (see Scenes)").clicked() && *name != current {
                ctx.set(path, Value::String(name.clone()));
            }
        }
        if !scenes.is_empty() {
            ui.separator();
        }
        for p in packages {
            let mut text = RichText::new(&p.name);
            if p.error.is_some() {
                text = text.color(widgets::error());
            }
            let resp = ui.selectable_label(p.name == current, text);
            let hover = p.error.clone().unwrap_or_else(|| p.description.clone());
            let resp = if hover.is_empty() { resp } else { resp.on_hover_text(hover) };
            if resp.clicked() && p.name != current {
                ctx.set(path, Value::String(p.name.clone()));
            }
        }
    });
    if !current.is_empty() && !packages.iter().any(|p| p.name == current) && !scenes.contains(&current) {
        ui.label(RichText::new("⚠ not installed").color(widgets::warning()));
    }
}

/// Editors for the parameters of a package, stored in the table at `table`.
pub(crate) fn params(ui: &mut Ui, ctx: &mut Ctx<'_>, table: &KeyPath, package: Option<&Package>) {
    let specs: Vec<ParamSpec> = package.map(|p| p.params.clone()).unwrap_or_default();
    let overrides: Vec<String> = ctx
        .doc
        .effective_value(table)
        .and_then(Value::as_table)
        .map(|t| t.keys().cloned().collect())
        .unwrap_or_default();
    if specs.is_empty() && overrides.is_empty() {
        widgets::hint(ui, "This package declares no parameters (or its manifest is not known).");
        return;
    }
    widgets::grid(ui, (table, "params"), |ui| {
        for spec in &specs {
            let p = table.key(spec.id.clone());
            let label = if spec.label.is_empty() { s::humanize(&spec.id) } else { spec.label.clone() };
            let description = (!spec.description.is_empty()).then(|| spec.description.clone());
            widgets::row(ui, ctx, &p, &label, description.as_deref(), |ui, ctx| param_editor(ui, ctx, &p, spec));
        }
        // Overrides of parameters the package does not declare (typos, other versions).
        for key in overrides.iter().filter(|k| !specs.iter().any(|s| s.id == **k)) {
            let p = table.key(key.clone());
            widgets::row(ui, ctx, &p, key, Some("Not declared by the package; it is ignored."), |ui, ctx| {
                let current = ctx.value(&p);
                widgets::edit_inline_toml(ui, ctx, &p, current.as_ref());
            });
        }
    });
}

/// The range of a numeric parameter for a slider: both ends declared, the lower one first.
fn slider_range(spec: &ParamSpec) -> Option<(f64, f64)> {
    match (spec.min, spec.max) {
        (Some(lo), Some(hi)) if lo.is_finite() && hi.is_finite() && lo < hi => Some((lo, hi)),
        _ => None,
    }
}

/// Stores a number typed or dragged into a parameter editor: only a real change is written
/// (showing a value outside the declared range leaves it as it is, the problems list reports
/// it), and a drag or a typed value is one undo step.
fn store_number(ctx: &mut Ctx<'_>, path: &KeyPath, resp: &egui::Response, changed: bool, v: Value) {
    if resp.changed() && changed {
        ctx.set(path, v);
    }
    if resp.drag_stopped() || resp.lost_focus() {
        ctx.doc.end_edit();
    }
}

fn param_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, spec: &ParamSpec) {
    let current = ctx.value(path).or_else(|| spec.default.clone());
    // The manifest's default (or nothing) while the file does not set it: in the weak colour.
    let unset = widgets::is_unset(ctx, path);
    match spec.ty {
        ParamType::Float => {
            let old = current.as_ref().and_then(value::as_f64).unwrap_or(0.0);
            let mut v = old;
            // A slider where the manifest declares the range, a number field otherwise; neither
            // clamps a value outside the range just by showing it.
            let resp = match slider_range(spec) {
                Some((lo, hi)) => {
                    let mut slider =
                        egui::Slider::new(&mut v, lo..=hi).clamping(egui::SliderClamping::Edits).max_decimals(3);
                    if let Some(step) = spec.step.filter(|s| *s > 0.0) {
                        slider = slider.step_by(step);
                    }
                    widgets::add_value(ui, unset, slider)
                }
                None => widgets::add_value(
                    ui,
                    unset,
                    egui::DragValue::new(&mut v)
                        .speed(spec.step.unwrap_or(0.01))
                        .max_decimals(3)
                        .range(spec.min.unwrap_or(f64::MIN)..=spec.max.unwrap_or(f64::MAX))
                        .clamp_existing_to_range(false),
                ),
            };
            store_number(ctx, path, &resp, v.to_bits() != old.to_bits(), Value::Float(v));
        }
        ParamType::Int => {
            let old = current.as_ref().and_then(value::as_f64).unwrap_or(0.0).round() as i64;
            let mut v = old;
            let resp = match slider_range(spec) {
                Some((lo, hi)) => {
                    let step = spec.step.filter(|s| *s >= 1.0).unwrap_or(1.0).round();
                    widgets::add_value(
                        ui,
                        unset,
                        egui::Slider::new(&mut v, lo.round() as i64..=hi.round() as i64)
                            .clamping(egui::SliderClamping::Edits)
                            .step_by(step),
                    )
                }
                None => {
                    let lo = spec.min.map_or(i64::MIN, |m| m.round() as i64);
                    let hi = spec.max.map_or(i64::MAX, |m| m.round() as i64);
                    widgets::add_value(
                        ui,
                        unset,
                        egui::DragValue::new(&mut v)
                            .speed(spec.step.unwrap_or(0.1))
                            .range(lo..=hi)
                            .clamp_existing_to_range(false),
                    )
                }
            };
            store_number(ctx, path, &resp, v != old, Value::Integer(v));
        }
        ParamType::Bool => {
            let mut b = current.as_ref().and_then(Value::as_bool).unwrap_or(false);
            if widgets::checkbox(ui, &mut b, "").changed() {
                ctx.set(path, Value::Boolean(b));
            }
        }
        ParamType::Color if current.as_ref().is_none_or(Value::is_str) => {
            widgets::edit_color(ui, ctx, path, current.as_ref());
        }
        ParamType::Color | ParamType::Vector(_) => {
            let n = match spec.ty {
                ParamType::Vector(n) => n,
                _ => current.as_ref().and_then(Value::as_array).map_or(4, Vec::len),
            };
            let mut values: Vec<f64> = current
                .as_ref()
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(value::as_f64).collect())
                .unwrap_or_default();
            values.resize(n, 0.0);
            let mut changed = false;
            ui.horizontal(|ui| {
                for v in &mut values {
                    let drag = egui::DragValue::new(v).speed(spec.step.unwrap_or(0.01)).max_decimals(3);
                    changed |= widgets::add_value(ui, unset, drag).changed();
                }
            });
            if changed {
                ctx.set(path, Value::Array(values.into_iter().map(Value::Float).collect()));
            }
        }
    }
}

/// The package whose parameters the table at `table` overrides, and whether it is an effect:
/// `wallpaper.params.<package>`, `rgb.effect_params` (the effect of `rgb.effect`), the
/// `params` of a `[[wallpaper.monitors]]` entry (its own wallpaper; none without one) and of a
/// scene (its background package). A scene's name stands for its background package.
fn params_owner(ctx: &Ctx<'_>, table: &KeyPath) -> Option<(String, bool)> {
    let text = |p: &str| ctx.value(&KeyPath::parse(p)).and_then(|v| v.as_str().map(str::to_owned));
    let scene_or_package = |name: String| match ctx.value(&KeyPath::parse("wallpaper.scenes").key(name.clone())) {
        Some(scene) => super::scene::background_package(&scene),
        None => name,
    };
    if table.fits("rgb.effect_params") {
        return text("rgb.effect").map(|e| (e, true));
    }
    if table.fits("wallpaper.params.*") {
        return table.last_key().map(|p| (p.to_owned(), false));
    }
    if table.fits("wallpaper.monitors[].params") {
        // They apply to the entry's own wallpaper only (not to the default one, see
        // `wallpaper_for` of the FX service).
        let entry = table.parent()?;
        let name = ctx.value(&entry.key("wallpaper")).and_then(|v| v.as_str().map(|s| s.trim().to_owned()));
        return name.filter(|n| !n.is_empty()).map(|n| (scene_or_package(n), false));
    }
    if table.fits("wallpaper.scenes.*.params") {
        let scene = ctx.value(&table.parent()?)?;
        return Some((super::scene::background_package(&scene), false));
    }
    None
}

/// The declaration of the parameter at `path` (a key of a parameter table), if its package is
/// known.
fn param_spec(ctx: &Ctx<'_>, path: &KeyPath) -> Option<ParamSpec> {
    let id = path.last_key()?;
    let (package, effect) = params_owner(ctx, &path.parent()?)?;
    let list = &ctx.live.packages;
    let found = if effect { list.effect(&package) } else { list.wallpaper(&package) };
    found?.params.iter().find(|s| s.id == id).cloned()
}

/// The editor of a parameter value wherever the generic editor shows one ("All settings"): the
/// slider, switch or colour its package declares, inline TOML when the package or the parameter
/// is not known.
pub(crate) fn param_value_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<&Value>) {
    match param_spec(ctx, path) {
        Some(spec) => param_editor(ui, ctx, path, &spec),
        None => widgets::edit_inline_toml(ui, ctx, path, current),
    }
}

/// A choice of a span selector: its label and the value written (`None` removes the key).
type SpanChoice = (&'static str, Option<fn() -> Value>);

/// The choices of `[wallpaper] span` (the options of the Wallpaper page's quick choice after
/// "Off").
const GLOBAL_SPANS: [SpanChoice; 3] = [
    ("One per monitor", Some(|| Value::Boolean(false))),
    ("One canvas over the desktop", Some(|| Value::String("desktop".into()))),
    ("One window over all monitors", Some(|| Value::Boolean(true))),
];

/// The descriptions of the quick choice: "Off", then those of [`GLOBAL_SPANS`].
const COVER_DESCRIPTIONS: [&str; 4] = [
    "No animated wallpaper: the desktop shows its usual background.",
    "Every monitor shows a complete picture (span = false).",
    "Every monitor renders its part of one picture: the animation continues across the edges.",
    "The original span mode: one surface over the bounding box of all monitors (span = true).",
];

/// The choices of the `span` of a `[[wallpaper.monitors]]` entry.
const MONITOR_SPANS: [SpanChoice; 3] = [
    ("spanned like the others", None),
    ("with a picture of its own", Some(|| Value::String("monitor".into()))),
    ("as part of the desktop canvas", Some(|| Value::String("desktop".into()))),
];

/// The choice that `value` (the key's current value) is, if any.
fn span_choice(choices: &[SpanChoice], value: Option<&Value>) -> Option<usize> {
    // `"monitor"` and `false` mean the same.
    let normal = |v: Value| match v {
        Value::String(s) if s == "monitor" => Value::Boolean(false),
        other => other,
    };
    let written = |c: &SpanChoice| c.1.map(|f| normal(f()));
    match value {
        // Unset: the choice that removes the key, or the default (`false`).
        None => choices
            .iter()
            .position(|c| c.1.is_none())
            .or_else(|| choices.iter().position(|c| written(c) == Some(Value::Boolean(false)))),
        Some(v) => {
            let v = normal(v.clone());
            choices.iter().position(|c| written(c).as_ref() == Some(&v))
        }
    }
}

/// A selector of a span value (a monitor's override; the tests also use `[wallpaper] span`).
fn span_combo(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, choices: &[SpanChoice]) {
    let current = ctx.value(path);
    let selected = span_choice(choices, current.as_ref());
    let text = selected.and_then(|i| choices.get(i)).map_or("(unknown value)", |c| c.0);
    let text = widgets::value_text(text, widgets::is_unset(ctx, path));
    widgets::combo((path, "span")).selected_text(text).width(220.0).show_ui(ui, |ui| {
        for (i, choice) in choices.iter().enumerate() {
            let label = widgets::value_text(choice.0, choice.1.is_none());
            if ui.selectable_label(selected == Some(i), label).clicked() && selected != Some(i) {
                match choice.1 {
                    Some(value) => ctx.set(path, value()),
                    None => ctx.reset(path),
                }
            }
        }
    });
}

/// How the wallpaper covers the monitors, the quick choice of the Wallpaper page: 0 is off, 1 to 3
/// the entries of [`GLOBAL_SPANS`] (by `[wallpaper] enabled` and `span`, their defaults when the
/// file does not set them); `None` for a span value it does not know.
pub(crate) fn wallpaper_cover(ctx: &Ctx<'_>) -> Option<usize> {
    let wp = KeyPath::parse("wallpaper");
    if !ctx.value(&wp.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(false) {
        return Some(0);
    }
    span_choice(&GLOBAL_SPANS, ctx.value(&wp.key("span")).as_ref()).map(|i| i + 1)
}

/// Stores the quick choice: off turns wallpapers off (the span stays); the others turn them on
/// and set the span. Only what changes is written, as one undo step; the spans of the monitor
/// entries stay as they are.
pub(crate) fn set_wallpaper_cover(ctx: &mut Ctx<'_>, to: usize) {
    let wp = KeyPath::parse("wallpaper");
    let enabled = ctx.value(&wp.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(false);
    ctx.doc.end_edit();
    let mark = ctx.doc.undo_mark();
    if to == 0 {
        if enabled {
            ctx.set(&wp.key("enabled"), Value::Boolean(false));
        }
    } else if let Some((_, Some(value))) = GLOBAL_SPANS.get(to - 1) {
        if !enabled {
            ctx.set(&wp.key("enabled"), Value::Boolean(true));
        }
        if span_choice(&GLOBAL_SPANS, ctx.value(&wp.key("span")).as_ref()) != Some(to - 1) {
            ctx.set(&wp.key("span"), value());
        }
    }
    ctx.doc.join_since(mark);
    ctx.doc.end_edit();
}

/// The description in the header of the Wallpaper page.
const WALLPAPER_DESCRIPTION: &str =
    "Animated wallpapers, scenes and widgets on the desktop, when they pause, and the desktop icons.";

pub(crate) fn wallpaper(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    use super::kit::{self, Icon, Part};
    use super::pages::{Page, Sub, short};
    let packages = ctx.live.packages.wallpapers.clone();
    if let Some(sub) = ctx.state.sub.clone() {
        wallpaper_subpage(ui, ctx, &sub, &packages);
        return;
    }
    kit::page_header(ui, ctx, Page::Wallpaper, WALLPAPER_DESCRIPTION);
    let wp = KeyPath::parse("wallpaper");
    let titles: Vec<&str> = std::iter::once("Off").chain(GLOBAL_SPANS.iter().map(|c| c.0)).collect();
    let choices: Vec<kit::Choice<'_, usize>> = titles
        .iter()
        .zip(COVER_DESCRIPTIONS)
        .enumerate()
        .map(|(value, (title, description))| kit::Choice { value, title, description })
        .collect();
    let current = wallpaper_cover(ctx);
    let locked = WALLPAPER_MAIN_KEYS.iter().any(|k| ctx.locked(&wp.key(*k)));
    let picked = ui.add_enabled_ui(!locked, |ui| kit::quick_choice(ui, &choices, current.as_ref())).inner;
    if let Some(to) = picked {
        set_wallpaper_cover(ctx, to);
    }
    cover_defaults_line(ui, ctx, &wp);
    let count = |path: &KeyPath, one: &str, many: &str| -> Part {
        let n = ctx.value(path).map_or(0, |v| match v {
            Value::Array(a) => a.len(),
            Value::Table(t) => t.len(),
            _ => 0,
        });
        match n {
            0 => Part::unset("none yet"),
            1 => Part::set(format!("1 {one}")),
            n => Part::set(format!("{n} {many}")),
        }
    };
    let scenes = count(&wp.key("scenes"), "scene", "scenes");
    let widgets_count = count(&wp.key("widgets"), "widget", "widgets");
    let schedules = count(&wp.key("schedule"), "schedule", "schedules");
    let own = ctx.doc.own_items(&wp.key("monitors")).len();
    kit::tiles(ui, |ui| {
        let mut summary = vec![Part::of(ctx, &wp.key("default"), short, "not set")];
        if own > 0 {
            summary.push(Part::set(if own == 1 {
                "1 monitor with its own".to_owned()
            } else {
                format!("{own} monitors with their own")
            }));
        }
        kit::open_tile(
            ui,
            ctx,
            Page::Wallpaper,
            Sub::of("wallpaper"),
            Icon::Image,
            "Wallpaper and parameters",
            &summary,
        );
        kit::open_tile(ui, ctx, Page::Wallpaper, Sub::of("scenes"), Icon::Scene, "Scenes", &[scenes]);
        kit::open_tile(ui, ctx, Page::Wallpaper, Sub::of("widgets"), Icon::Widget, "Widgets", &[widgets_count]);
        let mut options = vec![Part::of(ctx, &wp.key("fps"), |v| format!("{} fps", short(v)), "frame rate not set")];
        options.push(pause_summary(ctx, &wp));
        if ctx.value(&wp.key("audio")).and_then(|v| v.as_bool()) == Some(false) {
            options.push(Part::set("no audio"));
        }
        if !schedules.unset {
            options.push(schedules);
        }
        kit::open_tile(ui, ctx, Page::Wallpaper, Sub::of("options"), Icon::Speed, "Performance and pausing", &options);
        let icons = KeyPath::parse(super::desktop_icons::SECTION);
        let flag = |on: &'static str, off: &'static str| {
            move |v: &Value| (if v.as_bool() == Some(true) { on } else { off }).to_owned()
        };
        let summary = [
            Part::of(ctx, &icons.key("opacity"), |v| format!("opacity {} %", short(v)), "opacity not set"),
            Part::of(ctx, &icons.key("hidden"), flag("hidden", "shown"), ""),
            Part::of(ctx, &icons.key("auto_hide"), flag("auto-hide", "no auto-hide"), ""),
        ];
        kit::open_tile(ui, ctx, Page::Wallpaper, Sub::of(WALLPAPER_ICONS), Icon::Desktop, "Desktop icons", &summary);
    });
}

/// "pauses on battery, while locked" (grey italics while the file sets none of the four).
fn pause_summary(ctx: &Ctx<'_>, wp: &KeyPath) -> super::kit::Part {
    const PAUSES: [(&str, &str); 4] = [
        ("pause_on_battery", "on battery"),
        ("pause_on_fullscreen", "for fullscreen apps"),
        ("pause_on_lock", "while locked"),
        ("pause_when_covered", "when covered"),
    ];
    let on: Vec<&str> = PAUSES
        .iter()
        .filter(|(k, _)| ctx.value(&wp.key(*k)).and_then(|v| v.as_bool()).unwrap_or(false))
        .map(|(_, label)| *label)
        .collect();
    let text = if on.is_empty() { "never pauses".to_owned() } else { format!("pauses {}", on.join(", ")) };
    if PAUSES.iter().all(|(k, _)| widgets::is_unset(ctx, &wp.key(*k))) {
        super::kit::Part::unset(text)
    } else {
        super::kit::Part::set(text)
    }
}

/// Below the quick choice: the defaults it shows while the file does not set `enabled` or
/// `span` (grey italics), so that an unset choice differs from a set one.
fn cover_defaults_line(ui: &mut Ui, ctx: &Ctx<'_>, wp: &KeyPath) {
    let mut unset = Vec::new();
    let enabled = ctx.value(&wp.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(false);
    if widgets::is_unset(ctx, &wp.key("enabled")) {
        unset.push(if enabled { "wallpapers on" } else { "wallpapers off" }.to_owned());
    }
    if enabled && widgets::is_unset(ctx, &wp.key("span")) {
        let span = span_choice(&GLOBAL_SPANS, ctx.value(&wp.key("span")).as_ref());
        if let Some((label, _)) = span.and_then(|i| GLOBAL_SPANS.get(i)) {
            unset.push(label.to_lowercase());
        }
    }
    if !unset.is_empty() {
        ui.label(widgets::unset_text(format!("Not set in the file: {}", unset.join(", "))));
        ui.add_space(super::theme::GAP_L);
    }
}

/// A subpage of the Wallpaper page.
fn wallpaper_subpage(ui: &mut Ui, ctx: &mut Ctx<'_>, sub: &super::pages::Sub, packages: &[Package]) {
    use super::kit;
    use super::pages::Page;
    let wp = KeyPath::parse("wallpaper");
    match sub.id {
        "wallpaper" => {
            kit::sub_header(
                ui,
                ctx,
                Page::Wallpaper,
                sub,
                Some("The wallpaper, the monitors that show another one and the parameters of the wallpapers."),
            );
            request_packages(ui, ctx);
            wallpaper_tab(ui, ctx, &wp, packages);
        }
        "scenes" => {
            kit::sub_header(ui, ctx, Page::Wallpaper, sub, Some(super::scene::DESCRIPTION));
            request_packages(ui, ctx);
            super::scene::editor(ui, ctx, packages);
        }
        "widgets" => {
            kit::sub_header(ui, ctx, Page::Wallpaper, sub, Some(super::widget_editor::DESCRIPTION));
            super::widget_editor::editor(ui, ctx);
        }
        WALLPAPER_ICONS => {
            kit::sub_header(ui, ctx, Page::Wallpaper, sub, Some(super::desktop_icons::DESCRIPTION));
            super::desktop_icons::editor(ui, ctx);
        }
        _ => {
            kit::sub_header(
                ui,
                ctx,
                Page::Wallpaper,
                sub,
                Some("How smooth and sharp the wallpaper is drawn, when it pauses, its sound, schedules and folders."),
            );
            for (title, intro, keys) in WALLPAPER_OPTION_GROUPS {
                kit::section(ui, title, intro, |ui| {
                    generic::fields(ui, ctx, &wp, keys);
                    if keys.contains(&"directories") {
                        request_packages(ui, ctx);
                    }
                });
            }
            // Settings newer than this page.
            let shown = wallpaper_shown_keys();
            if !generic::section_keys(ctx, &wp, &shown).is_empty() {
                kit::section(ui, s::MORE_OPTIONS, None, |ui| generic::section(ui, ctx, &wp, &shown));
            }
        }
    }
}

/// The keys of `[wallpaper]` the page and its subpages show (every other key is under "More
/// options" of "Performance and pausing").
fn wallpaper_shown_keys() -> Vec<&'static str> {
    let mut shown: Vec<&str> = vec!["default", "monitors", "params", "scenes", "widgets"];
    shown.extend(WALLPAPER_MAIN_KEYS);
    shown.extend(WALLPAPER_OPTION_GROUPS.iter().flat_map(|(_, _, keys)| keys.iter().copied()));
    shown
}

/// The monitor of a new `[[wallpaper.monitors]]` entry: the first connected monitor (`known`, the
/// choices of [`Source::MonitorIndex`]) without an entry in `entries`, else the smallest index
/// without one.
fn next_monitor(known: &crate::choices::Choices, entries: &[Value]) -> i64 {
    let used: Vec<i64> = entries.iter().filter_map(|e| e.get("monitor").and_then(Value::as_integer)).collect();
    known
        .items
        .iter()
        .filter_map(|c| c.value.as_integer())
        .find(|i| !used.contains(i))
        .unwrap_or_else(|| (0..).find(|i| !used.contains(i)).unwrap_or(0))
}

/// The subpage "Wallpaper and parameters": the default wallpaper, the monitors with another one
/// (and their span) and the parameters of the wallpapers shown.
fn wallpaper_tab(ui: &mut Ui, ctx: &mut Ctx<'_>, wp: &KeyPath, packages: &[Package]) {
    use super::kit;
    let scenes: Vec<String> = ctx
        .value(&wp.key("scenes"))
        .and_then(|v| v.as_table().map(|t| t.keys().cloned().collect()))
        .unwrap_or_default();
    kit::section(ui, "Wallpaper", None, |ui| {
        widgets::grid(ui, "wallpaper-default", |ui| {
            let p = wp.key("default");
            widgets::row(ui, ctx, &p, "Wallpaper", Some("Used on monitors without an assignment below."), |ui, ctx| {
                package_combo(ui, ctx, &p, packages, &scenes);
            });
        });
    });
    let list = wp.key("monitors");
    let own = ctx.doc.own_items(&list);
    let len = own.len();
    let schema = ctx.doc.schema_arc();
    kit::section_at(
        ui,
        ctx,
        &list,
        "Per monitor",
        Some("A different wallpaper (and parameters) for single monitors, or another way to take part in the span."),
        |ui, ctx| {
            ui.add_enabled_ui(!ctx.locked(&list), |ui| {
                for i in 0..len {
                    let p = list.index(i);
                    ui.horizontal(|ui| {
                        ui.label("Monitor");
                        // Required by the schema (the entry is for this monitor).
                        if widgets::is_required(ctx, &p.key("monitor")) {
                            widgets::required_mark(ui, s::REQUIRED_HINT);
                        }
                        // The connected monitors by index and name ("Other value…" for another index).
                        let monitor = p.key("monitor");
                        match schema.node_at(&monitor, Some(ctx.doc.user())) {
                            Some(node) => generic::simple_editor(ui, ctx, &monitor, node),
                            None => {
                                let m = ctx.value(&monitor).and_then(|v| v.as_integer()).unwrap_or(0);
                                widgets::edit_int(ui, ctx, &monitor, m, Some(0), None);
                            }
                        }
                        ui.label("shows");
                        package_combo_with(ui, ctx, &p.key("wallpaper"), packages, &scenes, Some("the default"));
                        span_combo(ui, ctx, &p.key("span"), &MONITOR_SPANS);
                        widgets::problem_icon(ui, ctx, &p);
                        if let Some(op) = widgets::menu(ui, &widgets::element_items(i, len, "Remove this assignment")) {
                            widgets::apply_element_op(ctx, &list, i, op);
                        }
                    });
                    let name =
                        ctx.value(&p.key("wallpaper")).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
                    // Parameters per monitor apply to the entry's own wallpaper only; an entry with the
                    // default wallpaper has none (set ones are listed, they are ignored).
                    if name.trim().is_empty() && ctx.value(&p.key("params")).is_none() {
                        ui.indent((&p, "no-params"), |ui| {
                            widgets::hint(ui, "Choose a wallpaper for this monitor to set parameters for it alone.");
                        });
                        continue;
                    }
                    // A scene's parameters belong to its background package.
                    let package = ctx
                        .value(&wp.key("scenes").key(name.clone()))
                        .map_or_else(|| name.clone(), |scene| super::scene::background_package(&scene));
                    widgets::accordion(ui, format!("Parameters on this monitor ({name})"), (&p, "params")).show(
                        ui,
                        |ui| {
                            params(ui, ctx, &p.key("params"), packages.iter().find(|x| x.name == package));
                        },
                    );
                }
                if len == 0 {
                    widgets::hint(ui, "Every monitor shows the wallpaper above.");
                }
                if ui
                    .button(format!("{} monitor assignment", s::ADD))
                    .on_hover_text(
                        "For the first connected monitor without an assignment; choose another one in its row.",
                    )
                    .clicked()
                {
                    let mut t = Table::new();
                    let known =
                        crate::choices::choices(Source::MonitorIndex, &list.index(len).key("monitor"), &ctx.known());
                    t.insert("monitor".into(), Value::Integer(next_monitor(&known, &own)));
                    if let Some(default) = ctx.value(&wp.key("default")) {
                        t.insert("wallpaper".into(), default);
                    }
                    ctx.insert(&list, len, Value::Table(t));
                }
            });
        },
    );
    let default = ctx.value(&wp.key("default")).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let mut shown: Vec<String> = vec![default];
    for v in &own {
        if let Some(n) = v.get("wallpaper").and_then(Value::as_str)
            && !shown.iter().any(|x| x == n)
        {
            shown.push(n.to_owned());
        }
    }
    for (name, _) in ctx.doc.effective_value(&wp.key("params")).and_then(Value::as_table).cloned().unwrap_or_default() {
        if !shown.contains(&name) {
            shown.push(name);
        }
    }
    let params_path = wp.key("params");
    kit::section_at(
        ui,
        ctx,
        &params_path,
        "Parameters",
        Some("Parameter overrides per wallpaper, for every monitor that shows it. Scenes have theirs under Scenes."),
        |ui, ctx| {
            // Scenes have their own parameters (subpage "Scenes").
            let mut any = false;
            for name in shown.iter().filter(|n| !n.is_empty() && !scenes.contains(n)) {
                any = true;
                let table = params_path.key(name.clone());
                widgets::accordion(ui, name.as_str(), &table).default_open(true).show(ui, |ui| {
                    ui.add_enabled_ui(!ctx.locked(&table), |ui| {
                        params(ui, ctx, &table, packages.iter().find(|p| p.name == *name))
                    });
                });
            }
            if !any {
                widgets::hint(ui, "The wallpapers shown are scenes: their parameters are under Scenes.");
            }
        },
    );
}

pub(crate) fn rgb(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(
        ui,
        s::PAGE_RGB,
        Some("RGB devices (OpenRGB, WLED, QMK, Roccat, Corsair, …), their effect and where they are. See docs/rgb.md."),
    );
    request_packages(ui, ctx);
    let rgb = KeyPath::parse("rgb");
    request_controllers(ctx, &rgb);
    let effects = ctx.live.packages.effects.clone();
    generic::fields(ui, ctx, &rgb, &["enabled", "source"]);
    // The effect and its parameters only where they apply (`source = "effect"`).
    let unused = crate::choices::unused_fields(&rgb, ctx.doc.effective_value(&rgb));
    if unused.iter().any(|u| u.key == "effect") {
        widgets::hint(ui, "The effect and its parameters apply with the source \"effect\".");
    } else {
        widgets::grid(ui, "rgb-effect", |ui| {
            let p = rgb.key("effect");
            widgets::row(
                ui,
                ctx,
                &p,
                "Effect",
                Some("Effect package used when the source is \"effect\"."),
                |ui, ctx| {
                    package_combo(ui, ctx, &p, &effects, &[]);
                },
            );
        });
        let effect = ctx.value(&rgb.key("effect")).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
        widgets::accordion(ui, format!("Effect parameters ({effect})"), "rgb-effect-params").default_open(true).show(
            ui,
            |ui| {
                let table = rgb.key("effect_params");
                ui.add_enabled_ui(!ctx.locked(&table), |ui| {
                    params(ui, ctx, &table, effects.iter().find(|p| p.name == effect))
                });
            },
        );
    }
    generic::section(ui, ctx, &rgb, &["enabled", "source", "effect", "effect_params", "devices"]);
}

/// RGB › Devices: the devices with their backend, LED layout and placement.
pub(crate) fn devices(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(ui, s::PAGE_DEVICES, Some("The RGB devices Tessera lights, each with its backend."));
    let rgb = KeyPath::parse("rgb");
    request_controllers(ctx, &rgb);
    super::device_layout::lighting_devices(ui, ctx);
}

/// RGB › Device layout: the devices on the canvas of the monitors.
pub(crate) fn device_layout(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(
        ui,
        s::PAGE_DEVICE_LAYOUT,
        Some("Arrange the devices over the monitors, so that the effects match the wallpaper."),
    );
    super::device_layout::editor(ui, ctx);
}

/// Asks the FX service once for the OpenRGB controllers it found (the `match` of OpenRGB
/// devices offers them) when a device uses OpenRGB and the Device layout tab did not ask yet.
fn request_controllers(ctx: &mut Ctx<'_>, rgb: &KeyPath) {
    let devices = ctx.value(&rgb.key("devices")).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let openrgb = devices
        .iter()
        .any(|d| d.get("backend").and_then(Value::as_str) == Some(tessera_config::fx::RgbBackend::Openrgb.name()));
    if openrgb && ctx.live.rgb.is_none() && !ctx.live.rgb_pending && !ctx.state.actions.iter().any(is_preview) {
        ctx.act(Action::Job(Job::RgbPreview));
    }
}

fn is_preview(a: &Action) -> bool {
    matches!(a, Action::Job(Job::RgbPreview))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::packages::Packages;
    use crate::ui::test_support::{doc, render, shows, shows_part, snapshot};
    use crate::ui::widgets::{Live, UiState};

    /// The state with the subpage `id` of the Wallpaper page open.
    fn wallpaper_sub(id: &'static str) -> UiState {
        UiState { sub: Some(super::super::pages::Sub::of(id)), ..UiState::default() }
    }

    fn spec(id: &str, ty: ParamType, range: Option<(f64, f64)>) -> ParamSpec {
        ParamSpec {
            id: id.into(),
            ty,
            default: None,
            min: range.map(|r| r.0),
            max: range.map(|r| r.1),
            step: Some(0.05),
            label: String::new(),
            description: String::new(),
        }
    }

    /// A wallpaper "neon" and an effect "pulse" with parameters with and without a range.
    fn live() -> Live {
        let params = vec![
            spec("speed", ParamType::Float, Some((0.0, 1.0))),
            spec("count", ParamType::Int, Some((1.0, 8.0))),
            spec("free", ParamType::Float, None),
            spec("glow", ParamType::Bool, None),
        ];
        let package =
            |name: &str| Package { name: name.into(), description: String::new(), params: params.clone(), error: None };
        Live {
            packages: Packages {
                wallpapers: vec![package("neon")],
                effects: vec![package("pulse")],
                from_service: true,
            },
            packages_loaded: true,
            ..Live::default()
        }
    }

    const PARAMS: &str = "[wallpaper]\nenabled = true\ndefault = \"neon\"\n\
        [wallpaper.params.neon]\nspeed = 5.0\ncount = 20\nfree = -7.5\n\
        [[wallpaper.monitors]]\nmonitor = 7\nwallpaper = \"lake\"\n[wallpaper.monitors.params]\nspeed = -3.0\n\
        [[wallpaper.monitors]]\nmonitor = 1\n[wallpaper.monitors.params]\ncount = 0\n\
        [wallpaper.scenes.lake]\nbackground = \"neon\"\n[wallpaper.scenes.lake.params]\nspeed = 2.0\n\
        [rgb]\neffect = \"pulse\"\n[rgb.effect_params]\ncount = 99\nglow = true\n";

    /// C6/C7: parameters with a declared range are sliders that do not clamp: a value outside
    /// the range in the file stays as it is when the page shows it (also on "All settings").
    #[test]
    fn parameter_values_outside_their_range_are_kept() {
        let mut d = doc(PARAMS);
        let live = live();
        let mut state = UiState::default();
        let texts = render(&mut d, &mut wallpaper_sub("wallpaper"), &live, wallpaper);
        assert!(shows(&texts, "speed") || shows(&texts, "Speed"), "{texts:?}");
        render(&mut d, &mut state, &live, rgb);
        render(&mut d, &mut state, &live, super::super::pages::all);
        assert!(!d.is_dirty(), "showing the values changes nothing");
        assert_eq!(d.user_value(&KeyPath::parse("wallpaper.params.neon.speed")).and_then(value::as_f64), Some(5.0));
        assert_eq!(d.user_value(&KeyPath::parse("rgb.effect_params.count")).and_then(Value::as_integer), Some(99));
    }

    /// C13: a parameter value anywhere in the file finds the declaration of its package: the
    /// wallpaper of `[wallpaper.params]`, the effect, a monitor's own wallpaper (a scene stands for
    /// its background; without one they are not used) and a scene's background.
    #[test]
    fn parameter_values_find_their_package() {
        let mut d = doc(PARAMS);
        let live = live();
        let mut state = UiState::default();
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let at = |p: &str| param_spec(&ctx, &KeyPath::parse(p)).map(|s| (s.id, s.ty));
        assert_eq!(at("wallpaper.params.neon.speed"), Some(("speed".into(), ParamType::Float)));
        assert_eq!(at("rgb.effect_params.glow"), Some(("glow".into(), ParamType::Bool)));
        assert_eq!(at("wallpaper.monitors[0].params.speed").map(|s| s.0), Some("speed".into()), "scene → neon");
        assert_eq!(at("wallpaper.monitors[1].params.count"), None, "not used with the default wallpaper");
        assert_eq!(at("wallpaper.scenes.lake.params.speed").map(|s| s.0), Some("speed".into()));
        assert_eq!(at("wallpaper.params.neon.nope"), None, "not declared");
        assert_eq!(at("wallpaper.params.other.speed"), None, "unknown package");
        let schema = ctx.doc.schema_arc();
        let path = KeyPath::parse("rgb.effect_params.count");
        let node = schema.node_at(&path, Some(ctx.doc.user())).unwrap();
        assert!(matches!(generic::editor_for(node, &path), generic::Editor::Param));
    }

    /// C8/C9: a monitor assignment picks its monitor from the connected ones; a new one takes
    /// the first connected monitor without an assignment.
    #[test]
    fn monitor_assignments_use_the_connected_monitors() {
        let config: Table = toml::from_str("[[m]]\nmonitor = 0\n[[m]]\nmonitor = 2\n").unwrap();
        let entries = config.get("m").and_then(Value::as_array).cloned().unwrap();
        let state = snapshot(&["DELL", "LG", "BenQ", "AOC"]);
        let empty = Table::new();
        let known = crate::choices::Known { snapshot: Some(&state), ..crate::choices::Known::config(&empty) };
        let path = KeyPath::parse("wallpaper.monitors[2].monitor");
        let c = crate::choices::choices(Source::MonitorIndex, &path, &known);
        assert_eq!(next_monitor(&c, &entries), 1);
        assert_eq!(next_monitor(&c, &entries[..1]), 1);
        let none = crate::choices::choices(Source::MonitorIndex, &path, &crate::choices::Known::config(&empty));
        assert_eq!(next_monitor(&none, &entries), 1, "the smallest index without an entry");
        assert_eq!(next_monitor(&none, &[]), 0);
        let mut d = doc(
            "[wallpaper]\ndefault = \"neon\"\n[[wallpaper.monitors]]\nmonitor = 1\n[[wallpaper.monitors]]\nmonitor = 9\n",
        );
        let live = Live { snapshot: Some(snapshot(&["DELL", "LG"])), ..live() };
        let texts = render(&mut d, &mut wallpaper_sub("wallpaper"), &live, wallpaper);
        assert!(shows(&texts, "1: LG"), "the monitor by index and name: {texts:?}");
        assert!(shows(&texts, crate::strings::OTHER_VALUE), "an index that is not connected is kept");
        assert!(!d.is_dirty());
    }

    /// C10: the render height and the times of a schedule are choices.
    #[test]
    fn options_offer_render_heights_and_times() {
        let mut d = doc(
            "[wallpaper]\nmax_render_height = 1080\n[[wallpaper.schedule]]\nfrom = \"22:00\"\nto = \"06:30\"\nwallpaper = \"neon\"\n",
        );
        // A jump to the schedule's time opens its subpage and its entry.
        let highlight = KeyPath::parse("wallpaper.schedule[0].from");
        let sub = super::super::pages::Page::Wallpaper.locate(&highlight, &d);
        assert_eq!(sub.as_ref().map(|s| s.id), Some("options"));
        let mut state = UiState { highlight: Some(highlight), sub, ..UiState::default() };
        let texts = render(&mut d, &mut state, &live(), wallpaper);
        assert!(shows(&texts, "1080 px (default)"), "{texts:?}");
        assert!(shows(&texts, "22:00") && shows(&texts, "06:30"), "{texts:?}");
        assert!(!d.is_dirty());
    }

    /// C14/C5: the effect and its parameters only with the source "effect"; a device that uses
    /// OpenRGB asks the FX service for its controllers once.
    #[test]
    fn the_lighting_tab_shows_what_applies() {
        let live = live();
        let mut d = doc("[rgb]\nsource = \"wallpaper\"\neffect = \"pulse\"\n");
        let mut state = UiState::default();
        let texts = render(&mut d, &mut state, &live, rgb);
        assert!(!shows_part(&texts, "Effect parameters") && shows_part(&texts, "apply with the source"), "{texts:?}");
        assert!(state.actions.iter().all(|a| !is_preview(a)), "no OpenRGB device: nothing asked");
        let mut d = doc("[rgb]\neffect = \"pulse\"\n[[rgb.devices]]\nname = \"ram\"\nbackend = \"openrgb\"\n");
        let mut state = UiState::default();
        let texts = render(&mut d, &mut state, &live, rgb);
        assert!(shows_part(&texts, "Effect parameters (pulse)"), "{texts:?}");
        assert_eq!(state.actions.iter().filter(|a| is_preview(a)).count(), 1, "asked once");
        let texts = render(&mut d, &mut UiState::default(), &live, devices);
        assert!(shows(&texts, "1: ram (OpenRGB)") && shows(&texts, "New device:"), "{texts:?}");
        // The built-in default of the effect is not "set": nothing is listed as not used.
        // (A jump to `rgb.fps` opens the section on "All settings".)
        let open = || UiState { highlight: Some(KeyPath::parse("rgb.fps")), ..UiState::default() };
        let mut quiet = doc("[rgb]\nsource = \"screen\"\n");
        let texts = render(&mut quiet, &mut open(), &live, super::super::pages::all);
        assert!(shows(&texts, "Sampled monitor") && !shows(&texts, crate::strings::NOT_USED), "{texts:?}");
        let mut set = doc("[rgb]\nsource = \"screen\"\neffect = \"pulse\"\n");
        let texts = render(&mut set, &mut open(), &live, super::super::pages::all);
        assert!(shows(&texts, crate::strings::NOT_USED), "set in the file: listed with the reason: {texts:?}");
        assert!(shows_part(&texts, "Only used with source = \"effect\""), "{texts:?}");
        let pending = Live { rgb_pending: true, ..live };
        let mut state = UiState::default();
        render(&mut d, &mut state, &pending, rgb);
        assert!(state.actions.iter().all(|a| !is_preview(a)), "not while the Device layout tab asks");
        assert!(!d.is_dirty());
    }

    /// The span selectors show what the file says, in any of its spellings.
    #[test]
    fn span_choices_follow_the_file() {
        let s = |v: &str| Value::String(v.into());
        assert_eq!(span_choice(&GLOBAL_SPANS, None), Some(0), "the default: a wallpaper per monitor");
        assert_eq!(span_choice(&GLOBAL_SPANS, Some(&Value::Boolean(false))), Some(0));
        assert_eq!(span_choice(&GLOBAL_SPANS, Some(&s("monitor"))), Some(0));
        assert_eq!(span_choice(&GLOBAL_SPANS, Some(&s("desktop"))), Some(1));
        assert_eq!(span_choice(&GLOBAL_SPANS, Some(&Value::Boolean(true))), Some(2));
        assert_eq!(span_choice(&GLOBAL_SPANS, Some(&s("sideways"))), None);
        assert_eq!(span_choice(&MONITOR_SPANS, None), Some(0), "unset: like the others");
        assert_eq!(span_choice(&MONITOR_SPANS, Some(&s("monitor"))), Some(1));
        assert_eq!(span_choice(&MONITOR_SPANS, Some(&Value::Boolean(false))), Some(1));
        assert_eq!(span_choice(&MONITOR_SPANS, Some(&s("desktop"))), Some(2));
        assert_eq!(GLOBAL_SPANS[1].1.map(|f| f()), Some(s("desktop")), "written as in the docs");
        assert!(MONITOR_SPANS[0].1.is_none(), "removes the override");
    }

    /// Every key of `[wallpaper]` and `[desktop_icons]` is on the Wallpaper page (the quick
    /// choice) or on exactly the subpage `locate` returns for it, and that subpage shows it; newer
    /// keys go to "Performance and pausing".
    #[test]
    fn every_wallpaper_key_has_its_place() {
        use super::super::pages::Page;
        let d = doc("");
        let at = |p: &str| Page::Wallpaper.locate(&KeyPath::parse(p), &d).map(|s| s.id);
        assert_eq!(at("wallpaper.enabled"), None);
        assert_eq!(at("wallpaper.span"), None);
        assert_eq!(at("wallpaper.default"), Some("wallpaper"));
        assert_eq!(at("wallpaper.monitors[0].span"), Some("wallpaper"), "the spans of single monitors");
        assert_eq!(at("wallpaper.params.neon.speed"), Some("wallpaper"));
        assert_eq!(at("wallpaper.scenes.lake.layers[1].depth"), Some("scenes"));
        assert_eq!(at("wallpaper.widgets[0].color"), Some("widgets"));
        assert_eq!(at("wallpaper.fps"), Some("options"));
        assert_eq!(at("wallpaper.schedule[0].from"), Some("options"));
        assert_eq!(at("wallpaper.audio_device"), Some("options"));
        assert_eq!(at("wallpaper.from_a_newer_version"), Some("options"), "shown under More options there");
        assert_eq!(at("desktop_icons.auto_hide"), Some(WALLPAPER_ICONS));
        let schema = crate::schema::Schema::new(crate::backend::config::schema_json());
        let Some(crate::schema::Kind::Object { fields, .. }) =
            schema.node_at(&KeyPath::parse("wallpaper"), None).map(|n| n.non_null().kind())
        else {
            panic!("[wallpaper] is a table");
        };
        let shown = wallpaper_shown_keys();
        for (name, _) in &fields {
            assert_eq!(shown.iter().filter(|k| *k == name).count(), 1, "wallpaper.{name} is shown once");
            match at(&format!("wallpaper.{name}")) {
                None => assert!(WALLPAPER_MAIN_KEYS.contains(name), "wallpaper.{name}"),
                Some("options") => {
                    assert!(WALLPAPER_OPTION_GROUPS.iter().any(|(_, _, k)| k.contains(name)), "wallpaper.{name}");
                }
                Some(other) => assert!(WALLPAPER_SUBPAGES.iter().any(|d| d.id == other), "{name}: {other}"),
            }
        }
        assert_eq!(shown.len(), fields.len(), "{shown:?}");
        // The status of the desktop icons is asked for only while their subpage is shown.
        let icons = super::super::pages::Sub::of(WALLPAPER_ICONS);
        assert!(shows_desktop_icons(Page::Wallpaper, Some(&icons)));
        assert!(!shows_desktop_icons(Page::Wallpaper, None));
        assert!(!shows_desktop_icons(Page::Wallpaper, Some(&super::super::pages::Sub::of("scenes"))));
        assert!(!shows_desktop_icons(Page::Bar, Some(&icons)));
    }

    /// The quick choice reads and writes `enabled` and `span` (only what changes, one undo step);
    /// the spans of single monitors stay.
    #[test]
    fn the_wallpaper_quick_choice_writes_enabled_and_span() {
        let live = Live::default();
        let mut state = UiState::default();
        let at = |d: &crate::document::Document, p: &str| d.user_value(&KeyPath::parse(p)).cloned();
        let mut d = doc("[[wallpaper.monitors]]\nmonitor = 1\nspan = \"monitor\"\n");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert_eq!(wallpaper_cover(&ctx), Some(0), "off by default");
        set_wallpaper_cover(&mut ctx, 1);
        assert_eq!(wallpaper_cover(&ctx), Some(1));
        assert_eq!(at(&d, "wallpaper.enabled"), Some(Value::Boolean(true)));
        assert_eq!(at(&d, "wallpaper.span"), None, "one per monitor is the default");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        set_wallpaper_cover(&mut ctx, 2);
        assert_eq!(at(&d, "wallpaper.span"), Some(Value::String("desktop".into())));
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        set_wallpaper_cover(&mut ctx, 3);
        assert_eq!(at(&d, "wallpaper.span"), Some(Value::Boolean(true)));
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        set_wallpaper_cover(&mut ctx, 0);
        assert_eq!(wallpaper_cover(&ctx), Some(0));
        assert_eq!(at(&d, "wallpaper.enabled"), Some(Value::Boolean(false)));
        assert_eq!(at(&d, "wallpaper.span"), Some(Value::Boolean(true)), "kept while off");
        assert_eq!(at(&d, "wallpaper.monitors[0].span"), Some(Value::String("monitor".into())));
        assert!(d.undo());
        assert_eq!(at(&d, "wallpaper.enabled"), Some(Value::Boolean(true)));
        // Off to a span: one undo step for both keys.
        let mut d = doc("");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        set_wallpaper_cover(&mut ctx, 2);
        assert!(d.undo() && !d.is_dirty(), "one step");
        // "monitor" and false are the same choice; an unknown value is none of them.
        let mut d = doc("[wallpaper]\nenabled = true\nspan = \"monitor\"\n");
        assert_eq!(wallpaper_cover(&Ctx { doc: &mut d, state: &mut state, live: &live }), Some(1));
        let mut d = doc("[wallpaper]\nenabled = true\nspan = \"sideways\"\n");
        assert_eq!(wallpaper_cover(&Ctx { doc: &mut d, state: &mut state, live: &live }), None);
    }

    /// The main page shows the tiles with their summaries (unset parts in grey italics) and the
    /// defaults of the quick choice; every subpage renders with a rich file without changes.
    #[test]
    fn the_wallpaper_page_summarizes_its_subpages() {
        use crate::ui::test_support::{frame, shapes};
        let summary = |text: &str, wanted: &str| -> (bool, String) {
            let mut d = doc(text);
            let mut state = UiState::default();
            let live = live();
            let c = egui::Context::default();
            crate::ui::theme::install(&c);
            let mut out = None;
            for _ in 0..3 {
                out = Some(frame(&c, Vec::new(), |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    wallpaper(ui, &mut ctx);
                }));
            }
            assert!(!d.is_dirty(), "rendering changes nothing");
            let found = shapes(&out.unwrap())
                .iter()
                .find_map(|s| match s {
                    egui::Shape::Text(t) if t.galley.text().starts_with(wanted) => Some(t.galley.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{wanted} in {text:?}"));
            (found.job.sections.iter().any(|s| s.format.italics), found.text().to_owned())
        };
        let (italic, text) = summary("", "30 fps");
        assert!(italic, "unset: {text}");
        let (italic, text) = summary("", "Not set in the file");
        assert!(italic && text.contains("wallpapers off"), "{text}");
        let (italic, _) = summary("", "none yet");
        assert!(italic, "no scenes yet");
        let (italic, text) = summary("[wallpaper]\nfps = 60\npause_on_battery = false\n", "60 fps");
        assert!(!italic, "set: {text}");
        assert_eq!(text, "60 fps · pauses for fullscreen apps, while locked, when covered");
        let (italic, text) = summary("[wallpaper]\ndefault = \"neon\"\n[[wallpaper.monitors]]\nmonitor = 1\n", "neon");
        assert!(!italic && text.ends_with("1 monitor with its own"), "{text}");
        let (_, text) = summary(PARAMS, "1 scene");
        assert_eq!(text, "1 scene");
        let (italic, text) = summary("[desktop_icons]\nopacity = 80\nauto_hide = true\n", "opacity 80 %");
        assert!(italic, "hidden is not set: {text}");
        assert!(text.ends_with("auto-hide"), "{text}");

        for sub in WALLPAPER_SUBPAGES {
            let mut d = doc(PARAMS);
            let mut state = wallpaper_sub(sub.id);
            let texts = render(&mut d, &mut state, &live(), wallpaper);
            assert!(shows(&texts, sub.title), "{}: {texts:?}", sub.id);
            assert!(!d.is_dirty(), "{}: rendering changes nothing", sub.id);
        }
        // A jump into a scene selects it.
        let mut d =
            doc("[wallpaper.scenes.a]\nbackground = \"neon\"\n[wallpaper.scenes.lake]\nbackground = \"neon\"\n");
        let mut state =
            UiState { highlight: Some(KeyPath::parse("wallpaper.scenes.lake.background")), ..wallpaper_sub("scenes") };
        render(&mut d, &mut state, &live(), wallpaper);
        assert_eq!(state.scene.selected.as_deref(), Some("lake"));
    }

    /// A package with one decimal parameter `speed` (default 0.25, no range: a number field) and
    /// one with a range (a slider).
    fn speed_package() -> Package {
        let spec = |id: &str, max: Option<f64>| ParamSpec {
            id: id.into(),
            ty: ParamType::Float,
            default: Some(Value::Float(0.25)),
            min: max.map(|_| 0.0),
            max,
            step: None,
            label: id.into(),
            description: String::new(),
        };
        Package {
            name: "aurora".into(),
            description: String::new(),
            params: vec![spec("speed", None), spec("glow", Some(1.0))],
            error: None,
        }
    }

    /// P6v12-M1: a parameter the file does not set shows the manifest's default in the weak
    /// colour (number field and slider), a set one in the normal colour; rendering changes
    /// nothing. Also the span of the wallpaper (its default) and a monitor's "spanned like the
    /// others".
    #[test]
    fn unset_parameters_and_spans_are_weak() {
        use crate::ui::test_support::{drawn_texts, frame, themed};
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let p = crate::ui::theme::of(theme);
            let egui_ctx = themed(theme);
            let colours = |text: &str| {
                let mut d = doc(text);
                let mut state = UiState::default();
                let live = Live::default();
                let pkg = speed_package();
                let mut out = None;
                for _ in 0..3 {
                    out = Some(frame(&egui_ctx, Vec::new(), |ui| {
                        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                        params(ui, &mut ctx, &KeyPath::parse("wallpaper.params.aurora"), Some(&pkg));
                        span_combo(ui, &mut ctx, &KeyPath::parse("wallpaper.span"), &GLOBAL_SPANS);
                    }));
                }
                assert!(!d.is_dirty(), "rendering changes nothing");
                drawn_texts(&out.unwrap())
            };
            let all = |texts: &[(String, egui::Color32, egui::Rect)], text: &str| -> Vec<egui::Color32> {
                let found: Vec<_> = texts.iter().filter(|(t, _, _)| t == text).map(|(_, c, _)| *c).collect();
                assert!(!found.is_empty(), "{text}: {texts:?}");
                found
            };
            let unset = colours("");
            assert!(all(&unset, "0.25").iter().all(|c| *c == p.unset), "{theme:?}: unset parameters");
            assert!(all(&unset, GLOBAL_SPANS[0].0).iter().all(|c| *c == p.unset), "{theme:?}: unset span");
            let set = colours("[wallpaper]\nspan = false\n[wallpaper.params.aurora]\nspeed = 0.25\nglow = 0.25\n");
            assert!(all(&set, "0.25").iter().all(|c| *c == p.widget_text), "{theme:?}: set parameters");
            assert!(all(&set, GLOBAL_SPANS[0].0).iter().all(|c| *c == p.widget_text), "{theme:?}: set span");
        }
    }

    /// P6v12-N1: the monitor of a `[[wallpaper.monitors]]` entry (required by the schema) has the
    /// required mark; the RGB devices mark `name` and `backend` (two per device when shown).
    #[test]
    fn required_keys_of_the_fx_pages_are_marked() {
        let mut d = doc("[[wallpaper.monitors]]\nmonitor = 0\nwallpaper = \"aurora\"\n");
        let mut state = UiState::default();
        let texts = render(&mut d, &mut wallpaper_sub("wallpaper"), &Live::default(), wallpaper);
        assert!(shows(&texts, "Monitor") && shows(&texts, crate::strings::REQUIRED_MARK), "{texts:?}");
        assert!(!d.is_dirty());
        let mut d = doc("[[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n");
        let texts = render(&mut d, &mut state, &Live::default(), rgb);
        let marks = texts.iter().filter(|t| *t == crate::strings::REQUIRED_MARK).count();
        assert!(marks == 0 || marks == 2, "{marks}: {texts:?}");
        assert!(!d.is_dirty());
    }
}
