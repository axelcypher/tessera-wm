//! The navigation of the window: the areas (the tabs of the title bar), their pages (the second
//! row of tabs) and the subpages of a page (opened by its tiles, shown with a breadcrumb), and
//! the simple pages that are mostly generic.
//!
//! Every setting belongs to exactly one page ([`Page::for_path`]) and, below it, to at most one
//! subpage ([`Page::locate`]), so that the search, the problem list and links open the place
//! that shows it.

use eframe::egui::{RichText, Ui};

use crate::document::Document;
use crate::keypath::KeyPath;
use crate::strings as s;

use super::generic;
use super::kit;
use super::theme;
use super::widgets::{self, Action, Ctx};
use crate::worker::Job;

/// An area of the settings: a tab of the title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Area {
    Windows,
    Look,
    Rgb,
    System,
    File,
}

impl Area {
    pub(crate) const ALL: [Self; 5] = [Self::Windows, Self::Look, Self::Rgb, Self::System, Self::File];

    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Windows => s::AREA_WINDOWS,
            Self::Look => s::AREA_LOOK,
            Self::Rgb => s::AREA_RGB,
            Self::System => s::AREA_SYSTEM,
            Self::File => s::AREA_FILE,
        }
    }

    /// The pages of the area, in the order of their tabs.
    pub(crate) const fn pages(self) -> &'static [Page] {
        match self {
            Self::Windows => &[Page::General, Page::Layout, Page::Monitors, Page::Rules, Page::Hotkeys],
            Self::Look => &[Page::Appearance, Page::Bar, Page::Wallpaper],
            Self::Rgb => &[Page::Rgb, Page::Devices, Page::DeviceLayout],
            Self::System => &[Page::Daemon, Page::Updates, Page::Credentials],
            Self::File => &[Page::All, Page::Advanced, Page::Other],
        }
    }
}

/// A page: a tab of the second row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    General,
    Layout,
    Monitors,
    Rules,
    Hotkeys,
    Appearance,
    Bar,
    Wallpaper,
    /// RGB › Lighting.
    Rgb,
    /// RGB › Devices.
    Devices,
    /// RGB › Device layout (the canvas).
    DeviceLayout,
    /// System › Tessera (the daemon).
    Daemon,
    Updates,
    /// System › Credentials (the Credential Manager entries Tessera reads).
    Credentials,
    All,
    /// File › Text editor.
    Advanced,
    Other,
}

/// A subpage of a page, opened by one of its tiles: `id` names it, `item` says which element
/// it shows when there are several of the kind (a device, a monitor entry, a binding mode).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Sub {
    pub id: &'static str,
    pub item: Option<String>,
}

impl Sub {
    /// A subpage of which there is only one.
    pub(crate) const fn of(id: &'static str) -> Self {
        Self { id, item: None }
    }

    /// The subpage of one element (`item`).
    pub(crate) fn item(id: &'static str, item: impl Into<String>) -> Self {
        Self { id, item: Some(item.into()) }
    }

    /// The element of a subpage that shows one element of a list: its index.
    pub(crate) fn index(&self) -> Option<usize> {
        self.item.as_deref().and_then(|i| i.parse().ok())
    }
}

/// A subpage of which there is only one: its id, its title (the breadcrumb, the search) and the
/// settings it shows, as key paths (a key path covers everything inside it; the longest match
/// wins, so a subpage can take one key out of a table another one shows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SubDef {
    pub id: &'static str,
    pub title: &'static str,
    pub keys: &'static [&'static str],
}

impl SubDef {
    pub(crate) const fn sub(&self) -> Sub {
        Sub::of(self.id)
    }
}

/// The subpage of `defs` that shows `path` (the longest key path that contains it).
pub(crate) fn locate_in(defs: &[SubDef], path: &KeyPath) -> Option<Sub> {
    defs.iter()
        .flat_map(|d| d.keys.iter().map(move |k| (d, KeyPath::parse(k))))
        .filter(|(_, k)| path.starts_with(k))
        .max_by_key(|(_, k)| k.to_string().len())
        .map(|(d, _)| d.sub())
}

impl Page {
    pub(crate) const ALL: [Self; 17] = [
        Self::General,
        Self::Layout,
        Self::Monitors,
        Self::Rules,
        Self::Hotkeys,
        Self::Appearance,
        Self::Bar,
        Self::Wallpaper,
        Self::Rgb,
        Self::Devices,
        Self::DeviceLayout,
        Self::Daemon,
        Self::Updates,
        Self::Credentials,
        Self::All,
        Self::Advanced,
        Self::Other,
    ];

    /// The title of the page (its header).
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::General => s::PAGE_GENERAL,
            Self::Layout => s::PAGE_LAYOUT,
            Self::Monitors => s::PAGE_MONITORS,
            Self::Rules => s::PAGE_RULES,
            Self::Hotkeys => s::PAGE_HOTKEYS,
            Self::Appearance => s::PAGE_APPEARANCE,
            Self::Bar => s::PAGE_BAR,
            Self::Wallpaper => s::PAGE_WALLPAPER,
            Self::Rgb => s::PAGE_RGB,
            Self::Devices => s::PAGE_DEVICES,
            Self::DeviceLayout => s::PAGE_DEVICE_LAYOUT,
            Self::Daemon => s::PAGE_DAEMON,
            Self::Updates => s::PAGE_UPDATES,
            Self::Credentials => s::PAGE_CREDENTIALS,
            Self::Other => s::PAGE_OTHER,
            Self::All => s::PAGE_ALL,
            Self::Advanced => s::PAGE_ADVANCED,
        }
    }

    /// The label of the page's tab (shorter where the title is long).
    pub(crate) const fn tab(self) -> &'static str {
        match self {
            Self::Monitors => s::TAB_MONITORS,
            _ => self.title(),
        }
    }

    /// The area the page belongs to.
    pub(crate) fn area(self) -> Area {
        Area::ALL.into_iter().find(|a| a.pages().contains(&self)).unwrap_or(Area::File)
    }

    /// The command line name (`--page`).
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Layout => "layout",
            Self::Monitors => "monitors",
            Self::Rules => "rules",
            Self::Hotkeys => "hotkeys",
            Self::Appearance => "appearance",
            Self::Bar => "bar",
            Self::Wallpaper => "wallpaper",
            Self::Rgb => "rgb",
            Self::Devices => "devices",
            Self::DeviceLayout => "device-layout",
            Self::Daemon => "daemon",
            Self::Updates => "updates",
            Self::Credentials => "credentials",
            Self::Other => "other",
            Self::All => "all",
            Self::Advanced => "advanced",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(name.trim()))
    }

    /// Pages that use the whole width of the window (lists with a detail beside them, canvases,
    /// the text editor); the others keep their content narrower, so that lines stay readable.
    pub(crate) const fn wide(self) -> bool {
        matches!(self, Self::Rules | Self::DeviceLayout | Self::Advanced | Self::Wallpaper)
    }

    /// More words the search finds this page by.
    pub(crate) const fn keywords(self) -> &'static str {
        match self {
            Self::General => "focus mouse new windows floating hiding behaviour",
            Self::Layout => "gaps padding layout bsp columns rows scrolling scratchpad",
            Self::Monitors => "displays screens workspaces",
            Self::Rules => "rules placement float tile manage ignore applications windows community groups",
            Self::Hotkeys => "keyboard shortcuts bindings keys commands modes",
            Self::Appearance => "borders colours colors transparency animation stackbar tabs",
            Self::Bar => "status bar widgets clock tray",
            Self::Wallpaper => {
                "animated wallpapers shaders scenes parallax layers images desktop icons transparent hide"
            }
            Self::Rgb => "keyboard mouse lighting effects openrgb brightness",
            Self::Devices => "rgb lighting devices keyboard mouse cooler mainboard openrgb wled qmk",
            Self::DeviceLayout => "rgb canvas arrange position devices wallpaper",
            Self::Daemon => "logs logging session tray icon startup autostart sign in login boot notifications daemon",
            Self::Updates => "updates new version upgrade release prerelease channel",
            Self::Credentials => {
                "credentials credential manager vault castellan secrets tokens passwords api keys sign in"
            }
            Self::Other => "newer settings",
            Self::All => "every key schema",
            Self::Advanced => "text editor toml file raw",
        }
    }

    /// The top level sections edited on this page.
    pub(crate) const fn sections(self) -> &'static [&'static str] {
        match self {
            Self::General => &["general"],
            Self::Layout => &["layout", "layouts", "scratchpad"],
            Self::Monitors => &["monitors"],
            Self::Rules => &["rules", "community_rules"],
            Self::Hotkeys => &["hotkeys"],
            Self::Appearance => &["border", "transparency", "animation", "stackbar"],
            Self::Bar => &["bar"],
            Self::Wallpaper => &["wallpaper", "desktop_icons"],
            Self::Rgb => &["rgb"],
            Self::Daemon => &["daemon"],
            Self::Updates => &["update"],
            Self::Devices | Self::DeviceLayout | Self::Credentials | Self::Other | Self::All => &[],
            Self::Advanced => &[""],
        }
    }

    /// The page that edits `path`.
    pub(crate) fn for_path(path: &KeyPath) -> Self {
        let section = path.section().unwrap_or("");
        let under = |prefix: &str| path.starts_with(&KeyPath::parse(prefix));
        if under("general.default_workspaces") {
            return Self::Monitors;
        }
        if under("rgb.devices") {
            return Self::Devices;
        }
        Self::ALL.into_iter().find(|p| p.sections().contains(&section)).unwrap_or(Self::Other)
    }

    /// The subpages of which there is only one, with the settings they show.
    pub(crate) fn subpages(self) -> &'static [SubDef] {
        match self {
            Self::General => GENERAL_SUBPAGES,
            Self::Layout => LAYOUT_SUBPAGES,
            Self::Monitors => super::monitors::SUBPAGES,
            Self::Rules => super::rules_page::SUBPAGES,
            Self::Hotkeys => super::hotkeys_page::SUBPAGES,
            Self::Appearance => APPEARANCE_SUBPAGES,
            Self::Bar => super::bar::SUBPAGES,
            Self::Wallpaper => super::fx::WALLPAPER_SUBPAGES,
            Self::Rgb => super::fx::RGB_SUBPAGES,
            Self::Daemon => DAEMON_SUBPAGES,
            // The Devices page has a subpage per device only (`rgb_locate`).
            Self::Devices
            | Self::DeviceLayout
            | Self::Updates
            | Self::Credentials
            | Self::All
            | Self::Advanced
            | Self::Other => &[],
        }
    }

    /// The subpage of this page that shows `path` (`None`: the page itself): a subpage of a list
    /// element (a device, a monitor entry) if the page has one for it, else the static subpage
    /// with the longest key path that contains `path`.
    pub(crate) fn locate(self, path: &KeyPath, doc: &Document) -> Option<Sub> {
        if self.main_keys().iter().any(|k| path.starts_with(&KeyPath::parse(k))) {
            return None;
        }
        let element = match self {
            Self::General => locate_group(&GENERAL_GROUPS, "general", path),
            Self::Daemon => locate_group(&DAEMON_GROUPS, "daemon", path),
            Self::Monitors => super::monitors::locate(path, doc),
            Self::Rules => super::rules_page::locate(path, doc),
            Self::Hotkeys => super::hotkeys_page::locate(path, doc),
            Self::Bar => super::bar::locate(path, doc),
            Self::Wallpaper => super::fx::wallpaper_locate(path, doc),
            Self::Rgb | Self::Devices => super::fx::rgb_locate(path, doc),
            _ => None,
        };
        element.or_else(|| locate_in(self.subpages(), path))
    }

    /// Settings the page itself shows (its quick choice) although a subpage takes the rest of
    /// their table.
    const fn main_keys(self) -> &'static [&'static str] {
        match self {
            Self::Layout => &["layout.default"],
            _ => &[],
        }
    }

    /// The title of a subpage of this page (the last part of its breadcrumb).
    pub(crate) fn sub_title(self, sub: &Sub, doc: &Document) -> String {
        let element = match self {
            Self::Monitors => super::monitors::sub_title(sub, doc),
            Self::Rules => super::rules_page::sub_title(sub, doc),
            Self::Hotkeys => super::hotkeys_page::sub_title(sub, doc),
            Self::Bar => super::bar::sub_title(sub, doc),
            Self::Wallpaper => super::fx::wallpaper_sub_title(sub, doc),
            Self::Rgb | Self::Devices => super::fx::rgb_sub_title(sub, doc),
            _ => None,
        };
        element.unwrap_or_else(|| {
            self.subpages()
                .iter()
                .find(|d| d.id == sub.id)
                .map_or_else(|| sub.item.clone().unwrap_or_else(|| sub.id.to_owned()), |d| d.title.to_owned())
        })
    }
}

/// Top level sections of the schema that no dedicated page covers (future keys).
pub(crate) fn uncovered_sections(ctx: &Ctx<'_>) -> Vec<String> {
    all_sections(ctx)
        .into_iter()
        .filter(|name| !Page::ALL.iter().any(|p| p.sections().contains(&name.as_str())))
        .collect()
}

/// All top level sections in declaration order.
pub(crate) fn all_sections(ctx: &Ctx<'_>) -> Vec<String> {
    let schema = ctx.doc.schema_arc();
    let names: Vec<&str> = match schema.root().kind() {
        crate::schema::Kind::Object { fields, .. } => fields.iter().map(|(n, _)| *n).collect(),
        _ => Vec::new(),
    };
    ctx.doc.field_order(&KeyPath::root(), &names)
}

/// A group of settings of a page: the id of its subpage, its title, explanation and keys (of
/// the page's table).
pub(crate) struct Group {
    pub id: &'static str,
    pub title: &'static str,
    pub intro: Option<&'static str>,
    pub keys: &'static [&'static str],
}

/// The General page in groups, each a subpage. Keys of `[general]` that no group lists (rarely
/// changed or newer settings) are on the subpage "More options".
pub(crate) const GENERAL_GROUPS: [Group; 4] = [
    Group {
        id: "focus",
        title: "Focus and mouse",
        intro: None,
        keys: &["focus_follows_mouse", "mouse_follows_focus", "follow_activation", "workspace_back_and_forth"],
    },
    Group {
        id: "new-windows",
        title: "New windows",
        intro: Some("Where windows go that no rule places."),
        keys: &["new_window", "new_window_position", "new_window_monitor"],
    },
    Group { id: "floating", title: "Floating windows", intro: None, keys: &["float_non_resizable", "float_override"] },
    Group {
        id: "moving",
        title: "Moving, resizing and hiding",
        intro: None,
        keys: &["cross_monitor_move", "resize_delta", "window_hiding"],
    },
];

/// The subpages of the General page: one per group of [`GENERAL_GROUPS`] (which decide where a
/// key is, see [`locate_group`]) and "More options" for every other key of `[general]`.
const GENERAL_SUBPAGES: &[SubDef] = &[
    SubDef { id: "focus", title: "Focus and mouse", keys: &[] },
    SubDef { id: "new-windows", title: "New windows", keys: &[] },
    SubDef { id: "floating", title: "Floating windows", keys: &[] },
    SubDef { id: "moving", title: "Moving, resizing and hiding", keys: &[] },
    SubDef { id: "more", title: s::MORE_OPTIONS, keys: &[] },
];

/// The subpage of a page in groups that shows `path`, a setting of the table `table`: the group
/// that lists its key, else "More options" (`None` for the table itself).
fn locate_group(groups: &[Group], table: &str, path: &KeyPath) -> Option<Sub> {
    let text = path.to_string();
    let rest = text.strip_prefix(table)?.strip_prefix('.')?;
    let key = &rest[..rest.find(['.', '[']).unwrap_or(rest.len())];
    let group = groups.iter().find(|g| g.keys.contains(&key));
    Some(Sub::of(group.map_or("more", |g| g.id)))
}

/// Keys of `[general]` edited on another page.
const GENERAL_ELSEWHERE: [&str; 1] = ["default_workspaces"];

/// The short text of a value for the summary of a tile.
pub(crate) fn short(v: &toml::Value) -> String {
    match v {
        toml::Value::Boolean(true) => "on".to_owned(),
        toml::Value::Boolean(false) => "off".to_owned(),
        other => crate::value::display_short(other),
    }
}

pub(crate) fn general(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let general = KeyPath::parse("general");
    if let Some(sub) = ctx.state.sub.clone() {
        if let Some(group) = GENERAL_GROUPS.iter().find(|g| g.id == sub.id) {
            kit::sub_header(ui, ctx, Page::General, &sub, group.intro);
            kit::card(ui, |ui| generic::fields(ui, ctx, &general, group.keys));
        } else {
            kit::sub_header(ui, ctx, Page::General, &sub, Some("Rarely changed options and newer settings."));
            let mut skip: Vec<&str> = GENERAL_GROUPS.iter().flat_map(|g| g.keys.iter().copied()).collect();
            skip.extend(GENERAL_ELSEWHERE);
            kit::card(ui, |ui| generic::section(ui, ctx, &general, &skip));
        }
        return;
    }
    kit::page_header(ui, ctx, Page::General, "How Tessera focuses, places, floats and hides windows.");
    let key = |k: &str| general.key(k);
    kit::tiles(ui, |ui| {
        kit::switch_tile(
            ui,
            ctx,
            Page::General,
            &key("focus_follows_mouse"),
            None,
            kit::Icon::Mouse,
            "Focus follows the mouse",
            &[kit::Part::set("The window under the pointer gets the focus")],
        );
        let summaries: [Vec<kit::Part>; 4] = [
            vec![
                kit::Part::of(ctx, &key("mouse_follows_focus"), |v| format!("pointer follows focus: {}", short(v)), ""),
                kit::Part::of(ctx, &key("follow_activation"), |v| format!("follow activation: {}", short(v)), ""),
            ],
            vec![
                kit::Part::of(ctx, &key("new_window"), short, "not set"),
                kit::Part::of(ctx, &key("new_window_position"), |v| format!("at the {}", short(v)), ""),
                kit::Part::of(ctx, &key("new_window_monitor"), |v| format!("on the {} monitor", short(v)), ""),
            ],
            vec![
                kit::Part::of(
                    ctx,
                    &key("float_non_resizable"),
                    |v| format!("fixed-size windows float: {}", short(v)),
                    "",
                ),
                kit::Part::of(ctx, &key("float_override"), |v| format!("float everything: {}", short(v)), ""),
            ],
            vec![
                kit::Part::of(ctx, &key("resize_delta"), |v| format!("resize steps of {} px", short(v)), ""),
                kit::Part::of(ctx, &key("window_hiding"), |v| format!("hidden by {}", short(v)), ""),
            ],
        ];
        let icons = [kit::Icon::Mouse, kit::Icon::Window, kit::Icon::Float, kit::Icon::Move];
        for ((group, summary), icon) in GENERAL_GROUPS.iter().zip(&summaries).zip(icons) {
            kit::open_tile(ui, ctx, Page::General, Sub::of(group.id), icon, group.title, summary);
        }
        kit::more_tile(ui, ctx, Page::General, Sub::of("more"), "Space kept free, slow-starting apps, dialogs");
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("The default workspace names are on the Monitors page:").color(theme::palette().weak));
        if kit::link(ui, "Default workspaces").clicked() {
            ctx.act(Action::Open(Page::Monitors, Some(general.key("default_workspaces"))));
        }
    });
}

/// The subpages of the Layout & gaps page. The default layout is the page's quick choice; keys
/// of `[layout]` no subpage lists (newer settings) are on "More options".
const LAYOUT_SUBPAGES: &[SubDef] = &[
    SubDef {
        id: "gaps",
        title: "Gaps",
        keys: &["layout.container_padding", "layout.workspace_padding", "layout.smart_gaps", "layout.scale_with_dpi"],
    },
    SubDef { id: "cycle", title: "Layout cycle", keys: &["layout.cycle"] },
    SubDef { id: "scrolling", title: "Scrolling layout", keys: &["layout.scrolling_columns"] },
    SubDef { id: "custom", title: "Custom layouts", keys: &["layouts"] },
    SubDef { id: "scratchpad", title: "Scratchpad", keys: &["scratchpad"] },
    SubDef { id: "more", title: s::MORE_OPTIONS, keys: &["layout"] },
];

/// The keys of `[layout]` the page and its subpages show (the rest is under "More options").
const LAYOUT_SHOWN: [&str; 7] =
    ["default", "container_padding", "workspace_padding", "smart_gaps", "scale_with_dpi", "cycle", "scrolling_columns"];

/// The layouts offered as quick choices (the others are in the list below them).
const LAYOUT_CHOICES: [(&str, &str, &str); 4] = [
    ("bsp", "BSP", "Each new window splits the focused one in half."),
    ("columns", "Columns", "Windows side by side, all as high as the monitor."),
    ("rows", "Rows", "Windows stacked from top to bottom."),
    ("scrolling", "Scrolling", "Columns of a fixed width on a strip you scroll."),
];

pub(crate) fn layout(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let layout = KeyPath::parse("layout");
    if let Some(sub) = ctx.state.sub.clone() {
        layout_subpage(ui, ctx, &layout, &sub);
        return;
    }
    kit::page_header(ui, ctx, Page::Layout, "How windows are arranged and the space between them.");
    let default = layout.key("default");
    let current = ctx.value(&default).and_then(|v| v.as_str().map(str::to_owned));
    let choices: Vec<kit::Choice<'_, &str>> = LAYOUT_CHOICES
        .iter()
        .map(|(value, title, description)| kit::Choice { value: *value, title, description })
        .collect();
    let locked = ctx.locked(&default);
    let paths = [default.clone()];
    let picked = ui
        .add_enabled_ui(!locked, |ui| kit::quick_choice_at(ui, ctx, &paths, &choices, current.as_deref().as_ref()))
        .inner;
    if let Some(value) = picked {
        ctx.set(&default, toml::Value::String(value.to_owned()));
    }
    kit::card(ui, |ui| generic::fields(ui, ctx, &layout, &["default"]));
    ui.add_space(theme::GAP_XL);
    let key = |k: &str| layout.key(k);
    kit::tiles(ui, |ui| {
        let gaps = [
            kit::Part::of(ctx, &key("container_padding"), |v| format!("{} px around each window", short(v)), "not set"),
            kit::Part::of(ctx, &key("workspace_padding"), |v| format!("{} px at the edges", short(v)), "edge not set"),
            kit::Part::of(ctx, &key("smart_gaps"), |v| format!("smart gaps {}", short(v)), ""),
        ];
        kit::open_tile(ui, ctx, Page::Layout, Sub::of("gaps"), kit::Icon::Gaps, "Gaps", &gaps);
        let cycle = ctx.value(&key("cycle")).and_then(|v| v.as_array().map(Vec::len));
        let cycle = match cycle {
            Some(n) if !widgets::is_unset(ctx, &key("cycle")) => kit::Part::set(format!("{n} layouts in the cycle")),
            Some(n) => kit::Part::unset(format!("{n} layouts in the cycle")),
            None => kit::Part::unset("not set"),
        };
        kit::open_tile(ui, ctx, Page::Layout, Sub::of("cycle"), kit::Icon::Cycle, "Layout cycle", &[cycle]);
        let scrolling = [kit::Part::of(
            ctx,
            &key("scrolling_columns"),
            |v| format!("{} columns on the monitor", short(v)),
            "not set",
        )];
        kit::open_tile(ui, ctx, Page::Layout, Sub::of("scrolling"), kit::Icon::Scroll, "Scrolling layout", &scrolling);
        let pad = KeyPath::parse("scratchpad");
        let mut summary = vec![kit::Part::of(ctx, &pad.key("width"), |v| format!("{} wide", short(v)), "size not set")];
        if let Some(m) = ctx.doc.effective_value(&pad.key("monitor")) {
            summary.push(kit::Part::set(format!("on monitor {}", short(m))));
        }
        let on = |key: &str| ctx.doc.effective_value(&pad.key(key)).and_then(toml::Value::as_bool) == Some(true);
        if on("always_on_top") {
            summary.push(kit::Part::set("always on top"));
        }
        if on("hide_on_focus_loss") {
            summary.push(kit::Part::set("hides without focus"));
        }
        kit::open_tile(ui, ctx, Page::Layout, Sub::of("scratchpad"), kit::Icon::Note, "Scratchpad", &summary);
        if !generic::section_keys(ctx, &layout, &LAYOUT_SHOWN).is_empty() {
            kit::more_tile(ui, ctx, Page::Layout, Sub::of("more"), "Newer settings of the layout");
        }
    });
    let custom = ctx.value(&KeyPath::parse("layouts")).and_then(|v| v.as_table().map(toml::Table::len)).unwrap_or(0);
    ui.horizontal(|ui| {
        if kit::link(ui, "Edit custom layouts").clicked() {
            ctx.state.sub = Some(Sub::of("custom"));
        }
        let text = match custom {
            0 => "none yet".to_owned(),
            1 => "1 layout".to_owned(),
            n => format!("{n} layouts"),
        };
        ui.label(RichText::new(text).color(theme::palette().weak));
    });
}

/// A subpage of the Layout & gaps page.
fn layout_subpage(ui: &mut Ui, ctx: &mut Ctx<'_>, layout: &KeyPath, sub: &Sub) {
    match sub.id {
        "gaps" => {
            kit::sub_header(
                ui,
                ctx,
                Page::Layout,
                sub,
                Some("The space around windows and at the edges of the monitors."),
            );
            kit::card(ui, |ui| {
                generic::fields(
                    ui,
                    ctx,
                    layout,
                    &["container_padding", "workspace_padding", "smart_gaps", "scale_with_dpi"],
                );
            });
        }
        "cycle" => {
            kit::sub_header(ui, ctx, Page::Layout, sub, Some("The layouts the next-layout command goes through."));
            kit::card(ui, |ui| generic::fields(ui, ctx, layout, &["cycle"]));
        }
        "scrolling" => {
            kit::sub_header(
                ui,
                ctx,
                Page::Layout,
                sub,
                Some("The scrolling layout: columns on a strip wider than the monitor."),
            );
            kit::card(ui, |ui| generic::fields(ui, ctx, layout, &["scrolling_columns"]));
        }
        "custom" => {
            let layouts = KeyPath::parse("layouts");
            kit::sub_header(
                ui,
                ctx,
                Page::Layout,
                sub,
                Some("Layouts of columns or rows, used as custom:<name>. Add one by name below."),
            );
            kit::card(ui, |ui| generic::section(ui, ctx, &layouts, &[]));
        }
        "scratchpad" => {
            let scratchpad = KeyPath::parse("scratchpad");
            kit::sub_header(ui, ctx, Page::Layout, sub, Some("Size, monitor and behaviour of the scratchpad window."));
            kit::card(ui, |ui| generic::section(ui, ctx, &scratchpad, &[]));
        }
        _ => {
            kit::sub_header(ui, ctx, Page::Layout, sub, Some("Settings of the layout newer than this page."));
            kit::card(ui, |ui| generic::section(ui, ctx, layout, &LAYOUT_SHOWN));
        }
    }
}

/// The sections of the Borders & effects page: key, title and explanation. Each is a subpage.
pub(crate) const APPEARANCE_SECTIONS: [(&str, &str, &str); 4] = [
    ("border", "Borders", "Focus borders around windows (system colours on Windows 11 or an overlay)."),
    ("transparency", "Transparency", "Make unfocused windows translucent."),
    ("animation", "Animation", "Animate window movements."),
    ("stackbar", "Stackbar", "Tabs above stacked containers."),
];

/// The subpages of the Borders & effects page: one per section.
const APPEARANCE_SUBPAGES: &[SubDef] = &[
    SubDef { id: "border", title: "Borders", keys: &["border"] },
    SubDef { id: "transparency", title: "Transparency", keys: &["transparency"] },
    SubDef { id: "animation", title: "Animation", keys: &["animation"] },
    SubDef { id: "stackbar", title: "Stackbar", keys: &["stackbar"] },
];

pub(crate) fn appearance(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if let Some(sub) = ctx.state.sub.clone() {
        let Some((section, _, intro)) = APPEARANCE_SECTIONS.iter().find(|(k, _, _)| *k == sub.id) else {
            ctx.state.sub = None;
            return;
        };
        kit::sub_header(ui, ctx, Page::Appearance, &sub, Some(*intro));
        let path = KeyPath::root().key(*section);
        kit::section_at(ui, ctx, &path, s::SETTINGS_SECTION, None, |ui, ctx| generic::section(ui, ctx, &path, &[]));
        return;
    }
    kit::page_header(ui, ctx, Page::Appearance, "Borders around the focused window, transparency, animation and tabs.");
    let border = KeyPath::parse("border");
    let transparency = KeyPath::parse("transparency");
    let animation = KeyPath::parse("animation");
    let stackbar = KeyPath::parse("stackbar");
    kit::tiles(ui, |ui| {
        let summary = [
            kit::Part::of(ctx, &border.key("width"), |v| format!("{} px wide", short(v)), "width not set"),
            kit::Part::of(ctx, &border.key("style"), short, "style not set"),
            kit::Part::of(ctx, &border.key("implementation"), short, ""),
        ];
        kit::switch_tile(
            ui,
            ctx,
            Page::Appearance,
            &border.key("enabled"),
            Some(Sub::of("border")),
            kit::Icon::Border,
            "Borders",
            &summary,
        );
        let summary = [kit::Part::of(ctx, &transparency.key("alpha"), |v| format!("opacity {}", short(v)), "not set")];
        kit::switch_tile(
            ui,
            ctx,
            Page::Appearance,
            &transparency.key("enabled"),
            Some(Sub::of("transparency")),
            kit::Icon::Transparency,
            "Transparency of unfocused windows",
            &summary,
        );
        let summary = [
            kit::Part::of(ctx, &animation.key("duration_ms"), |v| format!("{} ms", short(v)), "not set"),
            kit::Part::of(ctx, &animation.key("easing"), short, ""),
        ];
        kit::switch_tile(
            ui,
            ctx,
            Page::Appearance,
            &animation.key("enabled"),
            Some(Sub::of("animation")),
            kit::Icon::Animation,
            "Animation",
            &summary,
        );
        let summary = [
            kit::Part::of(ctx, &stackbar.key("mode"), short, "not set"),
            kit::Part::of(ctx, &stackbar.key("height"), |v| format!("{} px high", short(v)), ""),
        ];
        kit::open_tile(ui, ctx, Page::Appearance, Sub::of("stackbar"), kit::Icon::Stack, "Stackbar", &summary);
    });
}

/// The subpages of the Tessera page (System › Tessera): the sign-in entry, the groups of
/// [`DAEMON_GROUPS`], the keys of `[daemon]` no group lists and the machine configuration.
const DAEMON_SUBPAGES: &[SubDef] = &[
    SubDef { id: "startup", title: "Start at sign-in", keys: &[] },
    SubDef { id: "logs", title: "Logs", keys: &[] },
    SubDef { id: "session", title: "Session", keys: &[] },
    SubDef { id: "tray", title: "Tray and notifications", keys: &[] },
    SubDef { id: "companions", title: "Companion programs", keys: &[] },
    SubDef { id: "more", title: s::MORE_OPTIONS, keys: &[] },
    SubDef { id: "machine", title: "Machine configuration", keys: &[] },
];

/// The Daemon page in groups: logs, the session, how Tessera tells you about itself, and the
/// programs it starts, each a subpage. Keys of `[daemon]` that no group lists are under "More
/// options".
pub(crate) const DAEMON_GROUPS: [Group; 4] = [
    Group { id: "logs", title: "Logs", intro: None, keys: &["log_level", "log_retention_days"] },
    Group {
        id: "session",
        title: "Session",
        intro: Some("Restoring the windows after a restart and reloading the file when it changes."),
        keys: &["restore_session", "watch_config"],
    },
    Group { id: "tray", title: "Tray and notifications", intro: None, keys: &["tray_icon", "notify_errors"] },
    Group {
        id: "companions",
        title: "Companion programs",
        intro: Some(
            "Tessera starts these programs and restarts them when they stop. The bar runs only with [bar] \
             enabled, the wallpaper and RGB service only while the wallpaper or the RGB lighting is on.",
        ),
        keys: &["start_bar", "start_fx"],
    },
];

/// Whether there are machine configuration files (defaults, policy) or notes about them.
fn has_machine_files(ctx: &Ctx<'_>) -> bool {
    let layers = ctx.doc.layers();
    layers.defaults_file.is_some() || layers.policy_file.is_some() || !layers.notes.is_empty()
}

pub(crate) fn daemon(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    config_arg: Option<&std::path::Path>,
    autostart: &crate::autostart::Autostart,
) {
    let daemon = KeyPath::parse("daemon");
    let listed: Vec<&str> = DAEMON_GROUPS.iter().flat_map(|g| g.keys.iter().copied()).collect();
    if let Some(sub) = ctx.state.sub.clone() {
        match sub.id {
            "startup" => {
                kit::sub_header(
                    ui,
                    ctx,
                    Page::Daemon,
                    &sub,
                    Some("Start Tessera automatically when you sign in to Windows."),
                );
                kit::card(ui, |ui| {
                    super::startup::section(ui, ctx, autostart);
                });
            }
            "machine" => {
                kit::sub_header(
                    ui,
                    ctx,
                    Page::Daemon,
                    &sub,
                    Some("Files of your administrator: defaults and locked values."),
                );
                kit::card(ui, |ui| machine_files(ui, ctx));
            }
            "more" => {
                kit::sub_header(ui, ctx, Page::Daemon, &sub, Some("Settings of the process newer than this page."));
                kit::card(ui, |ui| generic::section(ui, ctx, &daemon, &listed));
            }
            id => match DAEMON_GROUPS.iter().find(|g| g.id == id) {
                Some(group) => {
                    kit::sub_header(ui, ctx, Page::Daemon, &sub, group.intro);
                    kit::card(ui, |ui| generic::fields(ui, ctx, &daemon, group.keys));
                }
                None => ctx.state.sub = None,
            },
        }
        return;
    }
    kit::page_header(
        ui,
        ctx,
        Page::Daemon,
        "The window manager process: starting and stopping it, signing in, logs, session, tray and companions.",
    );
    kit::card(ui, |ui| {
        ui.horizontal(|ui| {
            super::status_badge(ui, ctx.live);
            ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                if ui.button(s::OPEN_LOGS).clicked() {
                    ctx.act(Action::OpenPath(crate::backend::config::log_dir()));
                }
                let running = ctx.live.running();
                if ui.add_enabled(running, eframe::egui::Button::new(s::STOP)).on_hover_text(s::STOP_HINT).clicked() {
                    ctx.act(Action::Job(Job::StopDaemon));
                }
                if ui.add_enabled(!running, eframe::egui::Button::new(s::START)).on_hover_text(s::START_HINT).clicked()
                {
                    ctx.act(Action::Job(Job::StartDaemon { config: config_arg.map(std::path::Path::to_path_buf) }));
                }
            });
        });
    });
    ui.add_space(theme::GAP_XL);
    let key = |k: &str| daemon.key(k);
    kit::tiles(ui, |ui| {
        let on = autostart.state().is_on();
        let startup = if on { kit::Part::set("on") } else { kit::Part::unset("off") };
        kit::open_tile(
            ui,
            ctx,
            Page::Daemon,
            Sub::of("startup"),
            kit::Icon::Startup,
            "Start at sign-in",
            &[startup, kit::Part::set(autostart.status_text())],
        );
        let summaries: [Vec<kit::Part>; 4] = [
            vec![
                kit::Part::of(ctx, &key("log_level"), |v| format!("level {}", short(v)), "level not set"),
                kit::Part::of(ctx, &key("log_retention_days"), |v| format!("kept {} days", short(v)), ""),
            ],
            vec![
                kit::Part::of(ctx, &key("restore_session"), |v| format!("restore windows: {}", short(v)), ""),
                kit::Part::of(ctx, &key("watch_config"), |v| format!("reload on change: {}", short(v)), ""),
            ],
            vec![
                kit::Part::of(ctx, &key("tray_icon"), |v| format!("tray icon: {}", short(v)), ""),
                kit::Part::of(ctx, &key("notify_errors"), |v| format!("notify errors: {}", short(v)), ""),
            ],
            vec![
                kit::Part::of(ctx, &key("start_bar"), |v| format!("bar: {}", short(v)), ""),
                kit::Part::of(ctx, &key("start_fx"), |v| format!("wallpaper and RGB service: {}", short(v)), ""),
            ],
        ];
        let icons = [kit::Icon::Log, kit::Icon::Session, kit::Icon::Bell, kit::Icon::Gear];
        for ((group, summary), icon) in DAEMON_GROUPS.iter().zip(&summaries).zip(icons) {
            kit::open_tile(ui, ctx, Page::Daemon, Sub::of(group.id), icon, group.title, summary);
        }
        if !generic::section_keys(ctx, &daemon, &listed).is_empty() {
            kit::more_tile(ui, ctx, Page::Daemon, Sub::of("more"), "Settings newer than this page");
        }
        if has_machine_files(ctx) {
            let locked = ctx.doc.layers().locked.len();
            let summary = [kit::Part::set(format!("{locked} locked values"))];
            kit::open_tile(
                ui,
                ctx,
                Page::Daemon,
                Sub::of("machine"),
                kit::Icon::Lock,
                "Machine configuration",
                &summary,
            );
        }
    });
}

/// The machine configuration files and their notes.
fn machine_files(ui: &mut Ui, ctx: &Ctx<'_>) {
    let layers = ctx.doc.layers();
    if !has_machine_files(ctx) {
        ui.label(widgets::unset_text("There are no machine configuration files."));
    }
    if let Some(p) = &layers.defaults_file {
        ui.label(format!("{} Machine defaults: {}", s::MACHINE, p.display()));
    }
    if let Some(p) = &layers.policy_file {
        ui.label(format!("{} Policy: {} ({} locked values)", s::LOCKED, p.display(), layers.locked.len()));
    }
    for n in &layers.notes {
        ui.label(RichText::new(n).color(widgets::warning()));
    }
}

pub(crate) fn other(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    kit::page_header(ui, ctx, Page::Other, "Settings without a page of their own (for example after an update).");
    let sections = uncovered_sections(ctx);
    if sections.is_empty() {
        ui.label(widgets::unset_text("Every setting has a page of its own."));
    }
    generic::everything(ui, ctx, &sections);
}

pub(crate) fn all(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    kit::page_header(
        ui,
        ctx,
        Page::All,
        "Every key of tessera.toml, generated from the configuration schema. Changes here are the same as on the other pages.",
    );
    let sections = all_sections(ctx);
    generic::everything(ui, ctx, &sections);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B20: every key of `[daemon]` is in one group of the Daemon page.
    #[test]
    fn daemon_groups_cover_the_section() {
        let schema = crate::schema::Schema::new(crate::backend::config::schema_json());
        let Some(crate::schema::Kind::Object { fields, .. }) =
            schema.node_at(&KeyPath::parse("daemon"), None).map(|n| n.non_null().kind())
        else {
            panic!("[daemon] is a table");
        };
        let listed: Vec<&str> = DAEMON_GROUPS.iter().flat_map(|g| g.keys.iter().copied()).collect();
        for (name, _) in &fields {
            assert_eq!(listed.iter().filter(|k| *k == name).count(), 1, "daemon.{name}");
        }
        assert_eq!(listed.len(), fields.len(), "{listed:?}");
    }

    #[test]
    fn page_names_and_paths() {
        for p in Page::ALL {
            assert_eq!(Page::parse(p.name()), Some(p));
        }
        assert_eq!(Page::parse("RULES"), Some(Page::Rules));
        assert_eq!(Page::parse("nope"), None);
        assert_eq!(Page::for_path(&KeyPath::parse("rules[3].exe")), Page::Rules);
        assert_eq!(Page::for_path(&KeyPath::parse("border.colors.single")), Page::Appearance);
        assert_eq!(Page::for_path(&KeyPath::parse("general.default_workspaces[1]")), Page::Monitors);
        assert_eq!(Page::for_path(&KeyPath::parse("general.resize_delta")), Page::General);
        assert_eq!(Page::for_path(&KeyPath::parse("desktop_icons.opacity")), Page::Wallpaper);
        assert_eq!(Page::for_path(&KeyPath::parse("update.channel")), Page::Updates);
        assert_eq!(Page::for_path(&KeyPath::parse("rgb.devices[1].host")), Page::Devices);
        assert_eq!(Page::for_path(&KeyPath::parse("rgb.brightness")), Page::Rgb);
        for page in Page::ALL {
            assert!(page.area().pages().contains(&page), "{page:?} is a tab of its area");
        }
        let doc = crate::ui::test_support::doc("");
        let general = |k: &str| Page::General.locate(&KeyPath::parse(k), &doc).map(|s| s.id);
        assert_eq!(general("general.resize_delta"), Some("moving"));
        assert_eq!(general("general.focus_follows_mouse"), Some("focus"));
        assert_eq!(general("general.slow_start_delay_ms"), Some("more"), "keys no group lists are under More options");
        assert_eq!(Page::for_path(&KeyPath::parse("future_section.x")), Page::Other);
        assert_eq!(Page::for_path(&KeyPath::root()), Page::Advanced);
    }

    /// The Tessera page and each of its subpages draw their title and change nothing, also with
    /// machine files missing (the "machine" subpage then says so).
    #[test]
    fn tessera_subpages_render_without_changes() {
        use crate::ui::test_support::{doc, render};
        use crate::ui::widgets::{Live, UiState};
        use tessera_common::autostart::{MemoryRunKey, Target};
        let target = Target {
            exe: r"C:\Program Files\Tessera\tessera.exe".into(),
            config: None,
            default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
        };
        let autostart = crate::autostart::Autostart::new(Box::new(MemoryRunKey::default()), target);
        let subs = std::iter::once(None).chain(DAEMON_SUBPAGES.iter().map(|d| Some(d.sub())));
        for sub in subs {
            for text in ["", "[daemon]\nlog_level = \"debug\"\nfuture_key = 1\n"] {
                let mut d = doc(text);
                let mut state = UiState { sub: sub.clone(), ..UiState::default() };
                let texts = render(&mut d, &mut state, &Live::default(), |ui, ctx| daemon(ui, ctx, None, &autostart));
                assert!(!d.is_dirty(), "{sub:?}: rendering changes nothing");
                let title = sub.as_ref().map_or_else(|| s::PAGE_DAEMON.to_owned(), |s| Page::Daemon.sub_title(s, &d));
                assert!(texts.contains(&title), "{sub:?}: {title:?} in {texts:?}");
            }
        }
        let d = doc("");
        let locate = |k: &str| Page::Daemon.locate(&KeyPath::parse(k), &d).map(|s| s.id);
        assert_eq!(locate("daemon.log_level"), Some("logs"));
        assert_eq!(locate("daemon.start_fx"), Some("companions"));
        assert_eq!(locate("daemon.something_new"), Some("more"));
    }

    /// `[scratchpad]`: the subpage shows the monitor, always-on-top and focus-loss settings with
    /// their labels, and the tile of the Layout page names what is set.
    #[test]
    fn scratchpad_subpage_shows_its_options() {
        use crate::ui::test_support::{doc, render, shows};
        use crate::ui::widgets::{Live, UiState};
        let text = "[scratchpad]\nmonitor = 1\nalways_on_top = true\nhide_on_focus_loss = true\n";
        let mut d = doc(text);
        let mut state = UiState { sub: Some(Sub::of("scratchpad")), ..UiState::default() };
        let texts = render(&mut d, &mut state, &Live::default(), layout);
        assert!(!d.is_dirty(), "rendering changes nothing");
        for want in [
            "Size, monitor and behaviour of the scratchpad window.",
            "Monitor",
            s::ALWAYS_ON_TOP,
            "Hide when it loses the focus",
        ] {
            assert!(shows(&texts, want), "{want}: {texts:?}");
        }
        let mut state = UiState::default();
        let texts = render(&mut d, &mut state, &Live::default(), layout);
        for want in ["on monitor 1", "always on top", "hides without focus"] {
            assert!(texts.iter().any(|t| t.contains(want)), "{want}: {texts:?}");
        }
        let mut d = doc("");
        let texts = render(&mut d, &mut state, &Live::default(), layout);
        assert!(!texts.iter().any(|t| t.contains("on monitor") || t.contains("hides without focus")), "{texts:?}");
    }

    /// The quick choice of the Updates page writes only what differs from the defaults.
    #[test]
    fn update_offers_write_only_what_differs() {
        use crate::ui::test_support::doc;
        use crate::ui::updates::{Offer, choose, offer};
        use crate::ui::widgets::{Live, UiState};
        let live = Live::default();
        let mut d = doc("");
        let mut state = UiState::default();
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert_eq!(offer(&ctx), Offer::Releases, "the default");
        choose(&mut ctx, Offer::Prereleases);
        assert_eq!(offer(&ctx), Offer::Prereleases);
        assert_eq!(ctx.doc.user_value(&KeyPath::parse("update.enabled")), None, "on is the default");
        choose(&mut ctx, Offer::Off);
        assert_eq!(offer(&ctx), Offer::Off);
        choose(&mut ctx, Offer::Releases);
        assert_eq!(offer(&ctx), Offer::Releases);
        assert_eq!(ctx.doc.user_value(&KeyPath::parse("update.enabled")), None);
        assert_eq!(ctx.doc.user_value(&KeyPath::parse("update.channel")), None, "stable is the default");
    }

    /// Pages render without changing the document, with unset values everywhere and with some
    /// set (review phase 6, attempt 12).
    #[test]
    fn pages_render_without_changes() {
        use crate::ui::test_support::{doc, render};
        use crate::ui::widgets::{Live, UiState};
        type PageFn = fn(&mut Ui, &mut Ctx<'_>);
        let pages: [(&str, PageFn); 8] = [
            ("general", general),
            ("layout", layout),
            ("appearance", appearance),
            ("bar", super::super::bar::page),
            ("wallpaper", super::super::fx::wallpaper),
            ("rgb", super::super::fx::rgb),
            ("hotkeys", super::super::hotkeys_page::page),
            ("desktop icons", super::super::desktop_icons::editor),
        ];
        let texts = [
            "",
            "[general]\nresize_delta = 30\n[bar]\nposition = \"bottom\"\n[hotkeys.modes.resize]\nenter = \"alt+r\"\n",
        ];
        for text in texts {
            for (name, page) in pages {
                let mut d = doc(text);
                let mut state = UiState::default();
                let _ = render(&mut d, &mut state, &Live::default(), page);
                assert!(!d.is_dirty(), "{name} with {text:?}");
            }
        }
    }
}
