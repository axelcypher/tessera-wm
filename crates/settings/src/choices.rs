//! What the editors offer for a value, and which fields of a table apply to it.
//!
//! * **Option sources** ([`Source`]): values the configuration or the running system knows,
//!   e.g. the installed wallpaper packages, the connected monitors, the workspace names or the
//!   OpenRGB controllers. [`SOURCES`] registers them for key patterns (`rules[].monitor`,
//!   `wallpaper.scenes.*.background`); the generic editor shows a field with a source as a choice,
//!   pages call [`choices`] for their own fields. [`Known`] is what the settings app knows at the
//!   moment (nothing is asked for here): a source without its data says so ([`Choices::available`])
//!   and the field stays a text field with that hint. A value that is not in the list is kept and
//!   shown; open lists offer "Other value…".
//! * **Field filters** ([`FIELD_FILTERS`]): tables whose fields depend on another field, e.g. an
//!   RGB device of `backend = "corsair-hydro"` reads none of `host`, `token` or `razer_device`
//!   ([`tessera_config::fx::RgbBackend::fields`]). The generic editor hides such fields, and shows
//!   the ones that are set anyway as "not used" with a way to remove them.

use tessera_config::bar::{WIDGET_KIND_KEYS, WidgetKind};
use tessera_config::fx::{Fusion2Zone, LedLayout, RGB_BACKEND_KEYS, RgbBackend};
use tessera_core::StateSnapshot;
use toml::{Table, Value};

use crate::community::CommunityList;
use crate::device_layout::LiveData;
use crate::keypath::KeyPath;
use crate::packages::{Package, Packages};
use crate::rules::OpenWindow;

/// One value of a choice.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// The value written to the file.
    pub value: Value,
    /// What the list shows.
    pub label: String,
    /// The tooltip.
    pub hint: Option<String>,
}

impl Choice {
    /// A value with its label.
    #[must_use]
    pub fn new(value: Value, label: impl Into<String>) -> Self {
        Self { value, label: label.into(), hint: None }
    }

    /// A text value shown as itself.
    #[must_use]
    pub fn text(value: &str) -> Self {
        Self::new(Value::String(value.to_owned()), value)
    }

    /// The same with a tooltip (none for an empty text).
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        let hint = hint.into();
        self.hint = (!hint.trim().is_empty()).then_some(hint);
        self
    }
}

/// The values a source offers for a field.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Choices {
    /// The values, in the order shown.
    pub items: Vec<Choice>,
    /// Other values may be typed ("Other value…").
    pub open: bool,
    /// The source's data is there. Without it the field is a text field with [`Self::note`].
    pub available: bool,
    /// A line about the list (where the values come from, why some are missing).
    pub note: Option<String>,
    /// Which spellings of a value Tessera reads as the same listed value.
    pub spelling: Spelling,
}

/// Which spellings of a value Tessera reads as the same value of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Spelling {
    /// Only the value itself ([`same_value`]).
    #[default]
    Exact,
    /// A zone of a Gigabyte Fusion 2 board: any case, spaces, `_` and `-` (`d_led1` is
    /// `D_LED1`), as [`Fusion2Zone::parse`] reads it.
    Fusion2Zone,
}

impl Spelling {
    /// Whether Tessera reads `value` as the listed value `listed`.
    #[must_use]
    pub fn same(self, listed: &Value, value: &Value) -> bool {
        match self {
            Self::Exact => same_value(listed, value),
            Self::Fusion2Zone => {
                let zone = |v: &Value| v.as_str().and_then(Fusion2Zone::parse);
                same_value(listed, value) || zone(listed).is_some_and(|z| zone(value) == Some(z))
            }
        }
    }
}

impl Choices {
    fn new(items: Vec<Choice>, open: bool) -> Self {
        Self { items, open, available: true, note: None, spelling: Spelling::Exact }
    }

    /// No data: a text field with `note`.
    fn missing(note: impl Into<String>) -> Self {
        Self { items: Vec::new(), open: true, available: false, note: Some(note.into()), spelling: Spelling::Exact }
    }

    fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// The choice whose value is `value`, in any spelling Tessera reads the same ([`Spelling`]).
    #[must_use]
    pub fn find(&self, value: &Value) -> Option<&Choice> {
        self.items.iter().find(|c| self.spelling.same(&c.value, value))
    }
}

/// Values compare like the file is compared ([`crate::value::same`]); an integer and the same
/// decimal number are the same choice.
#[must_use]
pub fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Integer(_), Value::Float(_)) | (Value::Float(_), Value::Integer(_)) => {
            crate::value::as_f64(a) == crate::value::as_f64(b)
        }
        _ => crate::value::same(a, b),
    }
}

/// A recognised USB device (as `tesserac fx usb-devices` lists them), for the `match` of USB
/// RGB devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbChoice {
    /// `vid:pid` in lower-case hex, e.g. `1e7d:2e2c`.
    pub id: String,
    /// The model name.
    pub name: String,
    /// The backend that drives it (`None`: recognised, but not supported).
    pub backend: Option<RgbBackend>,
}

/// What the settings app knows right now (borrowed from the document and the page data).
#[derive(Debug, Clone, Copy)]
pub struct Known<'a> {
    /// The effective configuration.
    pub config: &'a Table,
    /// The window manager's state (`None` while Tessera does not run or was not asked yet).
    pub snapshot: Option<&'a StateSnapshot>,
    /// The package lists (`None` until they were read).
    pub packages: Option<&'a Packages>,
    /// What the FX service reported for the RGB canvas (`None` until it was asked).
    pub rgb: Option<&'a LiveData>,
    /// The recognised USB devices (`None` until they were listed).
    pub usb: Option<&'a [UsbChoice]>,
    /// The windows Tessera manages (empty until the window list was refreshed).
    pub windows: &'a [OpenWindow],
    /// The cached community rules (`None` until they were read).
    pub community: Option<&'a CommunityList>,
    /// The drives of this PC (`C:\`, …; `None` until they were listed).
    pub drives: Option<&'a [String]>,
}

impl<'a> Known<'a> {
    /// Only the configuration is known.
    #[must_use]
    pub const fn config(config: &'a Table) -> Self {
        Self {
            config,
            snapshot: None,
            packages: None,
            rgb: None,
            usb: None,
            windows: &[],
            community: None,
            drives: None,
        }
    }

    /// The value at `path` of the effective configuration.
    #[must_use]
    pub fn value(&self, path: &KeyPath) -> Option<&'a Value> {
        crate::value::get(self.config, path)
    }
}

/// Where the values of a field come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The scenes of `[wallpaper.scenes]` and the wallpaper packages.
    Wallpapers,
    /// The wallpaper packages only (the background or fallback of a scene).
    WallpaperPackages,
    /// The RGB effect packages.
    Effects,
    /// A monitor as rules and bars name it: the names of the `[[monitors]]` entries and the
    /// indices of the connected monitors.
    Monitors,
    /// The index of a connected monitor.
    MonitorIndex,
    /// The friendly names of the connected monitors (a `[[monitors]]` match).
    MonitorNames,
    /// The device ids of the connected monitors (a `[[monitors]]` match).
    MonitorIds,
    /// The workspace names of the configuration and of the running Tessera.
    Workspaces,
    /// The stack groups the rules use.
    StackGroups,
    /// The bar widgets: the built-in kinds and the widgets of `[bar.widgets]`.
    BarWidgets,
    /// The `match` of an RGB device: the OpenRGB controllers, or the recognised USB devices of the
    /// device's backend.
    RgbMatch,
    /// The `zone` of an RGB device: the zones of a Gigabyte Fusion 2 board.
    RgbZone,
    /// A time of day of a wallpaper schedule (`"HH:MM"`): every half hour (any time can be
    /// typed).
    TimesOfDay,
    /// The internal render height of the wallpapers: no limit and the usual heights.
    RenderHeights,
    /// The executables of the open windows (application specific hotkeys, rules).
    OpenExes,
    /// The window classes of the open windows (rules).
    OpenClasses,
    /// The entries of the community rules (their exclusions).
    CommunityEntries,
    /// Fonts that come with Windows (any installed font can be typed).
    Fonts,
    /// The drives of this PC (the `path` of a disk widget; any folder can be typed).
    Drives,
    /// The states a bar widget's `icons` table names: the layouts of a `layout` widget, the
    /// workspaces of a `workspaces` widget.
    BarIconKeys,
}

/// Fonts that come with Windows 10 and 11, with what they are for.
pub const WINDOWS_FONTS: &[(&str, &str)] = &[
    ("Segoe UI", "The Windows interface font"),
    ("Segoe UI Variable Text", "The interface font of Windows 11 (the default of the bar)"),
    ("Segoe UI Variable Display", "The interface font of Windows 11, for large text"),
    ("Segoe UI Variable Small", "The interface font of Windows 11, for small text"),
    ("Segoe UI Semibold", "Semi-bold Segoe UI"),
    ("Segoe Fluent Icons", "Icons of Windows 11"),
    ("Segoe MDL2 Assets", "Icons of Windows 10"),
    ("Segoe UI Symbol", "Symbols"),
    ("Segoe UI Emoji", "Emoji"),
    ("Cascadia Mono", "Monospaced (Windows 11)"),
    ("Consolas", "Monospaced"),
    ("Bahnschrift", "Condensed, for numbers"),
    ("Arial", "Sans serif"),
    ("Calibri", "Sans serif"),
];

/// The choices of `wallpaper.max_render_height`: (height, label, hint).
pub const RENDER_HEIGHTS: &[(i64, &str, &str)] = &[
    (0, "no limit", "Every monitor renders at its own resolution"),
    (720, "720 px", "Light on the graphics card; soft wallpapers look the same"),
    (1080, "1080 px (default)", "A 4K monitor renders at 1080p and is scaled up"),
    (1440, "1440 px", "Sharper on 1440p and 4K monitors"),
    (2160, "2160 px", "Full 4K"),
];

/// The key patterns with an option source (`[]`: any index, `*`: any key of a map).
pub const SOURCES: &[(&str, Source)] = &[
    ("wallpaper.default", Source::Wallpapers),
    ("wallpaper.monitors[].wallpaper", Source::Wallpapers),
    ("wallpaper.schedule[].wallpaper", Source::Wallpapers),
    ("wallpaper.schedule[].playlist[]", Source::Wallpapers),
    ("wallpaper.scenes.*.background", Source::WallpaperPackages),
    ("wallpaper.scenes.*.background.fallback", Source::WallpaperPackages),
    ("wallpaper.schedule[].from", Source::TimesOfDay),
    ("wallpaper.schedule[].to", Source::TimesOfDay),
    ("wallpaper.max_render_height", Source::RenderHeights),
    ("rgb.effect", Source::Effects),
    ("rules[].monitor", Source::Monitors),
    ("scratchpad.monitor", Source::Monitors),
    ("rules[].workspace", Source::Workspaces),
    ("rules[].stack", Source::StackGroups),
    ("rules[].windows[].monitor", Source::Monitors),
    ("rules[].windows[].workspace", Source::Workspaces),
    ("rules[].windows[].stack", Source::StackGroups),
    ("bar.monitors[]", Source::Monitors),
    ("bar.overrides[].monitors[]", Source::Monitors),
    ("wallpaper.widgets[].monitors[]", Source::Monitors),
    ("rgb.sample_monitor", Source::MonitorIndex),
    ("wallpaper.monitors[].monitor", Source::MonitorIndex),
    ("wallpaper.schedule[].monitor", Source::MonitorIndex),
    ("monitors[].match.index", Source::MonitorIndex),
    ("monitors[].match.name", Source::MonitorNames),
    ("monitors[].match.id", Source::MonitorIds),
    ("bar.left[]", Source::BarWidgets),
    ("bar.center[]", Source::BarWidgets),
    ("bar.right[]", Source::BarWidgets),
    ("bar.overrides[].left[]", Source::BarWidgets),
    ("bar.overrides[].center[]", Source::BarWidgets),
    ("bar.overrides[].right[]", Source::BarWidgets),
    ("rgb.devices[].match", Source::RgbMatch),
    ("rgb.devices[].zone", Source::RgbZone),
    ("community_rules.exclude[]", Source::CommunityEntries),
    ("bar.font_family", Source::Fonts),
    ("bar.icon_font_family", Source::Fonts),
    ("bar.widgets.*.font_family", Source::Fonts),
    ("stackbar.font_family", Source::Fonts),
    ("wallpaper.widgets[].font_family", Source::Fonts),
    ("bar.widgets.*.path", Source::Drives),
];

/// The maps whose new entries are named after values a source knows (the "new entry name"
/// field offers them).
pub const KEY_SOURCES: &[(&str, Source)] = &[
    ("wallpaper.params", Source::WallpaperPackages),
    ("hotkeys.bindings.*.apps", Source::OpenExes),
    ("hotkeys.modes.*.bindings.*.apps", Source::OpenExes),
    ("bar.widgets.*.icons", Source::BarIconKeys),
];

/// The source registered for the keys of the map at `path`.
#[must_use]
pub fn key_source_for(path: &KeyPath) -> Option<Source> {
    KEY_SOURCES.iter().find(|(pattern, _)| path.fits(pattern)).map(|(_, source)| *source)
}

/// The source registered for the value at `path`.
#[must_use]
pub fn source_for(path: &KeyPath) -> Option<Source> {
    SOURCES.iter().find(|(pattern, _)| path.fits(pattern)).map(|(_, source)| *source)
}

/// What `source` offers for the value at `path`.
#[must_use]
pub fn choices(source: Source, path: &KeyPath, known: &Known<'_>) -> Choices {
    match source {
        Source::Wallpapers => packages(known, Kind::Wallpapers, true),
        Source::WallpaperPackages => packages(known, Kind::Wallpapers, false),
        Source::Effects => packages(known, Kind::Effects, false),
        Source::Monitors => monitors(known),
        Source::MonitorIndex => monitor_indices(known),
        Source::MonitorNames => monitor_texts(known, |m| m.name.clone()),
        Source::MonitorIds => monitor_texts(known, |m| m.id.clone()),
        Source::Workspaces => {
            let names = crate::rules::workspace_names(known.config, known.snapshot);
            let mut c = Choices::new(names.iter().map(|n| Choice::text(n)).collect(), true);
            if known.snapshot.is_none() {
                c = c.with_note("The workspaces of the configuration (Tessera is not running or was not asked yet).");
            }
            c
        }
        Source::StackGroups => {
            Choices::new(crate::rules::stack_groups(known.config).iter().map(|g| Choice::text(g)).collect(), true)
        }
        Source::BarWidgets => bar_widgets(known),
        Source::RgbMatch => rgb_match(path, known),
        Source::RgbZone => rgb_zone(path, known),
        Source::TimesOfDay => {
            let mut items: Vec<Choice> =
                (0..48).map(|half| Choice::text(&format!("{:02}:{:02}", half / 2, (half % 2) * 30))).collect();
            items.push(Choice::text("24:00").hint("Midnight at the end of the day"));
            Choices::new(items, true).with_note("Every half hour; type any other time as HH:MM.")
        }
        Source::RenderHeights => {
            let items = RENDER_HEIGHTS
                .iter()
                .map(|(height, label, hint)| Choice::new(Value::Integer(*height), *label).hint(*hint))
                .collect();
            Choices::new(items, true)
        }
        Source::OpenExes => open_windows(known, |w| &w.exe),
        Source::OpenClasses => open_windows(known, |w| &w.class),
        Source::CommunityEntries => {
            let Some(list) = known.community else {
                return Choices::missing(
                    "The community entries are listed once they were downloaded (App rules page); type an \
                     application name or an executable.",
                );
            };
            let items = list
                .entries
                .iter()
                .map(|e| Choice::text(&e.name).hint(format!("{} community rule(s)", e.rules.len())))
                .collect();
            Choices::new(items, true).with_note("The entries of the community rules; an executable works as well.")
        }
        Source::Fonts => {
            let items = WINDOWS_FONTS.iter().map(|(name, what)| Choice::text(name).hint(*what)).collect();
            Choices::new(items, true)
                .with_note("Fonts that come with Windows; type the name of any other installed font.")
        }
        Source::Drives => match known.drives {
            Some(drives) if !drives.is_empty() => Choices::new(drives.iter().map(|d| Choice::text(d)).collect(), true)
                .with_note("The drives of this PC; a folder or a network share can be typed as well."),
            _ => Choices::missing("Type a drive or a folder, e.g. D:\\ (default C:\\)."),
        },
        Source::BarIconKeys => bar_icon_keys(path, known),
    }
}

/// The kind of the bar widget `name` whose table is `widget`: its `type`, or the built-in kind
/// of its name.
#[must_use]
pub fn bar_widget_kind(name: &str, widget: Option<&Table>) -> Option<WidgetKind> {
    match widget.and_then(|w| w.get("type")) {
        Some(t) => t.as_str().and_then(WidgetKind::from_name),
        None => WidgetKind::from_name(name),
    }
}

/// What a bar widget of `kind` shows, in a few words (the lists of widget types and widgets).
#[must_use]
pub const fn bar_kind_summary(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Workspaces => "the workspace buttons of the monitor",
        WidgetKind::Layout => "the layout of the focused workspace",
        WidgetKind::Title => "the title of the focused window",
        WidgetKind::Clock => "time and date",
        WidgetKind::Cpu => "CPU usage",
        WidgetKind::Memory => "memory usage",
        WidgetKind::Disk => "free or used space of a drive",
        WidgetKind::Network => "network throughput",
        WidgetKind::Battery => "battery level and charging",
        WidgetKind::Volume => "output volume",
        WidgetKind::Media => "the playing song (title, play/pause)",
        WidgetKind::KeyboardLayout => "the input language",
        WidgetKind::Uptime => "time since the system started",
        WidgetKind::Custom => "the output of a command",
        WidgetKind::Text => "a fixed text",
        WidgetKind::Separator => "a separator line",
        WidgetKind::Power => "lock, sleep, restart, shut down",
        WidgetKind::Microphone => "microphone volume and mute",
        WidgetKind::Wifi => "Wi-Fi network and signal",
        WidgetKind::Bluetooth => "Bluetooth and connected devices",
        WidgetKind::Brightness => "brightness of the built-in display",
        WidgetKind::Gpu => "GPU usage",
        WidgetKind::Weather => "the weather (needs a location)",
        WidgetKind::Tray => "the hidden notification area icons",
        WidgetKind::Taskbar => "the open windows as program icons",
        WidgetKind::Lyrics => "the sung line of the playing song",
    }
}

/// The names an `icons` table (at `path`, `bar.widgets.<name>.icons`) has entries for.
fn bar_icon_keys(path: &KeyPath, known: &Known<'_>) -> Choices {
    let widget = path.parent().unwrap_or_default();
    let table = known.value(&widget).and_then(Value::as_table);
    match widget.last_key().and_then(|name| bar_widget_kind(name, table)) {
        Some(WidgetKind::Layout) => {
            let mut items: Vec<Choice> =
                tessera_core::Layout::BUILTIN.iter().map(|l| Choice::text(&l.name()).hint("A layout")).collect();
            for (name, hint) in [
                ("monocle", "The workspace is in monocle mode"),
                ("floating", "Tiling is off on the workspace"),
                ("paused", "Tessera is paused"),
                ("custom", "Every custom layout without an entry of its own"),
            ] {
                items.push(Choice::text(name).hint(hint));
            }
            let layouts = known.config.get("layouts").and_then(Value::as_table);
            for name in layouts.into_iter().flatten().map(|(k, _)| k) {
                items.push(Choice::text(&format!("custom:{name}")).hint("A custom layout of [layouts]"));
            }
            Choices::new(items, true)
        }
        Some(WidgetKind::Workspaces) => {
            let names = crate::rules::workspace_names(known.config, known.snapshot);
            Choices::new(names.iter().map(|n| Choice::text(n)).collect(), true)
                .with_note("The workspaces of the configuration and of the running Tessera.")
        }
        _ => Choices::missing("Only the layout and workspaces widgets show icons by state."),
    }
}

/// A property of the open windows, once per value (ignoring case), with a window title as hint.
fn open_windows(known: &Known<'_>, property: impl Fn(&OpenWindow) -> &String) -> Choices {
    let mut items: Vec<Choice> = Vec::new();
    for w in known.windows {
        let v = property(w);
        if !v.is_empty() && !items.iter().any(|c| c.label.eq_ignore_ascii_case(v)) {
            items.push(Choice::text(v).hint(&w.title));
        }
    }
    if items.is_empty() {
        return Choices::missing("Refresh the window list (Tessera must be running) to pick an open window's value.");
    }
    Choices::new(items, true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Wallpapers,
    Effects,
}

fn package_choice(p: &Package) -> Choice {
    let hint = p.error.clone().unwrap_or_else(|| p.description.clone());
    let label = if p.error.is_some() { format!("{} (cannot be used)", p.name) } else { p.name.clone() };
    Choice::new(Value::String(p.name.clone()), label).hint(hint)
}

fn packages(known: &Known<'_>, kind: Kind, scenes: bool) -> Choices {
    let mut items: Vec<Choice> = Vec::new();
    if scenes {
        let names = known.config.get("wallpaper").and_then(|w| w.get("scenes")).and_then(Value::as_table);
        for name in names.into_iter().flatten().map(|(k, _)| k) {
            items.push(
                Choice::new(Value::String(name.clone()), format!("{name} (scene)"))
                    .hint("A scene: a background with layers (Wallpaper page, Scenes tab)"),
            );
        }
    }
    let builtin = Packages::builtin();
    let list = known.packages.unwrap_or(&builtin);
    let packages = if kind == Kind::Wallpapers { &list.wallpapers } else { &list.effects };
    items.extend(packages.iter().map(package_choice));
    let c = Choices::new(items, true);
    if known.packages.is_none() {
        c.with_note("Only the built-in packages are listed (the installed ones are not read yet).")
    } else {
        c
    }
}

/// The connected monitors: from the window manager, else from the FX service.
fn live_monitors(known: &Known<'_>) -> Vec<(usize, String, String)> {
    if let Some(s) = known.snapshot.filter(|s| !s.monitors.is_empty()) {
        return s
            .monitors
            .iter()
            .map(|m| (m.index, m.alias.clone().unwrap_or_else(|| m.name.clone()), m.id.clone()))
            .collect();
    }
    known.rgb.map(|l| l.monitors.iter().map(|m| (m.index, m.name.clone(), m.id.clone())).collect()).unwrap_or_default()
}

const NO_MONITORS: &str = "The connected monitors are listed while Tessera runs; type a monitor index.";

fn index_value(index: usize) -> Value {
    Value::Integer(i64::try_from(index).unwrap_or(i64::MAX))
}

fn monitors(known: &Known<'_>) -> Choices {
    let mut items: Vec<Choice> = Vec::new();
    for (i, m) in known.config.get("monitors").and_then(Value::as_array).into_iter().flatten().enumerate() {
        if let Some(n) = m.get("name").and_then(Value::as_str).filter(|n| !n.trim().is_empty()) {
            items.push(Choice::text(n).hint(format!("The [[monitors]] entry {}", i + 1)));
        }
    }
    let live = live_monitors(known);
    for (index, name, id) in &live {
        items.push(Choice::new(index_value(*index), format!("{index}: {name}")).hint(id));
    }
    if items.is_empty() {
        return Choices::missing("The monitors are listed while Tessera runs; type an index or a [[monitors]] name.");
    }
    let c = Choices::new(items, true);
    if live.is_empty() {
        c.with_note("Only the configured monitor names are listed (Tessera is not running).")
    } else {
        c
    }
}

fn monitor_indices(known: &Known<'_>) -> Choices {
    let live = live_monitors(known);
    if live.is_empty() {
        return Choices::missing(NO_MONITORS);
    }
    Choices::new(
        live.iter().map(|(i, name, id)| Choice::new(index_value(*i), format!("{i}: {name}")).hint(id)).collect(),
        true,
    )
}

/// A monitor from the window manager's snapshot (names and ids are only known there).
struct LiveMonitor {
    name: String,
    id: String,
}

fn monitor_texts(known: &Known<'_>, text: impl Fn(&LiveMonitor) -> String) -> Choices {
    let monitors: Vec<LiveMonitor> = match known.snapshot {
        Some(s) => s.monitors.iter().map(|m| LiveMonitor { name: m.name.clone(), id: m.id.clone() }).collect(),
        None => known
            .rgb
            .map(|l| l.monitors.iter().map(|m| LiveMonitor { name: m.name.clone(), id: m.id.clone() }).collect())
            .unwrap_or_default(),
    };
    let mut items: Vec<Choice> = Vec::new();
    for m in &monitors {
        let t = text(m);
        if !t.is_empty() && !items.iter().any(|c| c.label == t) {
            items.push(Choice::text(&t));
        }
    }
    if items.is_empty() {
        return Choices::missing("The connected monitors are listed while Tessera runs; type a part of the text.");
    }
    // A part of the text matches as well.
    Choices::new(items, true)
}

fn bar_widgets(known: &Known<'_>) -> Choices {
    let defined = known.config.get("bar").and_then(|b| b.get("widgets")).and_then(Value::as_table);
    let mut items: Vec<Choice> = Vec::new();
    for (name, w) in defined.into_iter().flatten() {
        let kind = w.get("type").and_then(Value::as_str).unwrap_or(name.as_str());
        items.push(Choice::text(name).hint(format!("Defined in [bar.widgets] ({kind})")));
    }
    for kind in WidgetKind::ALL {
        if !items.iter().any(|c| c.label == kind.name()) {
            items.push(Choice::text(kind.name()).hint(format!("A built-in widget: {}", bar_kind_summary(kind))));
        }
    }
    Choices::new(items, false)
}

/// The backend of the RGB device that contains `path` (`rgb.devices[i].…`).
fn device_backend(path: &KeyPath, known: &Known<'_>) -> Option<RgbBackend> {
    let device = path.parent()?;
    known.value(&device.key("backend")).and_then(Value::as_str).and_then(RgbBackend::from_name)
}

fn rgb_match(path: &KeyPath, known: &Known<'_>) -> Choices {
    match device_backend(path, known) {
        Some(RgbBackend::Openrgb) => {
            let Some(live) = known.rgb else {
                return Choices::missing(
                    "The OpenRGB controllers are listed while the FX service runs with RGB on (Device layout tab); \
                     type a part of the controller name.",
                );
            };
            let mut items: Vec<Choice> = Vec::new();
            for d in live.devices.iter().filter(|d| d.backend == RgbBackend::Openrgb) {
                if let Some(c) = &d.controller
                    && !items.iter().any(|x| x.label == *c)
                {
                    let leds = d.led_count.map(|n| format!("{n} LEDs")).unwrap_or_default();
                    items.push(Choice::text(c).hint(leds));
                }
            }
            Choices::new(items, true).with_note(
                "Controllers the FX service added by itself; the ones your devices use are not listed. \
                 A part of the name matches, \"Name #2\" the second of several.",
            )
        }
        Some(backend) if backend.is_usb() => {
            let Some(usb) = known.usb else {
                return Choices::missing(
                    "Type vid:pid (e.g. 1e7d:2e2c) or a part of the product name; `tesserac fx usb-devices` lists \
                     the devices. Without it, the first suitable device is used.",
                );
            };
            let items: Vec<Choice> = usb
                .iter()
                .filter(|u| u.backend == Some(backend))
                .map(|u| Choice::new(Value::String(u.id.clone()), format!("{} ({})", u.id, u.name)).hint(&u.name))
                .collect();
            let c = Choices::new(items, true);
            if c.items.is_empty() {
                c.with_note(format!(
                    "No {} device was found on this PC (it may be unplugged); type vid:pid or a part of the product \
                     name.",
                    backend.label()
                ))
            } else {
                c.with_note("The devices recognised on this PC; not set: the first suitable device.")
            }
        }
        _ => Choices::missing("Text matched against the device name."),
    }
}

fn rgb_zone(path: &KeyPath, known: &Known<'_>) -> Choices {
    match device_backend(path, known) {
        Some(RgbBackend::GigabyteFusion2) => {
            let items = Fusion2Zone::NAMES
                .iter()
                .map(|name| {
                    let hint = if name.starts_with("D_") {
                        "An addressable header (an LED strip; set led_count)"
                    } else {
                        "A fixed zone of the board (one colour)"
                    };
                    Choice::text(name).hint(hint)
                })
                .collect();
            Choices { spelling: Spelling::Fusion2Zone, ..Choices::new(items, false) }
                .with_note("Not set: the board's fixed zones LED1–LED8 together.")
        }
        Some(RgbBackend::Wled) => Choices::missing(
            "A segment of the controller: its name as WLED shows it (e.g. \"Zone 1\") or its number; WLED tells \
             its LEDs. Empty: the whole strip.",
        ),
        _ => Choices::missing("The zone's name as OpenRGB shows it (e.g. \"Logo\"); empty: the whole controller."),
    }
}

/// A field of a table that does not apply to it, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unused {
    /// The key.
    pub key: &'static str,
    /// Why it does not apply ("Not used by Corsair Hydro devices").
    pub reason: String,
}

/// Which fields of a table apply to it: a function of the table's name (the key of a map entry,
/// e.g. a bar widget's name; empty for a list element or a section) and its current value (an
/// empty table when the file has none, e.g. a built-in bar widget used by its name).
pub type FieldFilter = fn(&str, &Table) -> Vec<Unused>;

/// The tables whose fields depend on their value (key patterns as in [`SOURCES`]; `*` is the
/// entry of a map).
pub const FIELD_FILTERS: &[(&str, FieldFilter)] = &[
    ("rgb", |_, t| rgb_fields(t)),
    ("rgb.devices[]", |_, t| rgb_device_fields(t)),
    ("wallpaper.schedule[]", |_, t| schedule_fields(t)),
    ("bar.widgets.*", bar_widget_fields),
];

/// The fields of the table at `path` that do not apply to it (empty without a filter).
#[must_use]
pub fn unused_fields(path: &KeyPath, table: Option<&Value>) -> Vec<Unused> {
    let Some((_, filter)) = FIELD_FILTERS.iter().find(|(pattern, _)| path.fits(pattern)) else { return Vec::new() };
    let empty = Table::new();
    filter(path.last_key().unwrap_or_default(), table.and_then(Value::as_table).unwrap_or(&empty))
}

/// The fields of a `[[wallpaper.schedule]]` entry its kind does not use: `interval_minutes` and
/// `shuffle` only apply to a playlist of two or more wallpapers, and `wallpaper` not with a
/// playlist (the validation reports both, `wallpaper` together with `playlist` as an error).
#[must_use]
pub fn schedule_fields(entry: &Table) -> Vec<Unused> {
    let playlist = entry.get("playlist").and_then(Value::as_array).map_or(0, Vec::len);
    let mut out = Vec::new();
    if playlist < 2 {
        for key in ["interval_minutes", "shuffle"] {
            out.push(Unused { key, reason: "Only used by a playlist with two or more wallpapers".into() });
        }
    }
    if playlist > 0 {
        out.push(Unused { key: "wallpaper", reason: "Not used with a playlist (set one of them)".into() });
    }
    out
}

/// The options a bar widget does not read ([`WidgetKind::fields`]; the kind is its `type` or
/// the built-in kind of its name). Nothing for a widget of an unknown kind.
#[must_use]
pub fn bar_widget_fields(name: &str, widget: &Table) -> Vec<Unused> {
    let Some(kind) = bar_widget_kind(name, Some(widget)) else { return Vec::new() };
    WIDGET_KIND_KEYS
        .into_iter()
        .filter(|k| !kind.uses(k))
        .map(|key| Unused { key, reason: format!("Not used by {} widgets", kind.name()) })
        .collect()
}

/// The fields of `[rgb]` its source does not use: the effect and its parameters only apply with
/// `source = "effect"` (the default). `sample_monitor` always applies: devices with canvas
/// coordinates are placed on it as soon as another device has a `position`, also with an effect.
#[must_use]
pub fn rgb_fields(rgb: &Table) -> Vec<Unused> {
    let source = rgb.get("source").and_then(Value::as_str).unwrap_or("effect");
    if source == "effect" {
        return Vec::new();
    }
    let reason = format!("Only used with source = \"effect\" (the source is \"{source}\")");
    ["effect", "effect_params"].into_iter().map(|key| Unused { key, reason: reason.clone() }).collect()
}

/// The fields an RGB device does not use: the keys of other backends, the LED layout's options of
/// other layouts, and the canvas coordinates of a device placed on the desktop (or the other way
/// round).
#[must_use]
pub fn rgb_device_fields(device: &Table) -> Vec<Unused> {
    let mut out = Vec::new();
    if let Some(backend) = device.get("backend").and_then(Value::as_str).and_then(RgbBackend::from_name) {
        for key in RGB_BACKEND_KEYS.into_iter().filter(|k| !backend.uses(k)) {
            out.push(Unused { key, reason: format!("Not used by {} devices", backend.label()) });
        }
        // Only the addressable headers of a Fusion 2 board have a number of LEDs.
        let zone = device.get("zone").and_then(Value::as_str).map(Fusion2Zone::parse);
        if backend == RgbBackend::GigabyteFusion2 && !matches!(zone, Some(None | Some(Fusion2Zone::Strip(_)))) {
            out.push(Unused {
                key: "led_count",
                reason: "Only used by the D_LED zones (LED strips); the fixed zones have one colour each".into(),
            });
        }
        // A WLED zone is a segment of the controller: its LEDs come from there.
        let zoned = device.get("zone").and_then(Value::as_str).is_some_and(|z| !z.trim().is_empty());
        if backend == RgbBackend::Wled && zoned {
            out.push(Unused {
                key: "led_count",
                reason: "Not used with a zone: the LEDs of a WLED segment are read from the controller".into(),
            });
        }
    }
    let layout = device.get("layout").and_then(|v| v.clone().try_into::<LedLayout>().ok()).unwrap_or_default();
    if layout != LedLayout::Matrix {
        out.push(Unused { key: "columns", reason: "Only used with the LED layout \"matrix\"".into() });
    }
    if layout != LedLayout::Custom {
        out.push(Unused { key: "leds", reason: "Only used with the LED layout \"custom\"".into() });
    }
    if layout != LedLayout::Ring {
        out.push(Unused { key: "start_corner", reason: "Only used with the LED layout \"ring\"".into() });
    }
    if device.contains_key("position") {
        for key in ["x", "y", "width", "height"] {
            out.push(Unused { key, reason: "Not used with position (the device is placed on the desktop)".into() });
        }
    } else {
        out.push(Unused { key: "size", reason: "Only used together with position".into() });
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tessera_core::Rect;
    use tessera_core::snapshot::MonitorSnapshot;

    use super::*;
    use crate::device_layout::LiveDevice;

    fn table(text: &str) -> Table {
        toml::from_str(text).unwrap()
    }

    fn values(c: &Choices) -> Vec<Value> {
        c.items.iter().map(|c| c.value.clone()).collect()
    }

    fn s(text: &str) -> Value {
        Value::String(text.into())
    }

    #[test]
    fn sources_are_registered_by_pattern() {
        let at = |p: &str| source_for(&KeyPath::parse(p));
        assert_eq!(at("rules[2].monitor"), Some(Source::Monitors));
        assert_eq!(at("rgb.devices[0].match"), Some(Source::RgbMatch));
        assert_eq!(at("wallpaper.scenes.lake.background"), Some(Source::WallpaperPackages));
        assert_eq!(at("wallpaper.scenes.lake.background.fallback"), Some(Source::WallpaperPackages));
        assert_eq!(at("wallpaper.schedule[1].playlist[3]"), Some(Source::Wallpapers));
        assert_eq!(at("bar.overrides[0].monitors[1]"), Some(Source::Monitors));
        assert_eq!(at("rules[2].name"), None);
        assert_eq!(at("rgb.devices"), None);
        let schema = crate::schema::Schema::new(crate::backend::config::schema_json());
        for (pattern, _) in SOURCES {
            let concrete = pattern.replace("[]", "[0]").replace('*', "x");
            assert!(schema.node_at(&KeyPath::parse(&concrete), None).is_some(), "{pattern} is a key of the schema");
        }
        assert_eq!(key_source_for(&KeyPath::parse("hotkeys.bindings.\"alt+q\".apps")), Some(Source::OpenExes));
        assert_eq!(key_source_for(&KeyPath::parse("wallpaper.params")), Some(Source::WallpaperPackages));
        assert_eq!(key_source_for(&KeyPath::parse("wallpaper.scenes")), None);
        for (pattern, _) in KEY_SOURCES {
            let concrete = pattern.replace("[]", "[0]").replace('*', "x");
            let node = schema.node_at(&KeyPath::parse(&concrete), None);
            assert!(node.is_some_and(|n| n.is_map()), "{pattern} is a map");
        }
        let filters = FIELD_FILTERS.iter().map(|(p, _)| *p);
        for pattern in filters {
            let concrete = pattern.replace("[]", "[0]").replace('*', "x");
            assert!(schema.node_at(&KeyPath::parse(&concrete), None).is_some(), "{pattern} is a key of the schema");
        }
    }

    /// A bar widget shows the options of its kind: from `type`, or from its name for a built-in
    /// widget without a table (B2).
    #[test]
    fn bar_widget_fields_per_kind() {
        let unused = |name: &str, text: &str| -> Vec<&'static str> {
            bar_widget_fields(name, &table(text)).into_iter().map(|u| u.key).collect()
        };
        let clock = unused("clock", "");
        assert!(clock.contains(&"menu") && clock.contains(&"interval_ms") && clock.contains(&"path"), "{clock:?}");
        assert!(!clock.contains(&"week_start") && !clock.contains(&"tooltip") && !clock.contains(&"format"));
        let disk = unused("data", "type = \"disk\"\n");
        assert!(!disk.contains(&"path") && !disk.contains(&"warning") && disk.contains(&"command"), "{disk:?}");
        assert!(unused("clock", "type = \"cpu\"\n").contains(&"week_start"), "the type wins over the name");
        assert!(unused("mystery", "").is_empty() && unused("x", "type = \"nope\"\n").is_empty(), "unknown kinds");
        for kind in WidgetKind::ALL {
            let keys = unused(kind.name(), "");
            for key in WIDGET_KIND_KEYS {
                assert_eq!(keys.contains(&key), !kind.uses(key), "{kind:?} {key}");
            }
        }
        assert_eq!(bar_widget_fields("power", &Table::new())[0].reason, "Not used by power widgets");
        // Through the filter table, also without a table in the file.
        let path = KeyPath::parse("bar.widgets.weather");
        assert!(unused_fields(&path, None).iter().any(|u| u.key == "menu"));
        assert!(!unused_fields(&path, None).iter().any(|u| u.key == "location"));
        let config = table("[bar.widgets.mine]\ntype = \"cpu\"\n");
        let at = KeyPath::parse("bar.widgets.mine");
        assert!(unused_fields(&at, Known::config(&config).value(&at)).iter().any(|u| u.key == "label"));
    }

    /// The drives of a disk widget, the states of an `icons` table (B7, B8).
    #[test]
    fn drives_and_icon_states() {
        let config = table("[layouts.wide]\ncolumns = [{ width = 50 }]\n[bar.widgets.ws2]\ntype = \"workspaces\"\n");
        let known = Known::config(&config);
        let path = KeyPath::parse("bar.widgets.disk.path");
        assert_eq!(source_for(&path), Some(Source::Drives));
        assert!(!choices(Source::Drives, &path, &known).available, "not listed yet: a text field");
        let drives = ["C:\\".to_owned(), "D:\\".to_owned()];
        let listed = choices(Source::Drives, &path, &Known { drives: Some(&drives), ..known });
        assert_eq!(values(&listed), [s("C:\\"), s("D:\\")]);
        assert!(listed.open, "folders can be typed");
        let icons = KeyPath::parse("bar.widgets.layout.icons");
        assert_eq!(key_source_for(&icons), Some(Source::BarIconKeys));
        let layout = values(&choices(Source::BarIconKeys, &icons, &known));
        for name in ["bsp", "scrolling", "monocle", "floating", "paused", "custom", "custom:wide"] {
            assert!(layout.contains(&s(name)), "{name}: {layout:?}");
        }
        let ws = choices(Source::BarIconKeys, &KeyPath::parse("bar.widgets.ws2.icons"), &known);
        assert!(ws.available && ws.items.is_empty() && ws.open, "no workspace names configured");
        assert!(!choices(Source::BarIconKeys, &KeyPath::parse("bar.widgets.cpu.icons"), &known).available);
    }

    /// Without the package lists, the built-in packages are offered (and said so); the scenes of
    /// the file come first.
    #[test]
    fn packages_with_and_without_the_lists() {
        let config = table("[wallpaper.scenes.lake]\nbackground = \"aurora\"\n");
        let path = KeyPath::parse("wallpaper.default");
        let c = choices(Source::Wallpapers, &path, &Known::config(&config));
        assert!(c.available && c.open && c.note.is_some());
        assert_eq!(c.items[0].value, s("lake"));
        assert!(c.items.iter().any(|i| i.value == s("aurora")), "built-in");
        let installed = Packages {
            wallpapers: vec![Package {
                name: "neon".into(),
                description: "Neon lines".into(),
                params: Vec::new(),
                error: None,
            }],
            effects: Vec::new(),
            from_service: true,
        };
        let known = Known { packages: Some(&installed), ..Known::config(&config) };
        let c = choices(Source::Wallpapers, &path, &known);
        assert_eq!(values(&c), [s("lake"), s("neon")]);
        assert_eq!((c.note.as_deref(), c.items[1].hint.as_deref()), (None, Some("Neon lines")));
        assert_eq!(values(&choices(Source::WallpaperPackages, &path, &known)), [s("neon")], "no scenes");
        assert!(choices(Source::Effects, &path, &known).items.is_empty());
    }

    fn snapshot() -> StateSnapshot {
        let monitor = |index: usize, name: &str, alias: Option<&str>| MonitorSnapshot {
            index,
            id: format!("\\\\?\\DISPLAY#{name}#{index}"),
            name: name.into(),
            alias: alias.map(str::to_owned),
            rect: Rect::new(0, 0, 1920, 1080),
            work_area: Rect::new(0, 0, 1920, 1040),
            dpi: 96,
            focused_workspace: 0,
            workspaces: Vec::new(),
        };
        StateSnapshot {
            monitors: vec![monitor(0, "DELL U2720Q", Some("left")), monitor(1, "LG 27GL850", None)],
            ..StateSnapshot::default()
        }
    }

    #[test]
    fn monitors_with_and_without_tessera() {
        let config = table("[[monitors]]\nname = \"left\"\n[[monitors]]\nname = \" \"\n");
        let path = KeyPath::parse("rules[0].monitor");
        let c = choices(Source::Monitors, &path, &Known::config(&config));
        assert_eq!(values(&c), [s("left")], "the configured names");
        assert!(c.available && c.note.is_some());
        let none = choices(Source::Monitors, &path, &Known::config(&Table::new()));
        assert!(!none.available && none.items.is_empty() && none.note.is_some(), "a text field with a hint");
        let state = snapshot();
        let known = Known { snapshot: Some(&state), ..Known::config(&config) };
        let c = choices(Source::Monitors, &path, &known);
        assert_eq!(values(&c), [s("left"), Value::Integer(0), Value::Integer(1)]);
        assert_eq!(c.items[1].label, "0: left");
        assert_eq!(c.items[2].label, "1: LG 27GL850");
        assert_eq!(c.note, None);
        let idx = choices(Source::MonitorIndex, &path, &known);
        assert_eq!(values(&idx), [Value::Integer(0), Value::Integer(1)]);
        assert!(!choices(Source::MonitorIndex, &path, &Known::config(&config)).available);
        assert_eq!(values(&choices(Source::MonitorNames, &path, &known)), [s("DELL U2720Q"), s("LG 27GL850")]);
        assert!(choices(Source::MonitorIds, &path, &known).items[0].label.contains("DISPLAY#DELL"));
        // From the FX service when the window manager was not asked.
        let rgb = LiveData {
            monitors: vec![crate::device_layout::Monitor {
                index: 0,
                id: "id0".into(),
                name: "left".into(),
                rect: tessera_config::desktop_space::DesktopRect::new(0.0, 0.0, 1920.0, 1080.0),
                primary: true,
            }],
            ..LiveData::default()
        };
        let empty = Table::new();
        let known = Known { rgb: Some(&rgb), ..Known::config(&empty) };
        assert_eq!(values(&choices(Source::MonitorIndex, &path, &known)), [Value::Integer(0)]);
    }

    #[test]
    fn workspaces_groups_and_widgets() {
        let config = table(
            "[general]\ndefault_workspaces = [\"1\", \"web\"]\n[[rules]]\nexe = \"a\"\nstack = \"chat\"\n\
             [bar.widgets.cpu2]\ntype = \"cpu\"\n",
        );
        let known = Known::config(&config);
        let p = KeyPath::parse("rules[0].workspace");
        let ws = choices(Source::Workspaces, &p, &known);
        assert_eq!(values(&ws), [s("1"), s("web")]);
        assert!(ws.open && ws.note.is_some());
        assert_eq!(values(&choices(Source::StackGroups, &p, &known)), [s("chat")]);
        let widgets = choices(Source::BarWidgets, &p, &known);
        assert_eq!(widgets.items[0].value, s("cpu2"));
        assert!(widgets.items.iter().any(|c| c.value == s("clock")) && !widgets.open);
        assert!(!choices(Source::OpenExes, &p, &known).available);
        assert!(!choices(Source::CommunityEntries, &p, &known).available);
        let fonts = choices(Source::Fonts, &p, &known);
        assert!(fonts.open && fonts.items.iter().any(|c| c.value == s("Segoe Fluent Icons")));
        let window = |exe: &str, class: &str| OpenWindow {
            id: 1,
            exe: exe.into(),
            class: class.into(),
            title: "Chat".into(),
            location: String::new(),
            monitor: None,
            workspace: None,
            floating: false,
        };
        let windows = [window("Discord.exe", "Chrome_WidgetWin_1"), window("discord.exe", "Other")];
        let known = Known { windows: &windows, ..known };
        assert_eq!(values(&choices(Source::OpenExes, &p, &known)), [s("Discord.exe")], "once, ignoring case");
        assert_eq!(values(&choices(Source::OpenClasses, &p, &known)), [s("Chrome_WidgetWin_1"), s("Other")]);
    }

    #[test]
    fn rgb_match_and_zone_follow_the_backend() {
        let config = table(
            "[[rgb.devices]]\nname = \"ram\"\nbackend = \"openrgb\"\n\
             [[rgb.devices]]\nname = \"board\"\nbackend = \"gigabyte-fusion2\"\n\
             [[rgb.devices]]\nname = \"mouse\"\nbackend = \"roccat\"\n",
        );
        let at = |i: usize, key: &str| KeyPath::parse(&format!("rgb.devices[{i}].{key}"));
        let known = Known::config(&config);
        let zone = choices(Source::RgbZone, &at(1, "zone"), &known);
        assert_eq!(zone.items.len(), 12);
        assert!(!zone.open && zone.items[0].value == s("D_LED1"));
        assert!(!choices(Source::RgbZone, &at(0, "zone"), &known).available, "OpenRGB zones are typed");
        let m = choices(Source::RgbMatch, &at(0, "match"), &known);
        assert!(!m.available && m.note.as_deref().is_some_and(|n| n.contains("FX service")));
        let rgb = LiveData {
            devices: vec![
                LiveDevice {
                    name: "Trident Z Neo".into(),
                    backend: RgbBackend::Openrgb,
                    state: "connected".into(),
                    led_count: Some(8),
                    geometry: None,
                    error: None,
                    controller: Some("Trident Z Neo #2".into()),
                    problem: None,
                    activity: tessera_rgb::Activity::default(),
                },
                LiveDevice {
                    name: "mouse".into(),
                    backend: RgbBackend::Roccat,
                    state: "connected".into(),
                    led_count: Some(11),
                    geometry: None,
                    error: None,
                    controller: None,
                    problem: None,
                    activity: tessera_rgb::Activity::default(),
                },
            ],
            ..LiveData::default()
        };
        let known = Known { rgb: Some(&rgb), ..Known::config(&config) };
        let m = choices(Source::RgbMatch, &at(0, "match"), &known);
        assert_eq!(values(&m), [s("Trident Z Neo #2")]);
        assert_eq!(m.items[0].hint.as_deref(), Some("8 LEDs"));
        assert!(!choices(Source::RgbMatch, &at(2, "match"), &known).available, "no USB list yet");
        let usb = [
            UsbChoice { id: "1e7d:2e2c".into(), name: "Roccat Kone Aimo".into(), backend: Some(RgbBackend::Roccat) },
            UsbChoice { id: "1b1c:0c17".into(), name: "H115i".into(), backend: Some(RgbBackend::CorsairHydro) },
        ];
        let known = Known { usb: Some(&usb), ..known };
        let m = choices(Source::RgbMatch, &at(2, "match"), &known);
        assert_eq!(values(&m), [s("1e7d:2e2c")], "only the devices of the backend");
        assert_eq!(m.items[0].label, "1e7d:2e2c (Roccat Kone Aimo)");
        assert!(m.find(&s("1e7d:2e2c")).is_some() && m.find(&s("x")).is_none());
    }

    /// An RGB device shows the fields of its backend (and of its LED layout and placement).
    #[test]
    fn rgb_device_fields_per_backend() {
        let unused =
            |text: &str| -> Vec<&'static str> { rgb_device_fields(&table(text)).into_iter().map(|u| u.key).collect() };
        let cooler = unused("name = \"c\"\nbackend = \"corsair-hydro\"\n");
        for key in
            ["host", "port", "token", "layout_file", "zone", "led_count", "razer_device", "columns", "leds", "size"]
        {
            assert!(cooler.contains(&key), "{key}: {cooler:?}");
        }
        assert!(!cooler.contains(&"match") && !cooler.contains(&"x") && !cooler.contains(&"brightness"));
        let wled = unused("name = \"s\"\nbackend = \"wled\"\nlayout = \"matrix\"\nposition = [0, 0]\n");
        assert!(!wled.contains(&"host") && !wled.contains(&"led_count") && !wled.contains(&"columns"));
        assert!(wled.contains(&"match") && wled.contains(&"x") && !wled.contains(&"size"));
        for backend in RgbBackend::ALL {
            // A Fusion 2 device without a zone drives the fixed zones (no led_count, see below).
            let keys = unused(&format!("name = \"d\"\nbackend = \"{}\"\nzone = \"D_LED1\"\n", backend.name()));
            for key in RGB_BACKEND_KEYS {
                // A WLED device with a zone takes its LEDs from the segment (see below).
                let zone_leds = backend == RgbBackend::Wled && key == "led_count";
                assert_eq!(keys.contains(&key), zone_leds || !backend.uses(key), "{backend:?} {key}");
            }
        }
        let board = |zone: &str| unused(&format!("name = \"b\"\nbackend = \"gigabyte-fusion2\"\n{zone}"));
        assert!(board("").contains(&"led_count"), "the fixed zones of the board");
        assert!(board("zone = \"LED3\"\n").contains(&"led_count"), "a fixed zone");
        assert!(!board("zone = \"d_led2\"\n").contains(&"led_count"), "an LED strip");
        assert!(!board("zone = \"ARGB\"\n").contains(&"led_count"), "unknown: the problems list reports it");
        assert!(!board("").contains(&"zone"));
        // WLED: the whole strip has an LED count, a zone (segment) does not.
        let strip = |extra: &str| unused(&format!("name = \"s\"\nbackend = \"wled\"\n{extra}"));
        assert!(!strip("").contains(&"led_count") && !strip("").contains(&"zone"));
        assert!(strip("zone = \"Zone 1\"\n").contains(&"led_count"));
        assert!(!strip("zone = \" \"\n").contains(&"led_count"), "an empty zone is the whole strip");
        // The start corner belongs to a ring.
        assert!(strip("").contains(&"start_corner"));
        assert!(!strip("layout = \"ring\"\n").contains(&"start_corner"));
        let reason = rgb_device_fields(&table("name = \"m\"\nbackend = \"hyperx-mic\"\n"));
        assert_eq!(reason[0].reason, "Not used by HyperX microphone devices");
        assert!(unused("name = \"d\"\nbackend = \"nope\"\n").iter().all(|k| !RGB_BACKEND_KEYS.contains(k)));
        let path = KeyPath::parse("rgb.devices[0]");
        let device = Value::Table(table("name = \"d\"\nbackend = \"razer\"\n"));
        assert!(unused_fields(&path, Some(&device)).iter().any(|u| u.key == "host"));
        assert!(unused_fields(&KeyPath::parse("rgb.openrgb"), Some(&device)).is_empty(), "no filter");
    }

    /// P6v9-N9: a schedule entry shows the interval and shuffling only for a playlist of two or
    /// more wallpapers, and no single wallpaper next to a playlist.
    #[test]
    fn schedule_fields_follow_the_playlist() {
        let unused =
            |text: &str| -> Vec<&'static str> { schedule_fields(&table(text)).into_iter().map(|u| u.key).collect() };
        assert_eq!(unused("wallpaper = \"aurora\"\n"), ["interval_minutes", "shuffle"]);
        assert_eq!(unused(""), ["interval_minutes", "shuffle"], "a new entry: wallpaper or playlist");
        assert_eq!(unused("playlist = [\"a\"]\n"), ["interval_minutes", "shuffle", "wallpaper"]);
        assert_eq!(unused("playlist = [\"a\", \"b\"]\ninterval_minutes = 30\n"), ["wallpaper"]);
        let entry = Value::Table(table("wallpaper = \"aurora\"\nshuffle = true\n"));
        let found = unused_fields(&KeyPath::parse("wallpaper.schedule[0]"), Some(&entry));
        assert!(found.iter().any(|u| u.key == "shuffle" && u.reason.contains("two or more")), "{found:?}");
    }

    /// P6v9-N2: a Fusion 2 zone in another spelling that Tessera reads the same is the listed zone.
    #[test]
    fn zone_spellings() {
        let zone = Spelling::Fusion2Zone;
        for spelling in ["D_LED1", "d_led1", "DLED 1", "d-led1"] {
            assert!(zone.same(&s("D_LED1"), &s(spelling)), "{spelling}");
        }
        assert!(!zone.same(&s("D_LED1"), &s("D_LED2")) && !zone.same(&s("LED1"), &s("D_LED1")));
        assert!(!zone.same(&s("D_LED1"), &s("Logo")), "another name is not a zone");
        assert!(!Spelling::Exact.same(&s("D_LED1"), &s("d_led1")));
        let config = table("[[rgb.devices]]\nname = \"b\"\nbackend = \"gigabyte-fusion2\"\n");
        let c = choices(Source::RgbZone, &KeyPath::parse("rgb.devices[0].zone"), &Known::config(&config));
        assert_eq!(c.find(&s("led5")).map(|c| c.label.as_str()), Some("LED5"));
    }

    /// C14: the effect and its parameters apply only with `source = "effect"` (the default);
    /// the sampled monitor always applies.
    #[test]
    fn rgb_fields_follow_the_source() {
        let unused =
            |text: &str| -> Vec<&'static str> { rgb_fields(&table(text)).into_iter().map(|u| u.key).collect() };
        assert!(unused("").is_empty() && unused("source = \"effect\"\n").is_empty());
        for source in ["wallpaper", "screen", "off"] {
            assert_eq!(unused(&format!("source = \"{source}\"\n")), ["effect", "effect_params"], "{source}");
        }
        assert!(!unused("source = \"screen\"\n").contains(&"sample_monitor"));
        let rgb = Value::Table(table("source = \"wallpaper\"\neffect = \"rainbow\"\n"));
        assert!(unused_fields(&KeyPath::parse("rgb"), Some(&rgb)).iter().any(|u| u.key == "effect"));
    }

    /// C10: the times of a schedule every half hour and the usual render heights, both open.
    #[test]
    fn times_of_day_and_render_heights() {
        let config = Table::new();
        let known = Known::config(&config);
        let at = |p: &str| source_for(&KeyPath::parse(p));
        assert_eq!(at("wallpaper.schedule[2].from"), Some(Source::TimesOfDay));
        assert_eq!(at("wallpaper.schedule[0].to"), Some(Source::TimesOfDay));
        assert_eq!(at("wallpaper.max_render_height"), Some(Source::RenderHeights));
        let times = choices(Source::TimesOfDay, &KeyPath::parse("wallpaper.schedule[0].from"), &known);
        assert_eq!(times.items.len(), 49);
        assert_eq!((times.items[0].value.clone(), times.items[45].value.clone()), (s("00:00"), s("22:30")));
        assert_eq!(times.items[48].value, s("24:00"));
        assert!(times.open && times.available);
        let heights = choices(Source::RenderHeights, &KeyPath::parse("wallpaper.max_render_height"), &known);
        assert_eq!(values(&heights), [0, 720, 1080, 1440, 2160].map(Value::Integer));
        assert_eq!(heights.items[0].label, "no limit");
        assert!(heights.open, "other heights (240–4320) can be typed");
    }

    /// C4: the USB devices of a backend, with a note when none of its devices was found; a
    /// Fusion 2 zone explains "not set".
    #[test]
    fn usb_matches_and_fusion2_zones_explain_themselves() {
        let config = table(
            "[[rgb.devices]]\nname = \"mic\"\nbackend = \"hyperx-mic\"\n\
             [[rgb.devices]]\nname = \"b\"\nbackend = \"gigabyte-fusion2\"\n",
        );
        let usb = [UsbChoice { id: "1e7d:2e2c".into(), name: "Roccat".into(), backend: Some(RgbBackend::Roccat) }];
        let known = Known { usb: Some(&usb), ..Known::config(&config) };
        let m = choices(Source::RgbMatch, &KeyPath::parse("rgb.devices[0].match"), &known);
        assert!(m.available && m.items.is_empty());
        assert!(m.note.as_deref().is_some_and(|n| n.contains("No HyperX microphone device was found")), "{m:?}");
        let zone = choices(Source::RgbZone, &KeyPath::parse("rgb.devices[1].zone"), &known);
        assert!(zone.note.as_deref().is_some_and(|n| n.contains("fixed zones")));
    }
}
