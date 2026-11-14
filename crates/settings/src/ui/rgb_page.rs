//! The three pages of the RGB area:
//!
//! * **Lighting** ([`rgb`]): where the colours come from as the page's quick choice (Off, Effect,
//!   Wallpaper, Screen), and tiles for the effect and its parameters, brightness and idle, the
//!   workspace colours, the OpenRGB server and "More options" (every other key of `[rgb]`);
//! * **Devices** ([`devices`]): a tile per device of `[[rgb.devices]]` with its backend and live
//!   status, each opening the device's subpage (see [`super::device_layout::device_editor`]),
//!   and the "New device" row;
//! * **Device layout** ([`device_layout`]): the canvas (see [`super::device_layout::editor`]).

use eframe::egui::{RichText, Ui};
use tessera_config::fx::RgbBackend;
use toml::Value;

use crate::document::Document;
use crate::keypath::{KeyPath, Seg};
use crate::strings as s;
use crate::worker::Job;

use super::device_layout as canvas;
use super::fx;
use super::generic;
use super::kit::{self, Icon, Part};
use super::pages::{Page, Sub, SubDef, short};
use super::rgb_status;
use super::theme;
use super::widgets::{self, Action, Ctx};

const LIGHTING_DESCRIPTION: &str =
    "Where the colours of your RGB devices come from, how bright they are and when they turn off.";
const DEVICES_DESCRIPTION: &str = "The RGB devices Tessera lights, each with its backend and its live status.";
const DEVICE_LAYOUT_DESCRIPTION: &str =
    "Arrange the devices over the monitors, so that the effects match the wallpaper.";

const TITLE_EFFECT: &str = "Effect & parameters";
const TITLE_OUTPUT: &str = "Brightness & idle";
const TITLE_WORKSPACE_COLORS: &str = "Workspace colours";
const TITLE_OPENRGB: &str = "OpenRGB connection";

/// The id of a device's subpage on the Devices page (its item: the index in `rgb.devices`).
const DEVICE: &str = "device";

/// The keys of `[rgb]` the Lighting page and its subpages show, and the devices (Devices page);
/// every other key is on "More options".
const SHOWN: [&str; 11] = [
    "enabled",
    "source",
    "effect",
    "effect_params",
    "brightness",
    "fps",
    "off_when_idle",
    "sample_monitor",
    "workspace_colors",
    "openrgb",
    "devices",
];

/// The subpages of the Lighting page (see [`super::pages::SubDef`]). "More options" lists no
/// key: it shows every key of `[rgb]` that [`SHOWN`] does not name, and [`rgb_locate`] sends
/// those there (a key path `rgb` would take the quick choice's keys too).
pub(crate) const RGB_SUBPAGES: &[SubDef] = &[
    SubDef { id: "effect", title: TITLE_EFFECT, keys: &["rgb.effect", "rgb.effect_params"] },
    SubDef {
        id: "output",
        title: TITLE_OUTPUT,
        keys: &["rgb.brightness", "rgb.fps", "rgb.off_when_idle", "rgb.sample_monitor"],
    },
    SubDef { id: "workspace-colors", title: TITLE_WORKSPACE_COLORS, keys: &["rgb.workspace_colors"] },
    SubDef { id: "openrgb", title: TITLE_OPENRGB, keys: &["rgb.openrgb"] },
    SubDef { id: "more", title: s::MORE_OPTIONS, keys: &[] },
];

fn devices_path() -> KeyPath {
    KeyPath::parse("rgb.devices")
}

/// The subpage that shows `path` for what the static subpages cannot say: `rgb.devices[i]…` is
/// the subpage of device `i` (Devices page; a device the administrator adds is on the page
/// itself), a key of `[rgb]` that [`SHOWN`] does not name is on "More options".
pub(crate) fn rgb_locate(path: &KeyPath, doc: &Document) -> Option<Sub> {
    let [Seg::Key(section), Seg::Key(key), rest @ ..] = path.segments() else { return None };
    if section != "rgb" {
        return None;
    }
    if key == "devices" {
        return match rest.first() {
            Some(Seg::Index(i)) if *i < doc.own_items(&devices_path()).len() => Some(Sub::item(DEVICE, i.to_string())),
            _ => None,
        };
    }
    (!SHOWN.contains(&key.as_str())).then(|| Sub::of("more"))
}

/// The title of a device's subpage: the device's name.
pub(crate) fn rgb_sub_title(sub: &Sub, doc: &Document) -> Option<String> {
    if sub.id != DEVICE {
        return None;
    }
    let i = sub.index()?;
    doc.own_items(&devices_path()).get(i).map(|d| device_name(d, i))
}

/// The name of a device for its tile and its subpage ("Device 2" without one).
fn device_name(device: &Value, index: usize) -> String {
    device
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map_or_else(|| format!("Device {}", index + 1), str::to_owned)
}

// ---- Lighting ------------------------------------------------------------------------------

/// What the quick choice of the Lighting page sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lighting {
    /// `enabled = false`.
    Off,
    /// `enabled = true` and this `source`.
    Source(&'static str),
}

/// The quick choices. `source = "off"` (the devices stay driven, all LEDs off) is offered by the
/// field below them.
const CHOICES: [(Lighting, &str, &str); 4] = [
    (Lighting::Off, "Off", "Tessera leaves the RGB devices alone."),
    (Lighting::Source("effect"), "Effect", "An animated effect package, e.g. a rainbow."),
    (Lighting::Source("wallpaper"), "Wallpaper", "Each device shows the wallpaper's colours at its place."),
    (Lighting::Source("screen"), "Screen", "What the monitor shows: ambient light for games and videos."),
];

/// The choice the file makes (`None`: a source the quick choice does not offer).
fn current_choice(ctx: &Ctx<'_>, rgb: &KeyPath) -> Option<Lighting> {
    let enabled = ctx.value(&rgb.key("enabled")).and_then(|v| v.as_bool()).unwrap_or(false);
    if !enabled {
        return Some(Lighting::Off);
    }
    let source = ctx.value(&rgb.key("source")).and_then(|v| v.as_str().map(str::to_owned));
    let source = source.unwrap_or_else(|| "effect".to_owned());
    CHOICES.iter().map(|c| c.0).find(|c| matches!(c, Lighting::Source(s) if *s == source))
}

/// Writes a choice as one undo step: Off turns the lighting off (the source stays), a source
/// turns it on and sets the source (only where it differs from the effective one).
fn apply_choice(ctx: &mut Ctx<'_>, rgb: &KeyPath, choice: Lighting) {
    let enabled = rgb.key("enabled");
    let source = rgb.key("source");
    let mark = ctx.doc.undo_mark();
    ctx.doc.end_edit();
    match choice {
        Lighting::Off => ctx.set(&enabled, Value::Boolean(false)),
        Lighting::Source(s) => {
            if ctx.value(&enabled).and_then(|v| v.as_bool()) != Some(true) {
                ctx.set(&enabled, Value::Boolean(true));
            }
            if ctx.value(&source).and_then(|v| v.as_str().map(str::to_owned)).as_deref() != Some(s) {
                ctx.set(&source, Value::String(s.to_owned()));
            }
        }
    }
    ctx.doc.end_edit();
    ctx.doc.join_since(mark);
}

/// RGB › Lighting.
pub(crate) fn rgb(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let rgb = KeyPath::parse("rgb");
    request_controllers(ctx, &rgb);
    if let Some(sub) = ctx.state.sub.clone() {
        if lighting_subpage(ui, ctx, &rgb, &sub) {
            return;
        }
        ctx.state.sub = None;
    }
    kit::page_header(ui, ctx, Page::Rgb, LIGHTING_DESCRIPTION);
    let choices: Vec<kit::Choice<'_, Lighting>> =
        CHOICES.iter().map(|(value, title, description)| kit::Choice { value: *value, title, description }).collect();
    let current = current_choice(ctx, &rgb);
    let locked = ctx.locked(&rgb.key("enabled")) || ctx.locked(&rgb.key("source"));
    let paths = [rgb.key("enabled"), rgb.key("source")];
    let picked =
        ui.add_enabled_ui(!locked, |ui| kit::quick_choice_at(ui, ctx, &paths, &choices, current.as_ref())).inner;
    if let Some(choice) = picked {
        apply_choice(ctx, &rgb, choice);
    }
    kit::card(ui, |ui| generic::fields(ui, ctx, &rgb, &["enabled", "source"]));
    ui.add_space(theme::GAP_XL);
    kit::tiles(ui, |ui| {
        let summary = effect_summary(ctx, &rgb);
        kit::open_tile(ui, ctx, Page::Rgb, Sub::of("effect"), Icon::Light, TITLE_EFFECT, &summary);
        let summary = output_summary(ctx, &rgb);
        kit::open_tile(ui, ctx, Page::Rgb, Sub::of("output"), Icon::Transparency, TITLE_OUTPUT, &summary);
        let summary = [workspace_colors_summary(ctx, &rgb.key("workspace_colors"))];
        let sub = Sub::of("workspace-colors");
        kit::open_tile(ui, ctx, Page::Rgb, sub, Icon::Palette, TITLE_WORKSPACE_COLORS, &summary);
        let openrgb = rgb.key("openrgb");
        let summary = openrgb_summary(ctx, &openrgb);
        let sub = Some(Sub::of("openrgb"));
        kit::switch_tile(ui, ctx, Page::Rgb, &openrgb.key("enabled"), sub, Icon::Device, TITLE_OPENRGB, &summary);
        if !generic::section_keys(ctx, &rgb, &SHOWN).is_empty() {
            kit::more_tile(ui, ctx, Page::Rgb, Sub::of("more"), "Newer settings of the lighting");
        }
    });
    let devices = ctx.doc.own_items(&devices_path()).len();
    ui.horizontal(|ui| {
        if kit::link(ui, s::PAGE_DEVICES).clicked() {
            ctx.act(Action::Open(Page::Devices, None));
        }
        let text = match devices {
            0 => "none set up yet".to_owned(),
            1 => "1 device".to_owned(),
            n => format!("{n} devices"),
        };
        ui.label(RichText::new(text).color(theme::palette().weak));
    });
    ui.horizontal(|ui| {
        if kit::link(ui, s::PAGE_DEVICE_LAYOUT).clicked() {
            ctx.act(Action::Open(Page::DeviceLayout, None));
        }
        ui.label(RichText::new("where the devices are around the monitors").color(theme::palette().weak));
    });
}

/// The source as the file says (the default "effect" when it does not).
fn source_of(ctx: &Ctx<'_>, rgb: &KeyPath) -> String {
    ctx.value(&rgb.key("source")).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "effect".to_owned())
}

/// The note on the effect's tile and subpage while another source is chosen.
const EFFECT_UNUSED: &str = "applies only with the source \"effect\"";

fn effect_summary(ctx: &Ctx<'_>, rgb: &KeyPath) -> Vec<Part> {
    let effect = Part::of(ctx, &rgb.key("effect"), short, "not set");
    if source_of(ctx, rgb) != "effect" {
        return vec![effect, Part::set(EFFECT_UNUSED)];
    }
    let changed = ctx.value(&rgb.key("effect_params")).and_then(|v| v.as_table().map(toml::Table::len)).unwrap_or(0);
    let params = match changed {
        0 => Part::unset("default parameters"),
        1 => Part::set("1 parameter changed"),
        n => Part::set(format!("{n} parameters changed")),
    };
    vec![effect, params]
}

fn output_summary(ctx: &Ctx<'_>, rgb: &KeyPath) -> Vec<Part> {
    let percent = |v: &Value| format!("{:.0} % bright", crate::value::as_f64(v).unwrap_or(1.0) * 100.0);
    let mut parts = vec![
        Part::of(ctx, &rgb.key("brightness"), percent, "brightness not set"),
        Part::of(ctx, &rgb.key("fps"), |v| format!("{} fps", short(v)), ""),
        Part::of(
            ctx,
            &rgb.key("off_when_idle"),
            |v| if v.as_bool() == Some(false) { "stays on when idle".to_owned() } else { "off when idle".to_owned() },
            "",
        ),
    ];
    if matches!(source_of(ctx, rgb).as_str(), "wallpaper" | "screen") {
        parts.push(Part::of(ctx, &rgb.key("sample_monitor"), |v| format!("samples monitor {}", short(v)), ""));
    }
    parts
}

fn workspace_colors_summary(ctx: &Ctx<'_>, path: &KeyPath) -> Part {
    let n = ctx.value(path).and_then(|v| v.as_array().map(Vec::len)).unwrap_or(0);
    let text = match n {
        0 => "none: no flash on a workspace switch".to_owned(),
        1 => "1 colour, flashed on a workspace switch".to_owned(),
        n => format!("{n} colours, flashed on a workspace switch"),
    };
    if n == 0 || widgets::is_unset(ctx, path) { Part::unset(text) } else { Part::set(text) }
}

fn openrgb_summary(ctx: &Ctx<'_>, openrgb: &KeyPath) -> Vec<Part> {
    vec![
        Part::of(ctx, &openrgb.key("host"), |v| format!("server {}", short(v)), "server not set"),
        Part::of(ctx, &openrgb.key("port"), |v| format!("port {}", short(v)), ""),
        Part::of(
            ctx,
            &openrgb.key("auto_add"),
            |v| if v.as_bool() == Some(false) { "only the listed devices" } else { "adds every controller" }.to_owned(),
            "",
        ),
    ]
}

/// A subpage of the Lighting page; `false` for one it does not have.
fn lighting_subpage(ui: &mut Ui, ctx: &mut Ctx<'_>, rgb: &KeyPath, sub: &Sub) -> bool {
    match sub.id {
        "effect" => effect_subpage(ui, ctx, rgb, sub),
        "output" => {
            kit::sub_header(
                ui,
                ctx,
                Page::Rgb,
                sub,
                Some("How bright the devices are, how often they change and when they turn off."),
            );
            kit::section(ui, "Output", None, |ui| generic::fields(ui, ctx, rgb, &["brightness", "fps"]));
            kit::section(ui, "When idle", None, |ui| generic::fields(ui, ctx, rgb, &["off_when_idle"]));
            kit::section(
                ui,
                "Sampled monitor",
                Some(
                    "Whose wallpaper (source \"wallpaper\") or picture (source \"screen\") the devices show. Devices \
                     that are not placed on the desktop are put on it.",
                ),
                |ui| generic::fields(ui, ctx, rgb, &["sample_monitor"]),
            );
        }
        "workspace-colors" => {
            kit::sub_header(
                ui,
                ctx,
                Page::Rgb,
                sub,
                Some("A colour per workspace, flashed on the devices when you switch to it. None: no flash."),
            );
            kit::card(ui, |ui| generic::fields(ui, ctx, rgb, &["workspace_colors"]));
        }
        "openrgb" => {
            let openrgb = rgb.key("openrgb");
            kit::sub_header(
                ui,
                ctx,
                Page::Rgb,
                sub,
                Some(
                    "The OpenRGB server of the devices with the backend OpenRGB (RAM, graphics cards and many more). A \
                     device can name a server of its own.",
                ),
            );
            kit::card(ui, |ui| generic::section(ui, ctx, &openrgb, &[]));
        }
        "more" => {
            kit::sub_header(ui, ctx, Page::Rgb, sub, Some("Settings of the lighting newer than this page."));
            if generic::section_keys(ctx, rgb, &SHOWN).is_empty() {
                widgets::hint(ui, "Every setting of the lighting has its place on this page.");
            } else {
                kit::card(ui, |ui| generic::section(ui, ctx, rgb, &SHOWN));
            }
        }
        _ => return false,
    }
    true
}

/// The effect and its parameters; with another source a note (and the values that are set
/// anyway, as not used).
fn effect_subpage(ui: &mut Ui, ctx: &mut Ctx<'_>, rgb: &KeyPath, sub: &Sub) {
    kit::sub_header(
        ui,
        ctx,
        Page::Rgb,
        sub,
        Some("The effect package the devices show with the source \"effect\", and its parameters."),
    );
    let source = source_of(ctx, rgb);
    if source != "effect" {
        kit::card(ui, |ui| {
            ui.label(format!("The effect {EFFECT_UNUSED}; the source is \"{source}\" now."));
            if kit::link(ui, "Use the effect").clicked() {
                apply_choice(ctx, rgb, Lighting::Source("effect"));
            }
        });
        generic::unused_set_fields(ui, ctx, rgb);
        return;
    }
    fx::request_packages(ui, ctx);
    let effects = ctx.live.packages.effects.clone();
    let p = rgb.key("effect");
    kit::section_at(ui, ctx, &p, "Effect", None, |ui, ctx| {
        widgets::grid(ui, "rgb-effect", |ui| {
            widgets::row(ui, ctx, &p, "Package", Some("The effect package the devices show."), |ui, ctx| {
                fx::package_combo(ui, ctx, &p, &effects, &[]);
            });
        });
    });
    let effect = ctx.value(&p).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let table = rgb.key("effect_params");
    let title = format!("Effect parameters ({effect})");
    kit::section_at(ui, ctx, &table, &title, None, |ui, ctx| {
        ui.add_enabled_ui(!ctx.locked(&table), |ui| {
            fx::params(ui, ctx, &table, effects.iter().find(|p| p.name == effect));
        });
    });
}

// ---- Devices -------------------------------------------------------------------------------

/// RGB › Devices: a tile per device, the device's subpage, the "New device" row.
pub(crate) fn devices(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let rgb = KeyPath::parse("rgb");
    request_controllers(ctx, &rgb);
    canvas::poll_devices(ui, ctx);
    let list = devices_path();
    if let Some(sub) = ctx.state.sub.clone() {
        let len = ctx.doc.own_items(&list).len();
        match sub.index().filter(|i| sub.id == DEVICE && *i < len) {
            Some(i) => {
                device_subpage(ui, ctx, &sub, i);
                return;
            }
            // Removed meanwhile (undo, a reload): the page itself.
            None => ctx.state.sub = None,
        }
    }
    kit::page_header(ui, ctx, Page::Devices, DEVICES_DESCRIPTION);
    let own = ctx.doc.own_items(&list);
    if own.is_empty() {
        widgets::help_line(
            ui,
            "No devices yet: add one below. Controllers an OpenRGB server reports are added by themselves (see \
             the OpenRGB connection on the Lighting page).",
        );
        ui.add_space(theme::GAP_XL);
    } else {
        kit::tiles(ui, |ui| {
            for (i, device) in own.iter().enumerate() {
                let summary = device_summary(ctx, device);
                let title = device_name(device, i);
                kit::open_tile(
                    ui,
                    ctx,
                    Page::Devices,
                    Sub::item(DEVICE, i.to_string()),
                    Icon::Device,
                    &title,
                    &summary,
                );
            }
        });
    }
    kit::section_title(
        ui,
        Some((&mut *ctx, &list)),
        "New device",
        Some("Choose how the device is driven first, then give it a name."),
    );
    if let Some(i) = kit::card(ui, |ui| canvas::new_device(ui, ctx)) {
        ctx.state.sub = Some(Sub::item(DEVICE, i.to_string()));
    }
    widgets::appended_note(ui, ctx, &list, |v| generic::element_title(v, 0));
    ui.add_space(theme::GAP_XL);
    ui.horizontal(|ui| {
        if kit::link(ui, s::PAGE_DEVICE_LAYOUT).clicked() {
            ctx.act(Action::Open(Page::DeviceLayout, None));
        }
        ui.label(RichText::new("place the devices around the monitors").color(theme::palette().weak));
    });
}

/// The summary on a device's tile: its backend, "not driven" when it is switched off, and its
/// live status (the coloured dot and the status in words).
fn device_summary(ctx: &Ctx<'_>, device: &Value) -> Vec<Part> {
    let backend = device.get("backend").and_then(Value::as_str).and_then(RgbBackend::from_name);
    let mut parts = vec![match backend {
        Some(b) => Part::set(b.label()),
        None => Part::unset("no backend"),
    }];
    if device.get("enabled").and_then(Value::as_bool) == Some(false) {
        parts.push(Part::set("not driven"));
    }
    let now = tessera_rgb::now_ms();
    match canvas::live_device(ctx, device) {
        Some(live) => {
            let view = rgb_status::view(Some(&live), now);
            match view.level {
                Some(level) => {
                    let (sign, color) = rgb_status::mark(level);
                    parts.push(Part::status(sign, color, view.title));
                }
                None => parts.push(Part::unset(view.title)),
            }
        }
        None => parts.push(Part::unset("no status")),
    }
    parts
}

/// The subpage of device `index`: which one of how many, its "⋯" menu (move, remove) and its
/// editor.
fn device_subpage(ui: &mut Ui, ctx: &mut Ctx<'_>, sub: &Sub, index: usize) {
    let list = devices_path();
    let own = ctx.doc.own_items(&list);
    let len = own.len();
    let backend = own.get(index).and_then(|d| d.get("backend")).and_then(Value::as_str).and_then(RgbBackend::from_name);
    kit::sub_header(ui, ctx, Page::Devices, sub, backend.map(canvas::backend_hint));
    let locked = ctx.locked(&list);
    let op = ui
        .horizontal(|ui| {
            ui.label(RichText::new(format!("Device {} of {len}", index + 1)).color(theme::palette().weak));
            ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                let items = widgets::element_items(index, len, "Remove this device");
                ui.add_enabled_ui(!locked, |ui| widgets::menu(ui, &items)).inner
            })
            .inner
        })
        .inner;
    if let Some(op) = op {
        widgets::apply_element_op(ctx, &list, index, op);
        ctx.state.sub = match op {
            widgets::ElementOp::Up => Some(Sub::item(DEVICE, (index - 1).to_string())),
            widgets::ElementOp::Down => Some(Sub::item(DEVICE, (index + 1).to_string())),
            widgets::ElementOp::Remove => None,
        };
        return;
    }
    canvas::device_editor(ui, ctx, index);
}

// ---- Device layout -------------------------------------------------------------------------

/// RGB › Device layout: the devices on the canvas of the monitors.
pub(crate) fn device_layout(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    kit::page_header(ui, ctx, Page::DeviceLayout, DEVICE_LAYOUT_DESCRIPTION);
    canvas::editor(ui, ctx);
}

/// Asks the FX service once for the OpenRGB controllers it found (the `match` of OpenRGB
/// devices offers them) when a device uses OpenRGB and nothing asked yet.
fn request_controllers(ctx: &mut Ctx<'_>, rgb: &KeyPath) {
    let devices = ctx.value(&rgb.key("devices")).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let openrgb = devices.iter().any(|d| d.get("backend").and_then(Value::as_str) == Some(RgbBackend::Openrgb.name()));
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
    use crate::device_layout::{Fetched, LiveData, LiveDevice};
    use crate::packages::{Package, Packages, ParamSpec, ParamType};
    use crate::ui::test_support::{click, doc, drawn_texts, frame, render, shapes, shows, shows_part, themed};
    use crate::ui::widgets::{Live, UiState};

    /// An effect "pulse" with two parameters.
    fn live() -> Live {
        let spec = |id: &str| ParamSpec {
            id: id.into(),
            ty: ParamType::Float,
            default: None,
            min: Some(0.0),
            max: Some(1.0),
            step: None,
            label: String::new(),
            description: String::new(),
        };
        let pulse = Package {
            name: "pulse".into(),
            description: String::new(),
            params: vec![spec("speed"), spec("count")],
            error: None,
        };
        Live {
            packages: Packages { wallpapers: Vec::new(), effects: vec![pulse], from_service: true },
            packages_loaded: true,
            ..Live::default()
        }
    }

    const DEVICES: &str = "[rgb]\nenabled = true\nsource = \"wallpaper\"\n\
        [[rgb.devices]]\nname = \"cooler\"\nbackend = \"corsair-hydro\"\nmatch = \"1b1c:0c17\"\nhost = \"10.0.0.9\"\n\
        [[rgb.devices]]\nname = \"board\"\nbackend = \"gigabyte-fusion2\"\nzone = \"d_led1\"\nled_count = 30\n\
        [[rgb.devices]]\nname = \"strip\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\nposition = [0, 1100]\nsize = [800, 40]\n\
        [[rgb.devices]]\nname = \"ram\"\nbackend = \"openrgb\"\nenabled = false\n\
        [[rgb.devices]]\nname = \"kbd\"\nbackend = \"qmk\"\nlayout = \"custom\"\nleds = [[0.1, 0.5]]\n";

    fn with_status(devices: Vec<LiveDevice>) -> Live {
        Live {
            rgb: Some(Fetched { live: Ok(LiveData { devices, ..LiveData::default() }), local_monitors: Vec::new() }),
            ..Live::default()
        }
    }

    fn device(name: &str, backend: RgbBackend, state: &str, problem: Option<tessera_rgb::Problem>) -> LiveDevice {
        LiveDevice {
            name: name.into(),
            backend,
            state: state.into(),
            led_count: Some(4),
            geometry: None,
            error: problem.map(|_| "no cooler found".to_owned()),
            controller: None,
            problem,
            // A device with a connection has the time of its state (only those can be retried).
            activity: tessera_rgb::Activity {
                since: (state != "disabled").then_some(1),
                ..tessera_rgb::Activity::default()
            },
        }
    }

    /// Every key of `[rgb]` maps to the subpage that shows it; the quick choice's keys and the
    /// devices list to the page itself; a device's keys to its subpage (only for devices of the
    /// file); a key no subpage names to "More options".
    #[test]
    fn keys_open_their_subpage() {
        let d = doc(DEVICES);
        let at = |page: Page, p: &str| page.locate(&KeyPath::parse(p), &d);
        assert_eq!(at(Page::Rgb, "rgb.enabled"), None);
        assert_eq!(at(Page::Rgb, "rgb.source"), None);
        assert_eq!(at(Page::Rgb, "rgb.effect"), Some(Sub::of("effect")));
        assert_eq!(at(Page::Rgb, "rgb.effect_params.speed"), Some(Sub::of("effect")));
        for k in ["brightness", "fps", "off_when_idle", "sample_monitor"] {
            assert_eq!(at(Page::Rgb, &format!("rgb.{k}")), Some(Sub::of("output")), "{k}");
        }
        assert_eq!(at(Page::Rgb, "rgb.workspace_colors[2]"), Some(Sub::of("workspace-colors")));
        assert_eq!(at(Page::Rgb, "rgb.openrgb.port"), Some(Sub::of("openrgb")));
        assert_eq!(at(Page::Rgb, "rgb.future_key"), Some(Sub::of("more")));
        assert_eq!(at(Page::Devices, "rgb.devices"), None);
        assert_eq!(at(Page::Devices, "rgb.devices[2].host"), Some(Sub::item(DEVICE, "2")));
        assert_eq!(at(Page::Devices, "rgb.devices[0]"), Some(Sub::item(DEVICE, "0")));
        assert_eq!(at(Page::Devices, "rgb.devices[9].host"), None, "not a device of the file");
        assert_eq!(Page::for_path(&KeyPath::parse("rgb.devices[2].host")), Page::Devices);
        assert_eq!(Page::Devices.sub_title(&Sub::item(DEVICE, "2"), &d), "strip");
        assert_eq!(Page::Rgb.sub_title(&Sub::of("effect"), &d), TITLE_EFFECT);
        let unnamed = doc("[[rgb.devices]]\nbackend = \"wled\"\n");
        assert_eq!(Page::Devices.sub_title(&Sub::item(DEVICE, "0"), &unnamed), "Device 1");
        // Every key of `[rgb]` in the schema is shown by the page or one of its subpages.
        let schema = crate::schema::Schema::new(crate::backend::config::schema_json());
        let Some(crate::schema::Kind::Object { fields, .. }) =
            schema.node_at(&KeyPath::parse("rgb"), None).map(|n| n.non_null().kind())
        else {
            panic!("[rgb] is a table");
        };
        for (name, _) in &fields {
            assert!(SHOWN.contains(name), "rgb.{name} is on More options only: name it in SHOWN and give it a place");
        }
    }

    /// The quick choice writes `enabled` and `source` in one undo step and shows what the file
    /// says; `source = "off"` is none of them and stays selectable in the field below.
    #[test]
    fn the_quick_choice_writes_enabled_and_source() {
        let mut d = doc("");
        let live = Live::default();
        let mut state = UiState::default();
        let rgb = KeyPath::parse("rgb");
        {
            let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
            assert_eq!(current_choice(&ctx, &rgb), Some(Lighting::Off));
            apply_choice(&mut ctx, &rgb, Lighting::Source("screen"));
            assert_eq!(current_choice(&ctx, &rgb), Some(Lighting::Source("screen")));
        }
        assert_eq!(d.user_value(&rgb.key("enabled")).and_then(Value::as_bool), Some(true));
        assert_eq!(d.user_value(&rgb.key("source")).and_then(Value::as_str), Some("screen"));
        assert!(d.undo(), "one step");
        assert!(d.user_value(&rgb.key("enabled")).is_none() && d.user_value(&rgb.key("source")).is_none());
        {
            let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
            apply_choice(&mut ctx, &rgb, Lighting::Source("effect"));
        }
        assert!(d.user_value(&rgb.key("source")).is_none(), "the default source is not written");
        let mut off = doc("[rgb]\nenabled = true\nsource = \"off\"\n");
        let ctx = Ctx { doc: &mut off, state: &mut state, live: &live };
        assert_eq!(current_choice(&ctx, &rgb), None);
        let texts = render(&mut off, &mut UiState::default(), &live, rgb_page_rgb);
        assert!(shows(&texts, "Off") && shows(&texts, "Screen") && shows(&texts, "off"), "{texts:?}");
        assert!(!off.is_dirty());

        // A click on the tile "Screen" chooses it.
        let mut d = doc("");
        let egui_ctx = themed(eframe::egui::Theme::Dark);
        let mut state = UiState::default();
        let draw = |events, d: &mut Document, state: &mut UiState| {
            frame(&egui_ctx, events, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                rgb_page_rgb(ui, &mut ctx);
            })
        };
        let out = draw(Vec::new(), &mut d, &mut state);
        let at = drawn_texts(&out).into_iter().find(|(t, _, _)| t == "Screen").map(|(_, _, r)| r.center()).unwrap();
        let [press, release] = click(at);
        draw(press, &mut d, &mut state);
        draw(release, &mut d, &mut state);
        assert_eq!(d.user_value(&rgb.key("source")).and_then(Value::as_str), Some("screen"));
        assert_eq!(d.user_value(&rgb.key("enabled")).and_then(Value::as_bool), Some(true));
    }

    fn rgb_page_rgb(ui: &mut Ui, ctx: &mut Ctx<'_>) {
        rgb(ui, ctx);
    }

    /// The summaries of the tiles mark values that are not set, and the effect's tile says that
    /// it applies only with the source "effect".
    #[test]
    fn summaries_mark_unset_parts() {
        let mut d = doc("");
        let mut state = UiState::default();
        let live = Live::default();
        let rgb = KeyPath::parse("rgb");
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let output = output_summary(&ctx, &rgb);
        assert!(output.iter().all(|p| p.unset), "{output:?}");
        assert_eq!(output[0].text, "100 % bright");
        let effect = effect_summary(&ctx, &rgb);
        assert!(effect[0].unset && effect[1].unset, "{effect:?}");
        assert!(workspace_colors_summary(&ctx, &rgb.key("workspace_colors")).unset);
        assert!(openrgb_summary(&ctx, &rgb.key("openrgb")).iter().all(|p| p.unset));
        let mut d = doc("[rgb]\nbrightness = 0.5\nsource = \"screen\"\nworkspace_colors = [\"#ff0000\"]\n\
             [rgb.openrgb]\nhost = \"10.0.0.5\"\n");
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let output = output_summary(&ctx, &rgb);
        assert!(!output[0].unset && output[0].text == "50 % bright" && output[1].unset, "{output:?}");
        assert_eq!(output.last().map(|p| p.text.as_str()), Some("samples monitor 0"), "only for screen/wallpaper");
        let effect = effect_summary(&ctx, &rgb);
        assert_eq!(effect[1].text, EFFECT_UNUSED);
        assert!(!workspace_colors_summary(&ctx, &rgb.key("workspace_colors")).unset);
        let openrgb = openrgb_summary(&ctx, &rgb.key("openrgb"));
        assert!(!openrgb[0].unset && openrgb[0].text == "server 10.0.0.5" && openrgb[1].unset);
        let texts = render(&mut d, &mut UiState::default(), &live, rgb_page_rgb);
        for title in [TITLE_EFFECT, TITLE_OUTPUT, TITLE_WORKSPACE_COLORS, TITLE_OPENRGB] {
            assert!(shows(&texts, title), "{title}: {texts:?}");
        }
        assert!(shows_part(&texts, EFFECT_UNUSED), "{texts:?}");
        assert!(!d.is_dirty());
    }

    /// C14/C5: the effect and its parameters only with the source "effect" (else a note, and the
    /// values set anyway as not used); a device that uses OpenRGB asks the FX service for its
    /// controllers once.
    #[test]
    fn the_effect_subpage_shows_what_applies() {
        let live = live();
        let effect = || UiState { sub: Some(Sub::of("effect")), ..UiState::default() };
        let mut d = doc("[rgb]\nsource = \"wallpaper\"\neffect = \"pulse\"\n");
        let mut state = effect();
        let texts = render(&mut d, &mut state, &live, rgb);
        assert!(!shows_part(&texts, "Effect parameters") && shows_part(&texts, EFFECT_UNUSED), "{texts:?}");
        assert!(shows(&texts, s::NOT_USED), "the effect set anyway is listed as not used: {texts:?}");
        assert!(state.actions.iter().all(|a| !is_preview(a)), "no OpenRGB device: nothing asked");
        let mut d = doc("[rgb]\neffect = \"pulse\"\n[[rgb.devices]]\nname = \"ram\"\nbackend = \"openrgb\"\n");
        let mut state = effect();
        let texts = render(&mut d, &mut state, &live, rgb);
        assert!(shows_part(&texts, "Effect parameters (pulse)") && shows(&texts, TITLE_EFFECT), "{texts:?}");
        assert_eq!(state.actions.iter().filter(|a| is_preview(a)).count(), 1, "asked once");
        let pending = Live { rgb_pending: true, ..live };
        let mut state = UiState::default();
        render(&mut d, &mut state, &pending, rgb);
        assert!(state.actions.iter().all(|a| !is_preview(a)), "not while the FX service is asked");
        assert!(!d.is_dirty());
    }

    /// The Devices page: a tile per device with its backend and live status (the dot in the
    /// colour of the status), and the "New device" row; every device's subpage draws its editor
    /// and changes nothing.
    #[test]
    fn devices_have_tiles_and_subpages() {
        let live = with_status(vec![device(
            "cooler",
            RgbBackend::CorsairHydro,
            "failed",
            Some(tessera_rgb::Problem::NotFound),
        )]);
        let mut d = doc(DEVICES);
        let texts = render(&mut d, &mut UiState::default(), &live, devices);
        for name in ["cooler", "board", "strip", "ram", "kbd"] {
            assert!(shows(&texts, name), "{name}: {texts:?}");
        }
        assert!(shows_part(&texts, "Corsair Hydro · ● Not found"), "{texts:?}");
        assert!(shows(&texts, "OpenRGB · not driven · no status"), "{texts:?}");
        assert!(shows(&texts, "New device") && shows(&texts, "Add device"), "{texts:?}");
        assert!(!d.is_dirty());
        // The dot in the status colour.
        let egui_ctx = themed(eframe::egui::Theme::Dark);
        let mut state = UiState::default();
        let out = frame(&egui_ctx, Vec::new(), |ui| {
            let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
            devices(ui, &mut ctx);
        });
        let (_, color, _) = drawn_texts(&out).into_iter().find(|(t, _, _)| t.starts_with("Corsair Hydro · ●")).unwrap();
        assert_eq!(color, theme::DARK.weak, "the backend in the secondary colour");
        let error = shapes(&out).into_iter().any(|s| match s {
            eframe::egui::Shape::Text(t) => {
                t.galley.text().starts_with("Corsair Hydro")
                    && t.galley.job.sections.iter().any(|s| s.format.color == theme::DARK.error)
            }
            _ => false,
        });
        assert!(error, "the dot in the error colour");
        for text in [DEVICES, "[[rgb.devices]]\nbackend = \"razer\"\n", "[[rgb.devices]]\nname = \"x\"\n"] {
            let mut d = doc(text);
            let n = d.own_items(&devices_path()).len();
            for i in 0..n {
                let sub = Sub::item(DEVICE, i.to_string());
                let mut state = UiState { sub: Some(sub.clone()), ..UiState::default() };
                let texts = render(&mut d, &mut state, &live, devices);
                assert!(!d.is_dirty(), "{text} {i}: rendering changes nothing");
                assert!(shows(&texts, &Page::Devices.sub_title(&sub, &d)), "{i}: {texts:?}");
                assert!(shows(&texts, "Status") && shows(&texts, "Connection"), "{i}: {texts:?}");
                assert_eq!(state.sub, Some(sub), "stays open");
            }
        }
        // The cooler: its USB device, the host of another backend as not used, the status with
        // "Retry now".
        let mut state = UiState { sub: Some(Sub::item(DEVICE, "0")), ..UiState::default() };
        let texts = render(&mut d, &mut state, &live, devices);
        assert!(shows(&texts, "USB device") && shows(&texts, "Retry now"), "{texts:?}");
        assert!(shows(&texts, s::NOT_USED) && shows(&texts, "Not used by Corsair Hydro devices"), "{texts:?}");
        // The keyboard: its custom LED positions and the layout file.
        let mut state = UiState { sub: Some(Sub::item(DEVICE, "4")), ..UiState::default() };
        let texts = render(&mut d, &mut state, &live, devices);
        assert!(shows(&texts, "Layout file") && shows(&texts, "Browse…"), "{texts:?}");
        // A subpage of a device that is gone closes.
        let mut state = UiState { sub: Some(Sub::item(DEVICE, "9")), ..UiState::default() };
        let texts = render(&mut d, &mut state, &live, devices);
        assert!(state.sub.is_none() && shows(&texts, "New device"), "{texts:?}");
        assert!(!d.is_dirty());
    }

    /// "Add device" adds the device with the chosen backend and opens its subpage; Remove in its
    /// menu closes it.
    #[test]
    fn a_new_device_opens_its_subpage() {
        let mut d = doc("");
        let live = Live::default();
        let egui_ctx = themed(eframe::egui::Theme::Dark);
        let mut state = UiState::default();
        let draw = |events, d: &mut Document, state: &mut UiState| {
            frame(&egui_ctx, events, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live: &live };
                devices(ui, &mut ctx);
            })
        };
        let out = draw(Vec::new(), &mut d, &mut state);
        let at = drawn_texts(&out).into_iter().find(|(t, _, _)| t == "Add device").map(|(_, _, r)| r.center()).unwrap();
        let [press, release] = click(at);
        draw(press, &mut d, &mut state);
        draw(release, &mut d, &mut state);
        assert_eq!(d.own_items(&devices_path()).len(), 1);
        assert_eq!(state.sub, Some(Sub::item(DEVICE, "0")), "the new device opens");
        let texts = render(&mut d, &mut state, &live, devices);
        assert!(shows(&texts, "OpenRGB") && shows(&texts, "Device 1 of 1"), "{texts:?}");
    }

    /// "Retry now" on a device's subpage asks the FX service to try that device again.
    #[test]
    fn retry_now_on_the_subpage() {
        let live = with_status(vec![device(
            "cooler",
            RgbBackend::CorsairHydro,
            "failed",
            Some(tessera_rgb::Problem::NotFound),
        )]);
        let mut d = doc(DEVICES);
        let egui_ctx = themed(eframe::egui::Theme::Dark);
        let mut state = UiState { sub: Some(Sub::item(DEVICE, "0")), ..UiState::default() };
        let mut draw = |events, state: &mut UiState| {
            frame(&egui_ctx, events, |ui| {
                let mut ctx = Ctx { doc: &mut d, state: &mut *state, live: &live };
                devices(ui, &mut ctx);
            })
        };
        let out = draw(Vec::new(), &mut state);
        let at = drawn_texts(&out).into_iter().find(|(t, _, _)| t == "Retry now").map(|(_, _, r)| r.center()).unwrap();
        let [press, release] = click(at);
        draw(press, &mut state);
        draw(release, &mut state);
        assert!(
            state.actions.iter().any(|a| matches!(a, Action::Job(Job::RgbRetry { device: Some(n) }) if n == "cooler")),
            "{:?}",
            state.actions
        );
    }

    /// The Lighting subpages and the Device layout page render without changes; the canvas
    /// draws in the palette (no colours of its own).
    #[test]
    fn subpages_and_the_canvas_render_without_changes() {
        for text in ["", DEVICES] {
            for def in RGB_SUBPAGES {
                let mut d = doc(text);
                let mut state = UiState { sub: Some(def.sub()), ..UiState::default() };
                let texts = render(&mut d, &mut state, &live(), rgb);
                assert!(shows(&texts, def.title) && !d.is_dirty(), "{}: {texts:?}", def.id);
            }
            let mut d = doc(text);
            let texts = render(&mut d, &mut UiState::default(), &Live::default(), device_layout);
            assert!(shows(&texts, s::PAGE_DEVICE_LAYOUT) && !d.is_dirty(), "{texts:?}");
        }
        for (theme, palette) in [(eframe::egui::Theme::Dark, theme::DARK), (eframe::egui::Theme::Light, theme::LIGHT)] {
            let egui_ctx = themed(theme);
            let mut d = doc(DEVICES);
            let mut state = UiState::default();
            let live = Live::default();
            let mut out = None;
            for _ in 0..2 {
                out = Some(frame(&egui_ctx, Vec::new(), |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    device_layout(ui, &mut ctx);
                }));
            }
            let texts = drawn_texts(&out.unwrap());
            let strip = texts.iter().find(|(t, _, _)| t == "strip").map(|(_, c, _)| *c);
            assert_eq!(strip, Some(palette.text), "{theme:?}: device names in the text colour");
            assert!(!d.is_dirty());
        }
    }
}
