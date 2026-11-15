//! The widget model: one [`Widget`] per widget instance of a bar.
//!
//! A widget turns the current [`Context`] (system values, window manager state, time) into a
//! [`WidgetView`]: a list of [`Cell`]s (one per clickable element; the workspaces widget has
//! one per workspace) made of text and icon [`Span`]s with a colour [`Tone`]. Views are
//! compared after every refresh, so an unchanged widget never causes a redraw.
//!
//! Clicks are resolved by [`Widget::action`]: a configured `on_*` action wins, otherwise the
//! kind's built-in behaviour applies (see `docs/bar.md`).

use std::borrow::Cow;
use std::time::Duration;

use chrono::{DateTime, FixedOffset};
use tessera_config::bar::{BarAction, WidgetAction, WidgetActions, WidgetConfig, WidgetKind};
use tessera_core::command::Cycle;
use tessera_core::snapshot::MonitorSnapshot;
use tessera_core::{Command, Layout, StateSnapshot};

use crate::format::{ClockFormat, Span, Template, Value, plain_text, truncate_spans};
use crate::lyrics::{self, LyricsInfo, LyricsQuery, LyricsStatus};
use crate::metrics::{self, BatteryState, PlaybackState, WifiState};
use crate::sources::{self, SystemValues};
use crate::taskbar;
use crate::text;
use crate::weather::{self, WeatherQuery};
use crate::workspaces;

/// Glyphs of the default icons (Segoe Fluent Icons code points; most also exist in Segoe MDL2
/// Assets on Windows 10).
pub mod icons {
    /// `CPU`.
    pub const CPU: &str = "\u{EEA1}";
    /// `RAM`.
    pub const MEMORY: &str = "\u{EEA0}";
    /// `HardDrive`.
    pub const DISK: &str = "\u{EDA2}";
    /// `Network`.
    pub const NETWORK: &str = "\u{E968}";
    /// `KeyboardClassic`.
    pub const KEYBOARD: &str = "\u{E765}";
    /// `Recent`.
    pub const UPTIME: &str = "\u{E823}";
    /// `PowerButton`.
    pub const POWER: &str = "\u{E7E8}";
    /// `Play`.
    pub const PLAY: &str = "\u{E768}";
    /// `Pause`.
    pub const PAUSE: &str = "\u{E769}";
    /// `Mute`.
    pub const MUTE: &str = "\u{E74F}";
    /// `Volume0` … `Volume3`.
    pub const VOLUME: [&str; 4] = ["\u{E992}", "\u{E993}", "\u{E994}", "\u{E995}"];
    /// `Battery0` … `Battery9`, `Battery10`.
    pub const BATTERY: [&str; 11] = [
        "\u{E850}", "\u{E851}", "\u{E852}", "\u{E853}", "\u{E854}", "\u{E855}", "\u{E856}", "\u{E857}", "\u{E858}",
        "\u{E859}", "\u{E83F}",
    ];
    /// `BatteryCharging0` … `BatteryCharging9`, `BatteryCharging10`.
    pub const BATTERY_CHARGING: [&str; 11] = [
        "\u{E85A}", "\u{E85B}", "\u{E85C}", "\u{E85D}", "\u{E85E}", "\u{E85F}", "\u{E860}", "\u{E861}", "\u{E862}",
        "\u{E83E}", "\u{EA93}",
    ];
    /// `BatteryUnknown`.
    pub const BATTERY_UNKNOWN: &str = "\u{E996}";
    /// `Microphone`.
    pub const MICROPHONE: &str = "\u{E720}";
    /// `MicOff`.
    pub const MICROPHONE_OFF: &str = "\u{EC54}";
    /// `Wifi1`, `Wifi2`, `Wifi3`, `Wifi` (one to four bars).
    pub const WIFI: [&str; 4] = ["\u{E872}", "\u{E873}", "\u{E874}", "\u{E701}"];
    /// `Bluetooth`.
    pub const BLUETOOTH: &str = "\u{E702}";
    /// `Brightness`.
    pub const BRIGHTNESS: &str = "\u{E706}";
    /// `TVMonitor`.
    pub const GPU: &str = "\u{E7F4}";
    /// `ChevronUp`.
    pub const TRAY: &str = "\u{E70E}";
    /// `MusicNote`.
    pub const LYRICS: &str = "\u{EC4F}";
}

/// Maximum length of a sanitised window title or media text.
const MAX_EXTERNAL_TEXT: usize = 512;

/// Section of the bar a widget is placed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Section {
    /// Left aligned.
    #[default]
    Left,
    /// Centred.
    Center,
    /// Right aligned.
    Right,
}

/// Colour role of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tone {
    /// The widget's (or bar's) foreground colour.
    #[default]
    Normal,
    /// De-emphasised (empty workspaces, muted volume, separators).
    Muted,
    /// The `warning` threshold was reached.
    Warning,
    /// The `critical` threshold was reached.
    Critical,
    /// Highlighted with the accent colour (focused workspace).
    Active,
}

/// One clickable element of a widget.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Cell {
    /// Text and icon runs (of an image cell: what is drawn while the image is not available).
    pub spans: Vec<Span>,
    /// Colour role.
    pub tone: Tone,
    /// Workspace index of a workspace button.
    pub target: Option<usize>,
    /// The layout may truncate the cell when the bar is too narrow.
    pub shrinkable: bool,
    /// A program icon drawn instead of the text (taskbar buttons).
    pub image: Option<CellImage>,
    /// Tooltip of this cell (empty: the widget's tooltip).
    pub tooltip: String,
}

/// The program icon of a taskbar button.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct CellImage {
    /// Identifies the icon (the button's [`crate::taskbar::TaskWindow::group_key`]).
    pub key: String,
    /// The executable the icon is read from (may be empty).
    pub exe: String,
    /// A window of the program, whose class icon is tried first (`0`: none).
    pub window: u64,
    /// Width and height in DIPs.
    pub size: u32,
    /// Number of windows behind the button (drawn as a stack from two on).
    pub windows: u8,
}

/// What a widget currently shows. No cells means the widget is hidden.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct WidgetView {
    /// The cells, left to right.
    pub cells: Vec<Cell>,
    /// Tooltip text (empty: none).
    pub tooltip: String,
}

impl WidgetView {
    /// The widget has nothing to show.
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.cells.is_empty()
    }
}

/// Everything a widget is rendered from.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    /// Latest values of the data sources.
    pub values: &'a SystemValues,
    /// Window manager state (`None` while the daemon is not connected).
    pub state: Option<&'a StateSnapshot>,
    /// The bar's monitor in the window manager state.
    pub monitor: Option<&'a MonitorSnapshot>,
    /// Current local time.
    pub now: DateTime<FixedOffset>,
    /// The `cycle-layout` order (`[layout] cycle`).
    pub layout_cycle: &'a [Layout],
    /// The window manager daemon is known not to be running (the window manager widgets show
    /// their `offline_label`).
    pub offline: bool,
}

/// A mouse gesture on a widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gesture {
    /// Left button released.
    Left,
    /// Right button released.
    Right,
    /// Middle button released.
    Middle,
    /// Wheel rotated away from the user.
    ScrollUp,
    /// Wheel rotated towards the user.
    ScrollDown,
}

/// A level the bar can show and change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    /// Output volume of the default playback device.
    Volume,
    /// Input volume of the default recording device.
    Microphone,
    /// Brightness of the built-in display.
    Brightness,
}

impl Level {
    /// The level shown by a widget kind.
    #[must_use]
    pub const fn of(kind: WidgetKind) -> Option<Self> {
        match kind {
            WidgetKind::Volume => Some(Self::Volume),
            WidgetKind::Microphone => Some(Self::Microphone),
            WidgetKind::Brightness => Some(Self::Brightness),
            _ => None,
        }
    }

    /// The default scroll step in percentage points.
    #[must_use]
    pub const fn default_step(self) -> u8 {
        match self {
            Self::Volume | Self::Microphone => 2,
            Self::Brightness => 5,
        }
    }

    /// The step of a widget whose `step` option is `configured`: the default when it is not
    /// given, at least 1 and at most 100.
    #[must_use]
    pub fn step(self, configured: Option<u8>) -> u8 {
        configured.unwrap_or(self.default_step()).clamp(1, 100)
    }
}

/// The popup of a widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PopupKind {
    /// The calendar of a clock.
    Calendar,
    /// The slider of a level.
    Level(Level),
    /// The power menu.
    PowerMenu,
}

impl PopupKind {
    /// The popup of a widget kind.
    #[must_use]
    pub const fn of(kind: WidgetKind) -> Option<Self> {
        match kind {
            WidgetKind::Clock => Some(Self::Calendar),
            WidgetKind::Power => Some(Self::PowerMenu),
            _ => match Level::of(kind) {
                Some(level) => Some(Self::Level(level)),
                None => None,
            },
        }
    }
}

/// What a gesture does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing.
    None,
    /// Send commands to the window manager (in order).
    Commands(Vec<Command>),
    /// Switch between `format` and `alt_format`.
    ToggleAlt,
    /// Change a level by this many percentage points.
    Step(Level, i8),
    /// Toggle mute of a level.
    ToggleMute(Level),
    /// Play/pause the current media session.
    MediaPlayPause,
    /// Skip to the next track.
    MediaNext,
    /// Skip to the previous track.
    MediaPrevious,
    /// Open (or close) a popup.
    Popup(PopupKind),
    /// Sample the widget's source now.
    Refresh,
    /// Open the overflow of the notification area ("show hidden icons").
    ShowHiddenIcons,
    /// Restore (if minimized) and bring to the front a window the window manager does not manage.
    ActivateWindow(u64),
    /// Minimize a window.
    MinimizeWindow(u64),
    /// Show a menu of windows; the chosen entry's action runs.
    WindowMenu(Vec<WindowMenuEntry>),
    /// Several actions in order.
    Many(Vec<Action>),
}

/// An entry of a [`Action::WindowMenu`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowMenuEntry {
    /// The window title.
    pub title: String,
    /// Shown with a check mark (the foreground window).
    pub checked: bool,
    /// What choosing the entry does.
    pub action: Action,
}

/// The colour role for a value with optional thresholds. With `low_is_bad` (battery), values
/// at or below the thresholds are bad; otherwise values at or above them.
#[must_use]
pub fn severity(value: f32, warning: Option<f32>, critical: Option<f32>, low_is_bad: bool) -> Tone {
    if !value.is_finite() {
        return Tone::Normal;
    }
    let reached = |t: Option<f32>| t.is_some_and(|t| if low_is_bad { value <= t } else { value >= t });
    if reached(critical) {
        Tone::Critical
    } else if reached(warning) {
        Tone::Warning
    } else {
        Tone::Normal
    }
}

/// The default thresholds of a kind (only the battery has some: 20 % warning, 10 % critical).
#[must_use]
pub const fn default_thresholds(kind: WidgetKind) -> (Option<f32>, Option<f32>) {
    match kind {
        WidgetKind::Battery => (Some(20.0), Some(10.0)),
        _ => (None, None),
    }
}

/// The default format string of a kind.
#[must_use]
pub const fn default_format(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Workspaces => "{name}",
        WidgetKind::Layout => "{layout}",
        WidgetKind::Title => "{title}",
        WidgetKind::Clock => ClockFormat::DEFAULT,
        WidgetKind::Cpu
        | WidgetKind::Memory
        | WidgetKind::Disk
        | WidgetKind::Battery
        | WidgetKind::Gpu
        | WidgetKind::Brightness => "{icon} {percent}%",
        WidgetKind::Network => "{icon} \u{2193}{down} \u{2191}{up}",
        WidgetKind::Volume | WidgetKind::Microphone => "{icon} {volume}%",
        WidgetKind::Wifi | WidgetKind::Bluetooth | WidgetKind::Tray => "{icon}",
        WidgetKind::Weather => "{icon} {temp}{unit}",
        WidgetKind::Media => "{icon} {artist} \u{2013} {title}",
        WidgetKind::Lyrics => "{icon} {line}",
        WidgetKind::KeyboardLayout => "{icon} {lang}",
        WidgetKind::Uptime => "{icon} {uptime}",
        WidgetKind::Custom => "{icon} {output}",
        WidgetKind::Text => "{icon} {label}",
        WidgetKind::Separator => "{label}",
        WidgetKind::Power => "{icon}",
        // The buttons are program icons; `format` is not used.
        WidgetKind::Taskbar => "",
    }
}

/// The default alternative format of a kind (toggled with a left click).
#[must_use]
pub const fn default_alt_format(kind: WidgetKind) -> Option<&'static str> {
    match kind {
        WidgetKind::Clock => Some("%A, %d %B %Y  %H:%M"),
        WidgetKind::Memory => Some("{icon} {used} / {total}"),
        WidgetKind::Disk => Some("{icon} {free} free"),
        WidgetKind::Gpu => Some("{icon} {memory}"),
        WidgetKind::Wifi => Some("{icon} {ssid} {signal}%"),
        WidgetKind::Bluetooth => Some("{icon} {devices}"),
        WidgetKind::Weather => Some("{icon} {condition} {min}\u{2013}{max}{unit}"),
        _ => None,
    }
}

/// Media format used instead of the default when the artist is unknown.
const MEDIA_FORMAT_NO_ARTIST: &str = "{icon} {title}";

/// The default `offline_label` of a kind (shown while the window manager is not running).
#[must_use]
pub const fn default_offline_label(kind: WidgetKind) -> Option<&'static str> {
    match kind {
        WidgetKind::Workspaces => Some("Tessera offline"),
        _ => None,
    }
}

/// The key of a layout label in the `icons` table: the label itself (`bsp`, `monocle`,
/// `floating`, `paused`, `custom:wide`, ...), and `custom` for every custom layout.
fn layout_icon<'a>(icons: &'a std::collections::BTreeMap<String, String>, label: &str) -> Option<&'a str> {
    icons.get(label).or_else(|| label.starts_with("custom:").then(|| icons.get("custom")).flatten()).map(String::as_str)
}

/// The static default icon of a kind (kinds with state dependent icons return `""`).
#[must_use]
pub const fn default_icon(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Cpu => icons::CPU,
        WidgetKind::Memory => icons::MEMORY,
        WidgetKind::Disk => icons::DISK,
        WidgetKind::Network => icons::NETWORK,
        WidgetKind::KeyboardLayout => icons::KEYBOARD,
        WidgetKind::Uptime => icons::UPTIME,
        WidgetKind::Power => icons::POWER,
        WidgetKind::Bluetooth => icons::BLUETOOTH,
        WidgetKind::Brightness => icons::BRIGHTNESS,
        WidgetKind::Gpu => icons::GPU,
        WidgetKind::Tray => icons::TRAY,
        _ => "",
    }
}

/// Wi-Fi icon for a signal quality (one bar up to 25 %, four above 75 %).
#[must_use]
pub fn wifi_icon(signal: Option<u8>) -> &'static str {
    let bars = match signal.unwrap_or(100) {
        0..=25 => 0,
        26..=50 => 1,
        51..=75 => 2,
        _ => 3,
    };
    icons::WIFI[bars]
}

/// Battery icon for a charge level.
#[must_use]
pub fn battery_icon(percent: Option<u8>, charging: bool) -> &'static str {
    let Some(p) = percent else { return icons::BATTERY_UNKNOWN };
    let idx = usize::from(p.min(100)) / 10;
    let set = if charging { &icons::BATTERY_CHARGING } else { &icons::BATTERY };
    set.get(idx).copied().unwrap_or(icons::BATTERY_UNKNOWN)
}

/// Volume icon for a level.
#[must_use]
pub fn volume_icon(percent: u8, muted: bool) -> &'static str {
    match (muted, percent) {
        (true, _) => icons::MUTE,
        (false, 0) => icons::VOLUME[0],
        (false, 1..=33) => icons::VOLUME[1],
        (false, 34..=66) => icons::VOLUME[2],
        (false, _) => icons::VOLUME[3],
    }
}

/// A parsed format of either kind.
#[derive(Debug, Clone, PartialEq)]
enum Format {
    Plain(Template),
    Clock(ClockFormat),
}

impl Format {
    fn parse(kind: WidgetKind, src: &str, warnings: &mut Vec<String>, what: &str, name: &str) -> Self {
        if kind == WidgetKind::Clock {
            let (format, error) = ClockFormat::parse_or_default(src);
            if let Some(e) = error {
                warnings.push(format!("bar.widgets.{name}.{what}: {e}; using '{}'", ClockFormat::DEFAULT));
            }
            Self::Clock(format)
        } else {
            Self::Plain(Template::parse(src))
        }
    }
}

/// Placeholder values, icon and tone of a widget at one point in time.
struct Content<'a> {
    fields: Vec<(&'static str, Value<'a>)>,
    icon: Cow<'a, str>,
    tone: Tone,
    /// The default tooltip, for kinds whose tooltip leaves out unknown parts.
    tooltip: Option<String>,
}

impl<'a> Content<'a> {
    fn new(icon: impl Into<Cow<'a, str>>) -> Self {
        Self { fields: Vec::new(), icon: icon.into(), tone: Tone::Normal, tooltip: None }
    }

    fn with(mut self, name: &'static str, value: Value<'a>) -> Self {
        self.fields.push((name, value));
        self
    }

    fn lookup(&self, name: &str) -> Option<Value<'a>> {
        self.fields.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone())
    }
}

/// One widget instance of a bar.
#[derive(Debug, Clone)]
pub struct Widget {
    name: String,
    kind: WidgetKind,
    section: Section,
    config: WidgetConfig,
    format: Format,
    alt_format: Option<Format>,
    /// Workspaces: the formats of the focused, populated and empty buttons.
    state_formats: [Option<Template>; 3],
    tooltip: Option<Format>,
    /// Weather: the query the widget shows (`None` without a place).
    weather: Option<WeatherQuery>,
    /// Lyrics: the query whose lyrics the widget shows.
    lyrics: Option<LyricsQuery>,
    interval: Option<Duration>,
    warning: Option<f32>,
    critical: Option<f32>,
    alt: bool,
    view: WidgetView,
    warnings: Vec<String>,
}

impl Widget {
    /// Creates a widget from its configuration. Problems that do not prevent the widget from
    /// working (an invalid clock format) are reported by [`Widget::warnings`].
    #[must_use]
    pub fn new(name: &str, kind: WidgetKind, config: WidgetConfig, section: Section) -> Self {
        let mut warnings = Vec::new();
        let format_src = config.format.as_deref().unwrap_or(default_format(kind));
        let format = Format::parse(kind, format_src, &mut warnings, "format", name);
        let alt_src = config.alt_format.as_deref().or(default_alt_format(kind));
        let alt_format = alt_src.map(|src| Format::parse(kind, src, &mut warnings, "alt_format", name));
        let tooltip = config
            .tooltip
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|src| Format::parse(kind, src, &mut warnings, "tooltip", name));
        let (dw, dc) = default_thresholds(kind);
        let state = |f: &Option<String>| f.as_deref().filter(|_| kind == WidgetKind::Workspaces).map(Template::parse);
        let state_formats =
            [state(&config.active_format), state(&config.populated_format), state(&config.empty_format)];
        Self {
            name: name.to_owned(),
            kind,
            section,
            interval: sources::widget_interval(kind, config.interval_ms),
            warning: config.warning.or(dw),
            critical: config.critical.or(dc),
            format,
            alt_format,
            state_formats,
            tooltip,
            weather: (kind == WidgetKind::Weather).then(|| sources::weather_query(&config)).flatten(),
            lyrics: (kind == WidgetKind::Lyrics).then(|| crate::sources::lyrics_query(&config)),
            config,
            alt: false,
            view: WidgetView::default(),
            warnings,
        }
    }

    /// The name the widget is referenced by.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The resolved kind.
    #[must_use]
    pub const fn kind(&self) -> WidgetKind {
        self.kind
    }

    /// The section the widget is placed in.
    #[must_use]
    pub const fn section(&self) -> Section {
        self.section
    }

    /// The configuration.
    #[must_use]
    pub const fn config(&self) -> &WidgetConfig {
        &self.config
    }

    /// Refresh interval (`interval_ms` or the kind's default); `None` for event driven widgets.
    #[must_use]
    pub const fn interval(&self) -> Option<Duration> {
        self.interval
    }

    /// Non-fatal configuration problems.
    #[must_use]
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The current view.
    #[must_use]
    pub const fn view(&self) -> &WidgetView {
        &self.view
    }

    /// Whether the alternative format is active.
    #[must_use]
    pub const fn alt_active(&self) -> bool {
        self.alt
    }

    /// Whether the widget has an alternative format.
    #[must_use]
    pub const fn has_alt(&self) -> bool {
        self.alt_format.is_some()
    }

    /// Switches between `format` and `alt_format`. Returns `false` if there is no alternative.
    pub fn toggle_alt(&mut self) -> bool {
        if self.alt_format.is_none() {
            return false;
        }
        self.alt = !self.alt;
        true
    }

    /// Recomputes the view. Returns `true` if it changed (i.e. the bar must be redrawn).
    pub fn refresh(&mut self, ctx: &Context<'_>) -> bool {
        let view = self.compute(ctx);
        if view == self.view {
            return false;
        }
        self.view = view;
        true
    }

    fn active_format(&self) -> &Format {
        match (&self.alt_format, self.alt) {
            (Some(alt), true) => alt,
            _ => &self.format,
        }
    }

    /// The configured icon; `Some("")` explicitly removes the default icon.
    fn configured_icon(&self) -> Option<&str> {
        self.config.icon.as_deref()
    }

    fn shrinkable(&self) -> bool {
        matches!(
            self.kind,
            WidgetKind::Title
                | WidgetKind::Media
                | WidgetKind::Custom
                | WidgetKind::Text
                | WidgetKind::Wifi
                | WidgetKind::Bluetooth
        )
    }

    /// The single muted cell of a window manager widget while the daemon is not running.
    fn offline_view(&self) -> WidgetView {
        let label = self.config.offline_label.as_deref().or(default_offline_label(self.kind)).unwrap_or_default();
        let label = text::sanitize_line(label, MAX_EXTERNAL_TEXT);
        if label.trim().is_empty() {
            return WidgetView::default();
        }
        let spans = self.finish_spans(vec![Span::text(label)]);
        WidgetView {
            cells: vec![Cell { spans, tone: Tone::Muted, ..Cell::default() }],
            tooltip: "The window manager is not running".to_owned(),
        }
    }

    fn compute(&self, ctx: &Context<'_>) -> WidgetView {
        let wm = matches!(self.kind, WidgetKind::Workspaces | WidgetKind::Layout | WidgetKind::Title);
        if wm && ctx.offline && ctx.state.is_none() {
            return self.offline_view();
        }
        match self.kind {
            WidgetKind::Workspaces => self.workspaces_view(ctx),
            WidgetKind::Clock => self.clock_view(ctx),
            WidgetKind::Taskbar => self.taskbar_view(ctx),
            _ => match self.content(ctx) {
                Some(content) => self.single_view(&content),
                None => WidgetView::default(),
            },
        }
    }

    fn finish_spans(&self, mut spans: Vec<Span>) -> Vec<Span> {
        // Lyrics keep the end of a long line (the newest words) themselves.
        if let Some(max) = self.config.max_length.filter(|_| self.kind != WidgetKind::Lyrics) {
            truncate_spans(&mut spans, max);
        }
        spans
    }

    fn single_view(&self, content: &Content<'_>) -> WidgetView {
        // A state dependent icon from the `icons` table wins over the configured icon.
        let mapped = self.kind == WidgetKind::Layout && self.config.icons.is_some() && !content.icon.is_empty();
        let icon = if mapped { &content.icon } else { self.configured_icon().unwrap_or(&content.icon) };
        let spans = match self.active_format() {
            Format::Plain(t) => {
                let media_without_artist = self.kind == WidgetKind::Media
                    && self.config.format.is_none()
                    && !self.alt
                    && content.lookup("artist").is_none_or(|v| v == Value::text(""));
                if media_without_artist {
                    Template::parse(MEDIA_FORMAT_NO_ARTIST).render(icon, |n| content.lookup(n))
                } else {
                    t.render(icon, |n| content.lookup(n))
                }
            }
            // Only clock widgets have clock formats; they are rendered by `clock_view`.
            Format::Clock(_) => Vec::new(),
        };
        let spans = self.finish_spans(spans);
        if plain_text(&spans).trim().is_empty() && !spans.iter().any(|s| s.icon) {
            return WidgetView::default();
        }
        let tooltip = match &self.tooltip {
            Some(Format::Plain(t)) => {
                text::sanitize_line(&plain_text(&t.render("", |n| content.lookup(n))), MAX_EXTERNAL_TEXT)
            }
            // Only clock widgets have clock tooltips.
            Some(Format::Clock(_)) => String::new(),
            None => self.default_tooltip(content),
        };
        WidgetView {
            cells: vec![Cell { spans, tone: content.tone, shrinkable: self.shrinkable(), ..Cell::default() }],
            tooltip,
        }
    }

    fn default_tooltip(&self, content: &Content<'_>) -> String {
        if let Some(tooltip) = &content.tooltip {
            return tooltip.clone();
        }
        let src = match self.kind {
            WidgetKind::Title => "{title}",
            WidgetKind::Media => "{artist} \u{2013} {title}",
            WidgetKind::Battery => "{percent}% ({status}) {time}",
            WidgetKind::Network => "\u{2193} {down}   \u{2191} {up}",
            WidgetKind::Brightness => "Brightness {percent}%",
            WidgetKind::Tray => "Show hidden icons",
            _ => return String::new(),
        };
        let spans = Template::parse(src).render("", |n| content.lookup(n));
        let text = plain_text(&spans);
        text.trim_start_matches(['\u{2013}', ' ']).to_owned()
    }

    fn clock_view(&self, ctx: &Context<'_>) -> WidgetView {
        let icon = self.configured_icon().unwrap_or("");
        let spans = match self.active_format() {
            Format::Clock(c) => c.render(&ctx.now, icon),
            Format::Plain(t) => t.render(icon, |_| None),
        };
        let spans = self.finish_spans(spans);
        if spans.is_empty() {
            return WidgetView::default();
        }
        // Tooltips of clocks are strftime formats as well (parsed once in `new`).
        let tooltip = match &self.tooltip {
            Some(Format::Clock(c)) => plain_text(&c.render(&ctx.now, "")),
            Some(Format::Plain(_)) | None => String::new(),
        };
        WidgetView { cells: vec![Cell { spans, ..Cell::default() }], tooltip }
    }

    fn workspaces_view(&self, ctx: &Context<'_>) -> WidgetView {
        let Some(monitor) = ctx.monitor else { return WidgetView::default() };
        let Format::Plain(base) = self.active_format() else { return WidgetView::default() };
        let configured = self.configured_icon().unwrap_or("");
        let buttons = workspaces::workspace_buttons(monitor, self.config.hide_empty.unwrap_or(false));
        let cells = buttons
            .iter()
            .filter_map(|b| {
                let name = text::sanitize_line(&b.name, MAX_EXTERNAL_TEXT);
                // The alternative format (when toggled) applies to every button.
                let state = if b.focused {
                    0
                } else if b.occupied() {
                    1
                } else {
                    2
                };
                let template = if self.alt { base } else { self.state_formats[state].as_ref().unwrap_or(base) };
                let icon = self.config.icons.as_ref().and_then(|i| i.get(&b.name)).map_or(configured, String::as_str);
                #[allow(clippy::cast_precision_loss)]
                let spans = template.render(icon, |n| match n {
                    "name" => Some(Value::text(name.as_str())),
                    "index" => Some(Value::Number((b.index + 1) as f64)),
                    "windows" => Some(Value::Number(b.windows as f64)),
                    _ => None,
                });
                let spans = self.finish_spans(spans);
                (!spans.is_empty()).then(|| Cell {
                    spans,
                    tone: if b.focused {
                        Tone::Active
                    } else if b.occupied() {
                        Tone::Normal
                    } else {
                        Tone::Muted
                    },
                    target: Some(b.index),
                    ..Cell::default()
                })
            })
            .collect();
        WidgetView { cells, tooltip: String::new() }
    }

    /// The size of this taskbar's icons in DIPs.
    fn icon_size(&self) -> u32 {
        let sizes = tessera_config::bar::TASKBAR_ICON_SIZES;
        self.config
            .icon_size
            .unwrap_or(tessera_config::bar::DEFAULT_TASKBAR_ICON_SIZE)
            .clamp(*sizes.start(), *sizes.end())
    }

    /// The buttons of a taskbar on this bar.
    fn taskbar_groups<'a>(&self, ctx: &Context<'a>) -> Vec<taskbar::Group<'a>> {
        let Some(list) = ctx.values.tasks.as_ref() else { return Vec::new() };
        taskbar::groups(list, self.config.scope.unwrap_or_default(), ctx.state, ctx.monitor)
    }

    fn taskbar_view(&self, ctx: &Context<'_>) -> WidgetView {
        let foreground = ctx.values.tasks.as_ref().and_then(|t| t.foreground);
        let size = self.icon_size();
        let cells = self.taskbar_groups(ctx).iter().map(|g| taskbar::cell(g, foreground, size)).collect();
        WidgetView { cells, tooltip: String::new() }
    }

    /// What a click on the taskbar button `cell` does (found by its program, so that a click
    /// never reaches another program's windows when the list changed since the last frame).
    fn taskbar_click(&self, cell: Option<usize>, ctx: &Context<'_>, button: taskbar::Click) -> Action {
        let Some(key) = cell.and_then(|i| self.view.cells.get(i)).and_then(|c| c.image.as_ref()).map(|i| &i.key) else {
            return Action::None;
        };
        let groups = self.taskbar_groups(ctx);
        let Some(group) = groups.iter().find(|g| &g.key == key) else { return Action::None };
        let managed = ctx.state.map(taskbar::managed_windows).unwrap_or_default();
        let foreground = ctx.values.tasks.as_ref().and_then(|t| t.foreground);
        taskbar::click(group, foreground, &managed, button)
    }

    /// Placeholder values of the non-workspace, non-clock kinds; `None` hides the widget.
    #[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
    fn content<'a>(&'a self, ctx: &Context<'a>) -> Option<Content<'a>> {
        let v = ctx.values;
        let static_icon = default_icon(self.kind);
        let thresholds = |value: f32, low_is_bad: bool| severity(value, self.warning, self.critical, low_is_bad);
        Some(match self.kind {
            WidgetKind::Layout => {
                let (state, monitor) = (ctx.state?, ctx.monitor?);
                let ws = workspaces::focused_workspace(monitor)?;
                let label = workspaces::layout_label(state, ws);
                let icon = self.config.icons.as_ref().and_then(|i| layout_icon(i, &label)).unwrap_or(static_icon);
                Content::new(icon.to_owned())
                    .with("layout", Value::text(label))
                    .with("workspace", Value::text(text::sanitize_line(&ws.name, MAX_EXTERNAL_TEXT)))
            }
            WidgetKind::Title => {
                let window = workspaces::title_window(ctx.state?, ctx.monitor?)?;
                let title = text::sanitize_line(&window.title, MAX_EXTERNAL_TEXT);
                if title.is_empty() {
                    return None;
                }
                Content::new(static_icon)
                    .with("title", Value::text(title))
                    .with("exe", Value::text(text::sanitize_line(&window.exe, MAX_EXTERNAL_TEXT)))
                    .with("class", Value::text(text::sanitize_line(&window.class, MAX_EXTERNAL_TEXT)))
            }
            WidgetKind::Cpu => {
                let percent = v.cpu?;
                let mut c = Content::new(static_icon).with("percent", Value::Number(f64::from(percent)));
                c.tone = thresholds(percent, false);
                c
            }
            WidgetKind::Memory => {
                let m = v.memory?;
                let mut c = Content::new(static_icon)
                    .with("percent", Value::Number(f64::from(m.percent())))
                    .with("used", Value::Bytes(m.used()))
                    .with("total", Value::Bytes(m.total))
                    .with("free", Value::Bytes(m.available))
                    .with("available", Value::Bytes(m.available));
                c.tone = thresholds(m.percent(), false);
                c
            }
            WidgetKind::Disk => {
                let path = sources::disk_path(self.config.path.as_deref());
                let d = *v.disks.get(&path)?;
                let mut c = Content::new(static_icon)
                    .with("percent", Value::Number(f64::from(d.percent())))
                    .with("used", Value::Bytes(d.used()))
                    .with("total", Value::Bytes(d.total))
                    .with("free", Value::Bytes(d.free))
                    .with("path", Value::text(path));
                c.tone = thresholds(d.percent(), false);
                c
            }
            WidgetKind::Network => {
                let interface = sources::network_interface(self.config.interface.as_deref());
                let r = *v.networks.get(&interface)?;
                Content::new(static_icon)
                    .with("up", Value::Rate(r.up))
                    .with("down", Value::Rate(r.down))
                    .with("interface", Value::text(interface.unwrap_or_else(|| "all".to_owned())))
            }
            WidgetKind::Battery => {
                let b = v.battery?;
                let on_power = matches!(b.state, BatteryState::Charging | BatteryState::Full | BatteryState::PluggedIn);
                let mut c = Content::new(battery_icon(b.percent, b.state == BatteryState::Charging))
                    .with("percent", b.percent.map_or_else(|| Value::text("?"), |p| Value::Number(f64::from(p))))
                    .with("status", Value::text(b.state.label()))
                    .with("time", Value::text(b.seconds_left.map(metrics::format_time_left).unwrap_or_default()));
                if !on_power && let Some(p) = b.percent {
                    c.tone = thresholds(f32::from(p), true);
                }
                c
            }
            WidgetKind::Volume | WidgetKind::Microphone => {
                let mic = self.kind == WidgetKind::Microphone;
                let vol = if mic { v.microphone? } else { v.volume? };
                let icon = match (mic, vol.muted) {
                    (true, true) => icons::MICROPHONE_OFF,
                    (true, false) => icons::MICROPHONE,
                    (false, _) => volume_icon(vol.percent, vol.muted),
                };
                let mut c = Content::new(icon)
                    .with("volume", Value::Number(f64::from(vol.percent)))
                    .with("percent", Value::Number(f64::from(vol.percent)))
                    .with("muted", Value::text(if vol.muted { "muted" } else { "" }));
                if vol.muted {
                    c.tone = Tone::Muted;
                }
                c
            }
            WidgetKind::Media => {
                let m = v.media.as_ref()?;
                let title = text::sanitize_line(&m.title, MAX_EXTERNAL_TEXT);
                if title.is_empty() {
                    return None;
                }
                let icon = if m.state == PlaybackState::Playing { icons::PLAY } else { icons::PAUSE };
                let mut c = Content::new(icon)
                    .with("title", Value::text(title))
                    .with("artist", Value::text(text::sanitize_line(&m.artist, MAX_EXTERNAL_TEXT)))
                    .with("album", Value::text(text::sanitize_line(&m.album, MAX_EXTERNAL_TEXT)))
                    .with("status", Value::text(m.state.label()));
                if m.state != PlaybackState::Playing {
                    c.tone = Tone::Muted;
                }
                c
            }
            WidgetKind::KeyboardLayout => {
                let k = v.keyboard.as_ref()?;
                Content::new(static_icon)
                    .with("name", Value::text(k.name.as_str()))
                    .with("lang", Value::text(k.lang.as_str()))
            }
            WidgetKind::Uptime => {
                let up = v.uptime?;
                let minutes = up.as_secs() / 60;
                Content::new(static_icon)
                    .with("uptime", Value::text(metrics::format_uptime(up)))
                    .with("days", Value::Number((minutes / 1440) as f64))
                    .with("hours", Value::Number((minutes / 60 % 24) as f64))
                    .with("minutes", Value::Number((minutes % 60) as f64))
            }
            WidgetKind::Custom => {
                let output = v.custom.get(&self.name)?;
                Content::new(static_icon).with("output", Value::text(output.as_str()))
            }
            WidgetKind::Text => {
                let label = self.config.label.as_deref().unwrap_or_default();
                Content::new(static_icon).with("label", Value::text(label))
            }
            WidgetKind::Separator => {
                let label = self.config.label.as_deref().unwrap_or("|");
                let mut c = Content::new(static_icon).with("label", Value::text(label));
                c.tone = Tone::Muted;
                c
            }
            WidgetKind::Power | WidgetKind::Tray => Content::new(static_icon),
            WidgetKind::Wifi => wifi_content(v.wifi.as_ref()?),
            WidgetKind::Bluetooth => bluetooth_content(v.bluetooth.as_ref()?),
            WidgetKind::Brightness => {
                let p = Value::Number(f64::from(v.brightness?));
                Content::new(static_icon).with("percent", p.clone()).with("brightness", p)
            }
            WidgetKind::Gpu => {
                let g = v.gpu?;
                let memory = g.memory.map_or_else(|| Value::text("?"), Value::Bytes);
                let mut c = Content::new(static_icon)
                    .with("percent", Value::Number(f64::from(g.percent)))
                    .with("memory", memory);
                c.tone = thresholds(g.percent, false);
                if let Some(m) = g.memory {
                    let memory = crate::format::format_bytes(m);
                    c.tooltip = Some(format!("GPU {:.0}%, {memory} dedicated memory in use", g.percent));
                }
                c
            }
            WidgetKind::Weather => {
                let query = self.weather.as_ref()?;
                weather_content(v.weather.get(query)?, query, self.config.location.as_deref())
            }
            WidgetKind::Lyrics => lyrics_content(v.lyrics.get(self.lyrics.as_ref()?)?, &self.config)?,
            WidgetKind::Workspaces | WidgetKind::Clock | WidgetKind::Taskbar => return None,
        })
    }

    fn configured_action(&self, gesture: Gesture) -> Option<&WidgetActions> {
        match gesture {
            Gesture::Left => self.config.on_click.as_ref(),
            Gesture::Right => self.config.on_right_click.as_ref(),
            Gesture::Middle => self.config.on_middle_click.as_ref(),
            Gesture::ScrollUp => self.config.on_scroll_up.as_ref(),
            Gesture::ScrollDown => self.config.on_scroll_down.as_ref(),
        }
    }

    /// The scroll step of the widget's level.
    fn step(&self, level: Level) -> i8 {
        i8::try_from(level.step(self.config.step)).unwrap_or(i8::MAX)
    }

    /// What a built-in action means for this widget.
    fn bar_action(&self, action: BarAction) -> Action {
        let level = Level::of(self.kind);
        match action {
            BarAction::ToggleAlt if self.has_alt() => Action::ToggleAlt,
            BarAction::Popup => PopupKind::of(self.kind).map_or(Action::None, Action::Popup),
            BarAction::ToggleMute => match level {
                Some(l @ (Level::Volume | Level::Microphone)) => Action::ToggleMute(l),
                _ => Action::None,
            },
            BarAction::Increase => level.map_or(Action::None, |l| Action::Step(l, self.step(l))),
            BarAction::Decrease => level.map_or(Action::None, |l| Action::Step(l, -self.step(l))),
            BarAction::PlayPause => Action::MediaPlayPause,
            BarAction::NextTrack => Action::MediaNext,
            BarAction::PreviousTrack => Action::MediaPrevious,
            BarAction::Refresh => Action::Refresh,
            BarAction::ToggleAlt => Action::None,
        }
    }

    /// The lyrics query of a lyrics widget.
    #[must_use]
    pub const fn lyrics_query(&self) -> Option<&LyricsQuery> {
        self.lyrics.as_ref()
    }

    /// The weather query of a weather widget.
    #[must_use]
    pub const fn weather_query(&self) -> Option<&WeatherQuery> {
        self.weather.as_ref()
    }

    /// The action of a configured `on_*` option: consecutive commands are sent together.
    fn configured(&self, actions: &WidgetActions) -> Action {
        let mut out: Vec<Action> = Vec::new();
        for a in actions.actions() {
            match a {
                WidgetAction::Command(c) => match out.last_mut() {
                    Some(Action::Commands(list)) => list.push(c.clone()),
                    _ => out.push(Action::Commands(vec![c.clone()])),
                },
                WidgetAction::Bar(b) => match self.bar_action(*b) {
                    Action::None => {}
                    action => out.push(action),
                },
            }
        }
        match out.len() {
            0 => Action::None,
            1 => out.pop().unwrap_or(Action::None),
            _ => Action::Many(out),
        }
    }

    /// What a gesture on cell `cell` (index into the view's cells) does.
    #[must_use]
    pub fn action(&self, gesture: Gesture, cell: Option<usize>, ctx: &Context<'_>) -> Action {
        if let Some(actions) = self.configured_action(gesture) {
            return self.configured(actions);
        }
        let wm = || ctx.state.zip(ctx.monitor);
        let commands = |c: Option<Command>| c.map_or(Action::None, |c| Action::Commands(vec![c]));
        match (self.kind, gesture) {
            (WidgetKind::Workspaces, Gesture::Left) => {
                let target = cell.and_then(|i| self.view.cells.get(i)).and_then(|c| c.target);
                commands(ctx.monitor.zip(target).map(|(m, t)| workspaces::workspace_click(m, t)))
            }
            (WidgetKind::Workspaces, Gesture::ScrollUp) => {
                commands(wm().and_then(|(s, m)| workspaces::workspace_scroll(s, m, Cycle::Previous)))
            }
            (WidgetKind::Workspaces, Gesture::ScrollDown) => {
                commands(wm().and_then(|(s, m)| workspaces::workspace_scroll(s, m, Cycle::Next)))
            }
            (WidgetKind::Layout, Gesture::Left | Gesture::ScrollDown) => {
                commands(wm().and_then(|(s, m)| workspaces::layout_cycle_command(s, m, ctx.layout_cycle, Cycle::Next)))
            }
            (WidgetKind::Layout, Gesture::Right | Gesture::ScrollUp) => commands(
                wm().and_then(|(s, m)| workspaces::layout_cycle_command(s, m, ctx.layout_cycle, Cycle::Previous)),
            ),
            (WidgetKind::Volume | WidgetKind::Microphone, Gesture::Left) => self.bar_action(BarAction::ToggleMute),
            (
                WidgetKind::Volume | WidgetKind::Microphone | WidgetKind::Brightness | WidgetKind::Clock,
                Gesture::Right,
            ) => self.bar_action(BarAction::Popup),
            (WidgetKind::Volume | WidgetKind::Microphone | WidgetKind::Brightness, Gesture::ScrollUp) => {
                self.bar_action(BarAction::Increase)
            }
            (WidgetKind::Volume | WidgetKind::Microphone | WidgetKind::Brightness, Gesture::ScrollDown) => {
                self.bar_action(BarAction::Decrease)
            }
            (WidgetKind::Tray, Gesture::Left | Gesture::Right) => Action::ShowHiddenIcons,
            (WidgetKind::Taskbar, Gesture::Left) => self.taskbar_click(cell, ctx, taskbar::Click::Left),
            (WidgetKind::Taskbar, Gesture::Right) => self.taskbar_click(cell, ctx, taskbar::Click::Right),
            (WidgetKind::Media, Gesture::Left) => Action::MediaPlayPause,
            (WidgetKind::Media, Gesture::Right) => Action::MediaNext,
            (WidgetKind::Media, Gesture::Middle) => Action::MediaPrevious,
            (WidgetKind::Power, Gesture::Left | Gesture::Right) => Action::Popup(PopupKind::PowerMenu),
            (_, Gesture::Left) if self.alt_format.is_some() => Action::ToggleAlt,
            _ => Action::None,
        }
    }

    /// Whether the format currently shown by this (clock) widget shows seconds, i.e. the clock
    /// must tick every second rather than every minute. A tooltip with seconds does not count:
    /// tooltips follow the resolution of the visible text.
    #[must_use]
    pub fn needs_seconds(&self) -> bool {
        matches!(self.active_format(), Format::Clock(c) if c.needs_seconds())
    }
}

/// Placeholders of the Wi-Fi widget.
fn wifi_content(w: &metrics::WifiInfo) -> Content<'static> {
    let connected = w.state == WifiState::Connected;
    let ssid = w.ssid.as_deref().map(|s| text::sanitize_line(s, MAX_EXTERNAL_TEXT)).unwrap_or_default();
    let signal = w.signal.filter(|_| connected);
    let mut c = Content::new(wifi_icon(signal))
        .with("state", Value::text(w.state.label()))
        .with("signal", signal.map_or_else(|| Value::text("?"), |s| Value::Number(f64::from(s))));
    c.tooltip = Some(match (w.state, ssid.is_empty(), signal) {
        (WifiState::Off, ..) => "Wi-Fi is off".to_owned(),
        (WifiState::Disconnected, ..) => "Wi-Fi: not connected".to_owned(),
        (WifiState::Connected, true, Some(s)) => format!("Wi-Fi: connected, signal {s}%"),
        (WifiState::Connected, true, None) => "Wi-Fi: connected".to_owned(),
        (WifiState::Connected, false, Some(s)) => format!("Wi-Fi: {ssid}, signal {s}%"),
        (WifiState::Connected, false, None) => format!("Wi-Fi: {ssid}"),
    });
    if !connected {
        c.tone = Tone::Muted;
    }
    c.with("ssid", Value::text(ssid))
}

/// Placeholders of the Bluetooth widget.
fn bluetooth_content(b: &metrics::BluetoothInfo) -> Content<'static> {
    let devices: Vec<String> = b.devices.iter().map(|d| text::sanitize_line(d, 64)).filter(|d| !d.is_empty()).collect();
    let devices = devices.join(", ");
    let mut c = Content::new(icons::BLUETOOTH)
        .with("state", Value::text(if b.on { "on" } else { "off" }))
        .with("connected", Value::Number(f64::from(b.connected)));
    c.tooltip = Some(match (b.on, b.connected, devices.is_empty()) {
        (false, ..) => "Bluetooth is off".to_owned(),
        (true, 0, _) => "Bluetooth: no devices connected".to_owned(),
        (true, n, true) => format!("Bluetooth: {n} connected"),
        (true, _, false) => format!("Bluetooth: {devices}"),
    });
    if !b.on {
        c.tone = Tone::Muted;
    }
    c.with("devices", Value::text(devices))
}

/// Longest lyrics line shown without `max_length`, in characters.
pub const LYRICS_MAX_LENGTH: usize = 60;

/// The last `max` characters of `s`, after an ellipsis when something was cut: the newest
/// words of a long lyrics line stay visible.
#[must_use]
pub fn keep_tail(s: &str, max: usize) -> String {
    let count = text::cluster_count(s);
    if count <= max {
        return s.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let start = text::cluster_boundary(s, count - (max - 1));
    format!("{}{}", text::ELLIPSIS, s[start..].trim_start())
}

/// The placeholders of a lyrics widget: `{line}` (what is shown: the words sung so far, the
/// whole line with `reveal = "line"`, `♪` in a music break), `{full_line}`, `{next}`, `{title}`,
/// `{artist}`, `{album}`, `{status}` and `{source}`. `None` hides the widget (no lyrics and
/// `fallback = "hide"`, or no artist and title to fall back to).
fn lyrics_content<'a>(info: &LyricsInfo, cfg: &WidgetConfig) -> Option<Content<'a>> {
    use tessera_config::bar::{LyricsFallback, LyricsReveal};
    let clean = |s: &str| text::sanitize_line(s, MAX_EXTERNAL_TEXT);
    let (title, artist) = (clean(&info.title), clean(&info.artist));
    let song = if artist.is_empty() { title.clone() } else { format!("{artist} \u{2013} {title}") };
    let max = cfg.max_length.unwrap_or(LYRICS_MAX_LENGTH);
    let mut fallback = false;
    let (line, about) = match info.status {
        LyricsStatus::Ready { music: true, source, .. } => (lyrics::MUSIC.to_owned(), source.label()),
        LyricsStatus::Ready { source, .. } => {
            let shown = if cfg.reveal == Some(LyricsReveal::Line) { &info.line } else { &info.sung };
            (keep_tail(&clean(shown), max), source.label())
        }
        LyricsStatus::Instrumental => (lyrics::MUSIC.to_owned(), "instrumental"),
        LyricsStatus::Searching | LyricsStatus::Missing | LyricsStatus::Unavailable => {
            if cfg.fallback == Some(LyricsFallback::Hide) || song.is_empty() {
                return None;
            }
            fallback = true;
            let about = match info.status {
                LyricsStatus::Searching => "looking up lyrics",
                LyricsStatus::Unavailable => "lyrics cannot be fetched right now",
                _ => "no synchronized lyrics",
            };
            (keep_tail(&song, max), about)
        }
    };
    let source = match info.status {
        LyricsStatus::Ready { source, .. } => source.label(),
        _ => "",
    };
    let next = clean(&info.next);
    let mut tooltip = song;
    if !next.is_empty() && matches!(info.status, LyricsStatus::Ready { .. }) {
        tooltip.push_str(&format!(" \u{b7} next: {next}"));
    }
    tooltip.push_str(&format!(" \u{b7} {about}"));
    if matches!(info.status, LyricsStatus::Ready { estimated: true, .. }) {
        tooltip.push_str(", word timing estimated");
    }
    let icon = if info.playing { icons::LYRICS } else { icons::PAUSE };
    let mut c = Content::new(icon)
        .with("line", Value::text(line))
        .with("full_line", Value::text(clean(&info.line)))
        .with("next", Value::text(next))
        .with("title", Value::text(title))
        .with("artist", Value::text(artist))
        .with("album", Value::text(clean(&info.album)))
        .with("status", Value::text(if info.playing { "playing" } else { "paused" }))
        .with("source", Value::text(source));
    if fallback || !info.playing {
        c.tone = Tone::Muted;
    }
    c.tooltip = Some(tooltip);
    Some(c)
}

/// Placeholders of the weather widget.
fn weather_content<'a>(w: &'a weather::WeatherInfo, query: &WeatherQuery, location: Option<&str>) -> Content<'a> {
    let number = |v: Option<f32>| v.map_or_else(|| Value::text("?"), |v| Value::Number(f64::from(v)));
    let place = match (&w.place, location, weather::coordinates(&query.place)) {
        (Some(place), ..) => text::sanitize_line(place, MAX_EXTERNAL_TEXT),
        (None, Some(location), _) => text::sanitize_line(location, MAX_EXTERNAL_TEXT),
        (None, None, Some((lat, lon))) => format!("{lat:.2}, {lon:.2}"),
        (None, None, None) => String::new(),
    };
    let unit = w.temperature_unit();
    let mut tooltip = format!("{place}: {}, {:.0}{unit}", weather::condition(w.code), w.temperature);
    if let (Some(min), Some(max)) = (w.temp_min, w.temp_max) {
        tooltip.push_str(&format!(" (today {min:.0}\u{2013}{max:.0}{unit})"));
    }
    if let Some(h) = w.humidity {
        tooltip.push_str(&format!(", humidity {h:.0}%"));
    }
    if let Some(wind) = w.wind {
        tooltip.push_str(&format!(", wind {wind:.0} {}", w.wind_unit()));
    }
    let mut c = Content::new(weather::icon(w.code, w.is_day))
        .with("temp", Value::Number(f64::from(w.temperature)))
        .with("min", number(w.temp_min))
        .with("max", number(w.temp_max))
        .with("unit", Value::text(unit))
        .with("condition", Value::text(weather::condition(w.code)))
        .with("humidity", number(w.humidity))
        .with("wind", number(w.wind))
        .with("wind_unit", Value::text(w.wind_unit()))
        .with("place", Value::text(place));
    c.tooltip = Some(tooltip.trim_start_matches([':', ' ']).to_owned());
    c
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use tessera_core::snapshot::WindowSnapshot;

    use super::*;
    use crate::format::spans_to_string;
    use crate::metrics::{BatteryInfo, DiskInfo, MediaInfo, MemoryInfo, NetRates, VolumeInfo};
    use crate::workspaces::tests::state;

    fn now() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(7200).unwrap().with_ymd_and_hms(2026, 10, 14, 21, 7, 9).unwrap()
    }

    fn ctx<'a>(values: &'a SystemValues, state: Option<&'a StateSnapshot>, monitor_id: &str) -> Context<'a> {
        Context {
            values,
            state,
            monitor: state.and_then(|s| workspaces::find_monitor(s, monitor_id)),
            now: now(),
            layout_cycle: &[],
            offline: false,
        }
    }

    #[test]
    fn workspace_buttons_use_their_state_format_and_icon() {
        let s = state();
        let values = SystemValues::default();
        let c = ctx(&values, Some(&s), "MON-A");
        let cfg = WidgetConfig {
            format: Some("{index}".into()),
            active_format: Some("[{name}]".into()),
            empty_format: Some("{icon}·".into()),
            icons: Some([("3".to_owned(), "E".to_owned())].into_iter().collect()),
            ..Default::default()
        };
        let mut w = widget(WidgetKind::Workspaces, cfg);
        w.refresh(&c);
        // Workspace "1" is populated (format), "web" focused (active_format), the unnamed third
        // is empty (empty_format, with its icon from the table).
        assert_eq!(text_of(&w), "1|[web]|E·");
        // The formats of other widgets ignore the state options.
        let cpu = widget(WidgetKind::Cpu, WidgetConfig { active_format: Some("x".into()), ..Default::default() });
        assert!(cpu.state_formats.iter().all(Option::is_none));
    }

    #[test]
    fn layout_icons_are_mapped_by_layout_name() {
        let mut s = state();
        let values = SystemValues::default();
        let icons: std::collections::BTreeMap<String, String> =
            [("bsp", "B"), ("monocle", "M"), ("custom", "C")].into_iter().map(|(k, v)| (k.into(), v.into())).collect();
        let cfg = WidgetConfig { format: Some("{icon} {layout}".into()), icons: Some(icons), ..Default::default() };
        let mut l = widget(WidgetKind::Layout, cfg.clone());
        l.refresh(&ctx(&values, Some(&s), "MON-A"));
        assert_eq!(text_of(&l), "B bsp");
        s.monitors[0].workspaces[1].monocle = true;
        l.refresh(&ctx(&values, Some(&s), "MON-A"));
        assert_eq!(text_of(&l), "M monocle");
        s.monitors[0].workspaces[1].monocle = false;
        s.monitors[0].workspaces[1].layout = Layout::Custom("wide".into());
        l.refresh(&ctx(&values, Some(&s), "MON-A"));
        assert_eq!(text_of(&l), "C custom:wide");
        s.monitors[0].workspaces[1].layout = Layout::Grid;
        l.refresh(&ctx(&values, Some(&s), "MON-A"));
        assert_eq!(text_of(&l), "grid", "no icon for unmapped layouts");
    }

    #[test]
    fn window_manager_widgets_show_an_offline_label() {
        let values = SystemValues::default();
        let mut c = ctx(&values, None, "MON-A");
        let mut ws = widget(WidgetKind::Workspaces, WidgetConfig::default());
        ws.refresh(&c);
        assert!(ws.view().is_hidden(), "still connecting: hidden");
        c.offline = true;
        ws.refresh(&c);
        assert_eq!(text_of(&ws), "Tessera offline");
        assert_eq!(ws.view().cells[0].tone, Tone::Muted);
        assert_eq!(ws.action(Gesture::Left, Some(0), &c), Action::None);
        let mut title = widget(WidgetKind::Title, WidgetConfig::default());
        title.refresh(&c);
        assert!(title.view().is_hidden(), "only the workspaces have a default label");
        let mut layout =
            widget(WidgetKind::Layout, WidgetConfig { offline_label: Some("WM down".into()), ..Default::default() });
        layout.refresh(&c);
        assert_eq!(text_of(&layout), "WM down");
        let mut hidden =
            widget(WidgetKind::Workspaces, WidgetConfig { offline_label: Some(String::new()), ..Default::default() });
        hidden.refresh(&c);
        assert!(hidden.view().is_hidden());
        let mut cpu = widget(WidgetKind::Cpu, WidgetConfig::default());
        cpu.refresh(&c);
        assert!(cpu.view().is_hidden(), "other widgets have no offline label");
    }

    fn widget(kind: WidgetKind, cfg: WidgetConfig) -> Widget {
        Widget::new(kind.name(), kind, cfg, Section::Left)
    }

    fn text_of(w: &Widget) -> String {
        w.view().cells.iter().map(|c| spans_to_string(&c.spans)).collect::<Vec<_>>().join("|")
    }

    /// A click reaches the program of the button that was clicked, also when the window list
    /// changed since the frame was drawn; the window manager focuses its managed windows.
    #[test]
    fn taskbar_clicks_find_their_program() {
        use taskbar::{TaskList, TaskWindow};
        let w = |id: u64, exe: &str, z: u32| TaskWindow { id, exe: exe.into(), z, ..TaskWindow::default() };
        let drawn = SystemValues {
            tasks: Some(TaskList { windows: vec![w(1, "a.exe", 0), w(7, "b.exe", 1)], foreground: Some(1) }),
            ..SystemValues::default()
        };
        let mut t = widget(WidgetKind::Taskbar, WidgetConfig::default());
        assert!(t.refresh(&ctx(&drawn, None, "MON-A")));
        assert_eq!(t.view().cells.len(), 2);
        assert_eq!(t.view().cells[0].tone, Tone::Active);
        // A new program appeared in front of b before the click on b's button.
        let now = SystemValues {
            tasks: Some(TaskList {
                windows: vec![w(9, "c.exe", 0), w(1, "a.exe", 1), w(7, "b.exe", 2)],
                foreground: Some(9),
            }),
            ..SystemValues::default()
        };
        assert_eq!(t.action(Gesture::Left, Some(1), &ctx(&now, None, "MON-A")), Action::ActivateWindow(7));
        // Managed windows go through the window manager (window 1 is managed in `state()`).
        let mut s = state();
        s.monitors[0].workspaces[0].containers[0].windows[0].id = tessera_core::window::WindowId(1);
        assert_eq!(
            t.action(Gesture::Left, Some(0), &ctx(&now, Some(&s), "MON-A")),
            Action::Commands(vec![Command::FocusWindow(tessera_core::window::WindowId(1))])
        );
        assert!(
            matches!(t.action(Gesture::Right, Some(0), &ctx(&now, None, "MON-A")), Action::WindowMenu(e) if e.len() == 1)
        );
        // Gone programs and clicks beside the buttons do nothing.
        let empty = SystemValues { tasks: Some(TaskList::default()), ..SystemValues::default() };
        assert_eq!(t.action(Gesture::Left, Some(0), &ctx(&empty, None, "MON-A")), Action::None);
        assert_eq!(t.action(Gesture::Left, None, &ctx(&now, None, "MON-A")), Action::None);
        assert_eq!(t.action(Gesture::Middle, Some(0), &ctx(&now, None, "MON-A")), Action::None);
        // A configured action wins.
        let cfg = WidgetConfig {
            on_click: Some(WidgetActions::One(WidgetAction::Command(Command::Retile))),
            ..WidgetConfig::default()
        };
        let mut t = widget(WidgetKind::Taskbar, cfg);
        t.refresh(&ctx(&drawn, None, "MON-A"));
        assert_eq!(
            t.action(Gesture::Left, Some(0), &ctx(&now, None, "MON-A")),
            Action::Commands(vec![Command::Retile])
        );
    }

    #[test]
    fn widgets_without_data_are_hidden() {
        let values = SystemValues::default();
        let c = ctx(&values, None, "MON-A");
        for kind in WidgetKind::ALL {
            let mut w = widget(kind, WidgetConfig::default());
            w.refresh(&c);
            let visible = !w.view().is_hidden();
            let expected =
                matches!(kind, WidgetKind::Clock | WidgetKind::Separator | WidgetKind::Power | WidgetKind::Tray);
            assert_eq!(visible, expected, "{kind:?}");
        }
    }

    #[test]
    fn change_detection() {
        let mut values = SystemValues { cpu: Some(12.4), ..SystemValues::default() };
        let mut w = widget(WidgetKind::Cpu, WidgetConfig { icon: Some(String::new()), ..Default::default() });
        assert!(w.refresh(&ctx(&values, None, "")));
        assert_eq!(text_of(&w), "12%");
        assert!(!w.refresh(&ctx(&values, None, "")), "same values, no change");
        values.cpu = Some(12.3);
        assert!(!w.refresh(&ctx(&values, None, "")), "same rounded text, no change");
        values.cpu = Some(13.0);
        assert!(w.refresh(&ctx(&values, None, "")));
        assert_eq!(text_of(&w), "13%");
    }

    #[test]
    fn thresholds_colour_the_widget() {
        assert_eq!(severity(50.0, Some(70.0), Some(90.0), false), Tone::Normal);
        assert_eq!(severity(70.0, Some(70.0), Some(90.0), false), Tone::Warning);
        assert_eq!(severity(95.0, Some(70.0), Some(90.0), false), Tone::Critical);
        assert_eq!(severity(95.0, None, None, false), Tone::Normal);
        assert_eq!(severity(f32::NAN, Some(1.0), Some(2.0), false), Tone::Normal);
        assert_eq!(severity(15.0, Some(20.0), Some(10.0), true), Tone::Warning);
        assert_eq!(severity(10.0, Some(20.0), Some(10.0), true), Tone::Critical);
        assert_eq!(severity(50.0, Some(20.0), Some(10.0), true), Tone::Normal);

        let mut values =
            SystemValues { memory: Some(MemoryInfo { total: 100, available: 5 }), ..SystemValues::default() };
        let mut w = widget(
            WidgetKind::Memory,
            WidgetConfig { warning: Some(80.0), critical: Some(95.0), ..Default::default() },
        );
        w.refresh(&ctx(&values, None, ""));
        assert_eq!(w.view().cells[0].tone, Tone::Critical);

        values.battery = Some(BatteryInfo { percent: Some(15), state: BatteryState::Discharging, seconds_left: None });
        let mut b = widget(WidgetKind::Battery, WidgetConfig::default());
        b.refresh(&ctx(&values, None, ""));
        assert_eq!(b.view().cells[0].tone, Tone::Warning, "default battery thresholds");
        values.battery = Some(BatteryInfo { percent: Some(5), state: BatteryState::Charging, seconds_left: None });
        b.refresh(&ctx(&values, None, ""));
        assert_eq!(b.view().cells[0].tone, Tone::Normal, "charging is never a warning");
        assert_eq!(b.view().cells[0].spans[0], Span::icon(icons::BATTERY_CHARGING[0]));
    }

    #[test]
    fn alt_format_toggles_on_left_click() {
        let values = SystemValues {
            memory: Some(MemoryInfo { total: 16 << 30, available: 4 << 30 }),
            ..SystemValues::default()
        };
        let mut w = widget(WidgetKind::Memory, WidgetConfig { icon: Some(String::new()), ..Default::default() });
        let c = ctx(&values, None, "");
        w.refresh(&c);
        assert_eq!(text_of(&w), "75%");
        assert_eq!(w.action(Gesture::Left, Some(0), &c), Action::ToggleAlt);
        assert!(w.toggle_alt());
        assert!(w.refresh(&c));
        assert_eq!(text_of(&w), "12.0 GB / 16.0 GB");
        // A configured on_click wins over the toggle.
        let cfg = WidgetConfig { on_click: Some(Command::Retile.into()), ..Default::default() };
        let w = widget(WidgetKind::Memory, cfg);
        assert_eq!(w.action(Gesture::Left, Some(0), &c), Action::Commands(vec![Command::Retile]));
        // Kinds without alternative do nothing.
        let mut cpu = widget(WidgetKind::Cpu, WidgetConfig::default());
        assert!(!cpu.toggle_alt());
        assert_eq!(cpu.action(Gesture::Left, Some(0), &c), Action::None);
    }

    #[test]
    fn clock_formats_and_toggle() {
        let values = SystemValues::default();
        let c = ctx(&values, None, "");
        let cfg = WidgetConfig {
            format: Some("%a %d.%m.  %H:%M".into()),
            alt_format: Some("%A, %d. %B %Y  %H:%M:%S".into()),
            ..Default::default()
        };
        let mut w = widget(WidgetKind::Clock, cfg);
        assert!(!w.needs_seconds(), "the visible format has no seconds");
        w.refresh(&c);
        assert_eq!(text_of(&w), "Wed 14.10.  21:07");
        assert_eq!(w.action(Gesture::Left, Some(0), &c), Action::ToggleAlt);
        w.toggle_alt();
        assert!(w.needs_seconds(), "the alternative format shows seconds");
        w.refresh(&c);
        assert_eq!(text_of(&w), "Wednesday, 14. October 2026  21:07:09");
        w.toggle_alt();
        assert!(!w.needs_seconds());

        // Clock tooltips are strftime formats; invalid ones fall back with a warning.
        let mut t =
            widget(WidgetKind::Clock, WidgetConfig { tooltip: Some("%A, %d %B %Y".into()), ..Default::default() });
        t.refresh(&c);
        assert_eq!(t.view().tooltip, "Wednesday, 14 October 2026");
        let t = widget(WidgetKind::Clock, WidgetConfig { tooltip: Some("%Q".into()), ..Default::default() });
        assert_eq!(t.warnings().len(), 1);

        // Without configuration a click shows the full date.
        let mut plain = widget(WidgetKind::Clock, WidgetConfig::default());
        plain.refresh(&c);
        assert_eq!(text_of(&plain), "21:07");
        assert_eq!(plain.action(Gesture::Left, Some(0), &c), Action::ToggleAlt);
        plain.toggle_alt();
        plain.refresh(&c);
        assert_eq!(text_of(&plain), "Wednesday, 14 October 2026  21:07");
        assert!(!plain.needs_seconds());

        let mut bad = widget(WidgetKind::Clock, WidgetConfig { format: Some("%H:%Q".into()), ..Default::default() });
        assert_eq!(bad.warnings().len(), 1);
        bad.refresh(&c);
        assert_eq!(text_of(&bad), "21:07", "invalid formats fall back to the default");
        assert!(!bad.needs_seconds());
    }

    #[test]
    fn workspaces_widget_from_snapshot() {
        let s = state();
        let values = SystemValues::default();
        let c = ctx(&values, Some(&s), "MON-A");
        let mut w = widget(WidgetKind::Workspaces, WidgetConfig::default());
        w.refresh(&c);
        assert_eq!(text_of(&w), "1|web|3");
        let tones: Vec<Tone> = w.view().cells.iter().map(|c| c.tone).collect();
        assert_eq!(tones, [Tone::Normal, Tone::Active, Tone::Muted]);
        assert_eq!(w.action(Gesture::Left, Some(2), &c), Action::Commands(vec![Command::FocusMonitorWorkspace(0, 2)]));
        assert_eq!(w.action(Gesture::Left, Some(9), &c), Action::None, "click outside the buttons");
        assert_eq!(
            w.action(Gesture::ScrollDown, None, &c),
            Action::Commands(vec![Command::CycleWorkspace(Cycle::Next)])
        );

        let mut hidden = widget(
            WidgetKind::Workspaces,
            WidgetConfig { hide_empty: Some(true), format: Some("{index}:{name}".into()), ..Default::default() },
        );
        hidden.refresh(&c);
        assert_eq!(text_of(&hidden), "1:1|2:web");
        // With hidden workspaces the cell index differs from the workspace index.
        let c2 = ctx(&values, Some(&s), "MON-B");
        let mut b = widget(WidgetKind::Workspaces, WidgetConfig { hide_empty: Some(true), ..Default::default() });
        b.refresh(&c2);
        assert_eq!(b.action(Gesture::Left, Some(1), &c2), Action::Commands(vec![Command::FocusMonitorWorkspace(1, 1)]));

        // Unknown monitor id or no daemon: hidden.
        let mut w = widget(WidgetKind::Workspaces, WidgetConfig::default());
        w.refresh(&ctx(&values, Some(&s), "MON-X"));
        assert!(w.view().is_hidden());
        assert_eq!(w.action(Gesture::ScrollUp, None, &ctx(&values, None, "")), Action::None);
    }

    #[test]
    fn layout_and_title_widgets() {
        let mut s = state();
        s.focused_window = Some(WindowSnapshot {
            title: "A\u{7} very long window title".into(),
            ..s.monitors[0].workspaces[0].containers[0].windows[0].clone()
        });
        let values = SystemValues::default();
        let c = ctx(&values, Some(&s), "MON-A");
        let mut l = widget(WidgetKind::Layout, WidgetConfig::default());
        l.refresh(&c);
        assert_eq!(text_of(&l), "bsp");
        assert_eq!(l.action(Gesture::Left, Some(0), &c), Action::Commands(vec![Command::CycleLayout(Cycle::Next)]));
        let mut t = widget(WidgetKind::Title, WidgetConfig { max_length: Some(10), ..Default::default() });
        t.refresh(&c);
        assert_eq!(text_of(&t), "A very lo\u{2026}");
        assert_eq!(t.view().tooltip, "A very long window title", "the tooltip shows the full title");
        assert!(t.view().cells[0].shrinkable);
    }

    #[test]
    fn system_widgets_render_their_placeholders() {
        let mut values = SystemValues::default();
        values.disks.insert("D:\\".into(), DiskInfo { total: 1 << 40, free: 1 << 39 });
        values.networks.insert(None, NetRates { up: 1024.0, down: 3.0 * 1024.0 * 1024.0 });
        values.volume = Some(VolumeInfo { percent: 40, muted: true });
        values.media = Some(MediaInfo {
            title: "Song".into(),
            artist: String::new(),
            album: String::new(),
            state: PlaybackState::Playing,
        });
        values.uptime = Some(Duration::from_secs(90_061));
        values.custom.insert("weather".into(), "+21°C".into());
        let c = ctx(&values, None, "");
        let render = |kind, cfg| {
            let mut w = widget(kind, cfg);
            w.refresh(&c);
            text_of(&w)
        };
        let no_icon = || WidgetConfig { icon: Some(String::new()), ..Default::default() };
        assert_eq!(
            render(
                WidgetKind::Disk,
                WidgetConfig {
                    path: Some("D:\\".into()),
                    format: Some("{path} {used:.0} of {total:GB}".into()),
                    ..Default::default()
                }
            ),
            "D:\\ 512 GB of 1024.0 GB"
        );
        assert_eq!(render(WidgetKind::Network, no_icon()), "\u{2193}3.0 MB/s \u{2191}1.0 KB/s");
        assert_eq!(render(WidgetKind::Volume, WidgetConfig::default()), format!("{} 40%", icons::MUTE));
        assert_eq!(render(WidgetKind::Media, WidgetConfig::default()), format!("{} Song", icons::PLAY));
        assert_eq!(render(WidgetKind::Uptime, no_icon()), "1d 1h 1m");
        let mut custom = Widget::new("weather", WidgetKind::Custom, WidgetConfig::default(), Section::Right);
        custom.refresh(&c);
        assert_eq!(text_of(&custom), "+21°C");
        assert_eq!(render(WidgetKind::Text, WidgetConfig { label: Some("hi".into()), ..Default::default() }), "hi");
        assert_eq!(render(WidgetKind::Separator, WidgetConfig::default()), "|");
        assert_eq!(render(WidgetKind::Power, WidgetConfig::default()), icons::POWER);
    }

    #[test]
    fn default_actions() {
        let values = SystemValues::default();
        let c = ctx(&values, None, "");
        let v = widget(WidgetKind::Volume, WidgetConfig::default());
        assert_eq!(v.action(Gesture::ScrollUp, None, &c), Action::Step(Level::Volume, 2));
        assert_eq!(v.action(Gesture::ScrollDown, None, &c), Action::Step(Level::Volume, -2));
        assert_eq!(v.action(Gesture::Left, None, &c), Action::ToggleMute(Level::Volume));
        assert_eq!(v.action(Gesture::Right, None, &c), Action::Popup(PopupKind::Level(Level::Volume)));
        let clock = widget(WidgetKind::Clock, WidgetConfig::default());
        assert_eq!(clock.action(Gesture::Right, None, &c), Action::Popup(PopupKind::Calendar));
        let m = widget(WidgetKind::Media, WidgetConfig::default());
        assert_eq!(m.action(Gesture::Left, None, &c), Action::MediaPlayPause);
        let p = widget(WidgetKind::Power, WidgetConfig::default());
        assert_eq!(p.action(Gesture::Left, None, &c), Action::Popup(PopupKind::PowerMenu));
        let cfg = WidgetConfig {
            on_scroll_up: Some(WidgetActions::Many(vec![
                WidgetAction::Command(Command::Retile),
                WidgetAction::Command(Command::Exec("calc.exe".into())),
            ])),
            ..Default::default()
        };
        let p = widget(WidgetKind::Power, cfg);
        assert_eq!(
            p.action(Gesture::ScrollUp, None, &c),
            Action::Commands(vec![Command::Retile, Command::Exec("calc.exe".into())])
        );
        assert_eq!(p.action(Gesture::Middle, None, &c), Action::None);
    }

    #[test]
    fn microphone_widget() {
        let mut values = SystemValues::default();
        let c = ctx(&values, None, "");
        let mut m = widget(WidgetKind::Microphone, WidgetConfig::default());
        m.refresh(&c);
        assert!(m.view().is_hidden(), "no recording device");
        values.microphone = Some(VolumeInfo { percent: 65, muted: false });
        let c = ctx(&values, None, "");
        m.refresh(&c);
        assert_eq!(text_of(&m), format!("{} 65%", icons::MICROPHONE));
        values.microphone = Some(VolumeInfo { percent: 65, muted: true });
        let c = ctx(&values, None, "");
        m.refresh(&c);
        assert_eq!(m.view().cells[0].spans[0], Span::icon(icons::MICROPHONE_OFF));
        assert_eq!(m.view().cells[0].tone, Tone::Muted);
        assert_eq!(m.action(Gesture::Left, None, &c), Action::ToggleMute(Level::Microphone));
        assert_eq!(m.action(Gesture::ScrollDown, None, &c), Action::Step(Level::Microphone, -2));
        assert_eq!(m.action(Gesture::Right, None, &c), Action::Popup(PopupKind::Level(Level::Microphone)));
    }

    #[test]
    fn wifi_and_bluetooth_widgets() {
        let mut values = SystemValues::default();
        let mut wifi = widget(WidgetKind::Wifi, WidgetConfig::default());
        values.wifi = Some(metrics::WifiInfo {
            state: WifiState::Connected,
            ssid: Some("Home\u{7}Net".into()),
            signal: Some(60),
        });
        wifi.refresh(&ctx(&values, None, ""));
        assert_eq!(text_of(&wifi), "\u{E874}");
        assert_eq!(wifi.view().tooltip, "Wi-Fi: HomeNet, signal 60%");
        assert!(wifi.toggle_alt());
        wifi.refresh(&ctx(&values, None, ""));
        assert_eq!(text_of(&wifi), "\u{E874} HomeNet 60%");
        // Windows 11 24H2 hides the name from apps without location access.
        values.wifi = Some(metrics::WifiInfo { state: WifiState::Connected, ssid: None, signal: Some(10) });
        wifi.refresh(&ctx(&values, None, ""));
        assert_eq!(wifi.view().tooltip, "Wi-Fi: connected, signal 10%");
        values.wifi = Some(metrics::WifiInfo { state: WifiState::Off, ssid: None, signal: None });
        wifi.refresh(&ctx(&values, None, ""));
        assert_eq!(wifi.view().cells[0].tone, Tone::Muted);
        assert_eq!(wifi.view().tooltip, "Wi-Fi is off");
        assert_eq!(wifi_icon(Some(0)), icons::WIFI[0]);
        assert_eq!(wifi_icon(Some(100)), icons::WIFI[3]);

        let mut bt =
            widget(WidgetKind::Bluetooth, WidgetConfig { format: Some("{connected}".into()), ..Default::default() });
        values.bluetooth =
            Some(metrics::BluetoothInfo { on: true, connected: 2, devices: vec!["Buds".into(), "Mouse\n".into()] });
        bt.refresh(&ctx(&values, None, ""));
        assert_eq!(text_of(&bt), "2");
        assert_eq!(bt.view().tooltip, "Bluetooth: Buds, Mouse");
        values.bluetooth = Some(metrics::BluetoothInfo { on: false, connected: 0, devices: Vec::new() });
        bt.refresh(&ctx(&values, None, ""));
        assert_eq!((bt.view().cells[0].tone, bt.view().tooltip.as_str()), (Tone::Muted, "Bluetooth is off"));
    }

    #[test]
    fn brightness_gpu_weather_and_tray_widgets() {
        let mut values = SystemValues { brightness: Some(40), ..SystemValues::default() };
        let c = ctx(&values, None, "");
        let mut b = widget(WidgetKind::Brightness, WidgetConfig::default());
        b.refresh(&c);
        assert_eq!(text_of(&b), "\u{E706} 40%");
        assert_eq!(b.action(Gesture::ScrollUp, None, &c), Action::Step(Level::Brightness, 5));
        assert_eq!(b.action(Gesture::Right, None, &c), Action::Popup(PopupKind::Level(Level::Brightness)));
        assert_eq!(b.action(Gesture::Left, None, &c), Action::None, "brightness has no mute");

        values.gpu = Some(metrics::GpuInfo { percent: 91.6, memory: Some(2 * 1024 * 1024 * 1024) });
        let mut g = widget(WidgetKind::Gpu, WidgetConfig { warning: Some(80.0), ..Default::default() });
        g.refresh(&ctx(&values, None, ""));
        assert_eq!(text_of(&g), "\u{E7F4} 92%");
        assert_eq!(g.view().cells[0].tone, Tone::Warning);
        assert!(g.view().tooltip.starts_with("GPU 92%, 2.0 GB"), "{}", g.view().tooltip);

        let cfg = WidgetConfig { location: Some("Berlin".into()), ..Default::default() };
        let mut w = widget(WidgetKind::Weather, cfg);
        let query = w.weather_query().cloned().unwrap();
        let info = weather::WeatherInfo {
            temperature: 14.6,
            temp_min: Some(9.0),
            temp_max: Some(17.2),
            code: 61,
            humidity: Some(80.0),
            wind: None,
            is_day: true,
            imperial: false,
            place: Some("Berlin, Germany".into()),
        };
        values.weather.insert(query, info);
        w.refresh(&ctx(&values, None, ""));
        assert_eq!(text_of(&w), "\u{1F327} 15°C");
        assert_eq!(w.view().tooltip, "Berlin, Germany: rain, 15°C (today 9\u{2013}17°C), humidity 80%");
        let mut elsewhere =
            widget(WidgetKind::Weather, WidgetConfig { location: Some("Paris".into()), ..Default::default() });
        elsewhere.refresh(&ctx(&values, None, ""));
        assert!(elsewhere.view().is_hidden(), "each widget shows the weather of its own place");

        let tray = widget(WidgetKind::Tray, WidgetConfig::default());
        assert_eq!(tray.action(Gesture::Left, None, &ctx(&values, None, "")), Action::ShowHiddenIcons);
    }

    #[test]
    fn configured_bar_actions_follow_the_widget_kind() {
        let values = SystemValues::default();
        let c = ctx(&values, None, "");
        let parse = |items: &[&str]| -> WidgetActions {
            WidgetActions::Many(items.iter().map(|t| WidgetAction::parse(t).unwrap()).collect())
        };
        // The clock opens its calendar with a left click and toggles the format on the right.
        let cfg = WidgetConfig {
            on_click: Some(parse(&["popup"])),
            on_right_click: Some(BarAction::ToggleAlt.into()),
            ..Default::default()
        };
        let clock = widget(WidgetKind::Clock, cfg);
        assert_eq!(clock.action(Gesture::Left, None, &c), Action::Popup(PopupKind::Calendar));
        assert_eq!(clock.action(Gesture::Right, None, &c), Action::ToggleAlt);
        // A larger volume step, and mixed lists keep their order.
        let cfg = WidgetConfig {
            step: Some(5),
            on_click: Some(parse(&["toggle-mute", "retile", "focus left", "increase"])),
            ..Default::default()
        };
        let v = widget(WidgetKind::Volume, cfg);
        assert_eq!(v.action(Gesture::ScrollUp, None, &c), Action::Step(Level::Volume, 5));
        assert_eq!(
            v.action(Gesture::Left, None, &c),
            Action::Many(vec![
                Action::ToggleMute(Level::Volume),
                Action::Commands(vec![Command::Retile, Command::Focus(tessera_core::Direction::Left)]),
                Action::Step(Level::Volume, 5),
            ])
        );
        // Actions without meaning for a widget do nothing; an empty list disables a default.
        let cpu = widget(WidgetKind::Cpu, WidgetConfig { on_click: Some(parse(&["popup"])), ..Default::default() });
        assert_eq!(cpu.action(Gesture::Left, None, &c), Action::None);
        let quiet = widget(
            WidgetKind::Volume,
            WidgetConfig { on_click: Some(WidgetActions::Many(vec![])), ..Default::default() },
        );
        assert_eq!(quiet.action(Gesture::Left, None, &c), Action::None);
        let any =
            widget(WidgetKind::Text, WidgetConfig { on_click: Some(parse(&["play-pause"])), ..Default::default() });
        assert_eq!(any.action(Gesture::Left, None, &c), Action::MediaPlayPause);
    }

    #[test]
    fn untrusted_names_are_sanitised_and_truncated_per_cell() {
        let mut s = state();
        s.monitors[0].workspaces[0].name = "\u{202E}evil\u{7}name\nwith a very long tail".into();
        let values = SystemValues::default();
        let c = ctx(&values, Some(&s), "MON-A");
        let mut w = widget(WidgetKind::Workspaces, WidgetConfig { max_length: Some(8), ..Default::default() });
        w.refresh(&c);
        assert_eq!(text_of(&w), "evilnam\u{2026}|web|3", "bidi and control characters removed, then truncated");
        // Window titles with emoji and combining marks are never split.
        let mut s = state();
        s.focused_window = Some(crate::workspaces::tests::window(1, "e\u{301}\u{1F468}\u{200D}\u{1F469}xyz"));
        let c = ctx(&values, Some(&s), "MON-A");
        let mut t = widget(WidgetKind::Title, WidgetConfig { max_length: Some(3), ..Default::default() });
        t.refresh(&c);
        assert_eq!(text_of(&t), "e\u{301}\u{1F468}\u{200D}\u{1F469}\u{2026}");
    }

    #[test]
    fn battery_and_network_placeholders_and_tooltips() {
        let values = SystemValues {
            battery: Some(BatteryInfo {
                percent: Some(80),
                state: BatteryState::Discharging,
                seconds_left: Some(7_500),
            }),
            networks: [(Some("Wi-Fi".to_owned()), NetRates { up: 0.0, down: 1536.0 })].into_iter().collect(),
            ..SystemValues::default()
        };
        let c = ctx(&values, None, "");
        let mut b = widget(
            WidgetKind::Battery,
            WidgetConfig { format: Some("{percent}% {status} {time}".into()), ..Default::default() },
        );
        b.refresh(&c);
        assert_eq!(text_of(&b), "80% discharging 2h 05m");
        assert_eq!(b.view().tooltip, "80% (discharging) 2h 05m");
        let mut n = widget(
            WidgetKind::Network,
            WidgetConfig {
                interface: Some("Wi-Fi".into()),
                format: Some("{interface}: {down}".into()),
                ..Default::default()
            },
        );
        n.refresh(&c);
        assert_eq!(text_of(&n), "Wi-Fi: 1.5 KB/s");
        assert_eq!(n.view().tooltip, "\u{2193} 1.5 KB/s   \u{2191} 0 B/s");
        // Another interface has no readings: hidden, no tooltip.
        let mut other =
            widget(WidgetKind::Network, WidgetConfig { interface: Some("Ethernet".into()), ..Default::default() });
        other.refresh(&c);
        assert!(other.view().is_hidden());
        assert!(other.view().tooltip.is_empty());
        // A configured tooltip is a template of the same placeholders, sanitised.
        let mut t = widget(
            WidgetKind::Battery,
            WidgetConfig { tooltip: Some("Battery\t{percent}%\u{7}".into()), ..Default::default() },
        );
        t.refresh(&c);
        assert_eq!(t.view().tooltip, "Battery 80%");
    }

    #[test]
    fn custom_widgets_show_their_own_output_only() {
        let values = SystemValues {
            custom: [("weather".to_owned(), "+21°C".to_owned())].into_iter().collect(),
            ..SystemValues::default()
        };
        let c = ctx(&values, None, "");
        let mut weather = Widget::new("weather", WidgetKind::Custom, WidgetConfig::default(), Section::Right);
        let mut git = Widget::new("git", WidgetKind::Custom, WidgetConfig::default(), Section::Right);
        assert!(weather.refresh(&c));
        assert!(!git.refresh(&c), "no output yet: stays hidden");
        assert!(git.view().is_hidden());
        assert_eq!(weather.interval(), Some(Duration::from_secs(10)));
        assert_eq!(weather.kind(), WidgetKind::Custom);
    }

    #[test]
    fn icons_by_level() {
        assert_eq!(battery_icon(None, false), icons::BATTERY_UNKNOWN);
        assert_eq!(battery_icon(Some(100), false), icons::BATTERY[10]);
        assert_eq!(battery_icon(Some(55), true), icons::BATTERY_CHARGING[5]);
        assert_eq!(volume_icon(0, false), icons::VOLUME[0]);
        assert_eq!(volume_icon(50, false), icons::VOLUME[2]);
        assert_eq!(volume_icon(100, false), icons::VOLUME[3]);
        assert_eq!(volume_icon(100, true), icons::MUTE);
    }

    /// Every kind's widget with data for all of its placeholders (the values at 50 %).
    fn full_values() -> SystemValues {
        let berlin = WeatherQuery { place: weather::WeatherPlace::Name("Berlin".into()), imperial: false };
        let weather = weather::WeatherInfo {
            temperature: 21.0,
            temp_min: Some(15.0),
            temp_max: Some(24.0),
            code: 1,
            humidity: Some(50.0),
            wind: Some(10.0),
            is_day: true,
            imperial: false,
            place: Some("Berlin".into()),
        };
        SystemValues {
            cpu: Some(50.0),
            memory: Some(MemoryInfo { total: 100, available: 50 }),
            disks: [(sources::DEFAULT_DISK_PATH.to_owned(), DiskInfo { total: 100, free: 50 })].into_iter().collect(),
            networks: [(None, NetRates { up: 1000.0, down: 2000.0 })].into_iter().collect(),
            battery: Some(BatteryInfo { percent: Some(50), state: BatteryState::Discharging, seconds_left: None }),
            volume: Some(VolumeInfo { percent: 50, muted: false }),
            microphone: Some(VolumeInfo { percent: 50, muted: false }),
            wifi: Some(metrics::WifiInfo { state: WifiState::Connected, ssid: Some("home".into()), signal: Some(50) }),
            bluetooth: Some(metrics::BluetoothInfo { on: true, connected: 1, devices: vec!["Buds".into()] }),
            brightness: Some(50),
            gpu: Some(metrics::GpuInfo { percent: 50.0, memory: Some(1 << 30) }),
            weather: [(berlin, weather)].into_iter().collect(),
            media: Some(MediaInfo {
                title: "Song".into(),
                artist: "Band".into(),
                album: "Album".into(),
                state: PlaybackState::Playing,
            }),
            keyboard: Some(metrics::KeyboardInfo::from_locale_name("en-US")),
            uptime: Some(Duration::from_secs(90_000)),
            custom: [("custom".to_owned(), "output".to_owned())].into_iter().collect(),
            // One window on each monitor of `state()` (unmanaged), so that the scope matters.
            tasks: Some(taskbar::TaskList {
                windows: [(9001, r"C:\x.exe", 2000), (9002, r"C:\y.exe", 10)]
                    .into_iter()
                    .map(|(id, exe, x)| taskbar::TaskWindow {
                        id,
                        title: "t".into(),
                        exe: exe.into(),
                        rect: tessera_core::Rect::new(x, 10, 100, 100),
                        ..taskbar::TaskWindow::default()
                    })
                    .collect(),
                foreground: None,
            }),
            lyrics: [
                (
                    LyricsQuery::new(None, None, None),
                    lyrics_info(LyricsStatus::Ready {
                        source: crate::lyrics::LyricsSource::Lrclib,
                        estimated: false,
                        music: false,
                    }),
                ),
                (
                    LyricsQuery { dir: Some("missing".into()), ..LyricsQuery::new(None, None, None) },
                    lyrics_info(LyricsStatus::Missing),
                ),
            ]
            .into_iter()
            .collect(),
        }
    }

    fn lyrics_info(status: LyricsStatus) -> LyricsInfo {
        LyricsInfo {
            title: "Song".into(),
            artist: "Band".into(),
            album: "Album".into(),
            playing: true,
            status,
            sung: "Hello".into(),
            line: "Hello world".into(),
            over: false,
            next: "Next line".into(),
        }
    }

    /// `WidgetKind::fields` (the options the settings show for a widget type and the validation
    /// accepts for it) lists exactly the options each kind reads: setting one of them changes
    /// what the widget shows, does or makes the bar poll; setting any other changes nothing. The
    /// options of the popups are read by the Windows layer, with the popup of the kind.
    #[test]
    fn widget_kind_fields_match_the_widgets() {
        use tessera_config::bar::{BarConfig, WIDGET_KIND_KEYS, WeatherUnits};
        let s = state();
        let values = full_values();
        // What the widget shows (online and offline), what its gestures do and what it polls.
        let observe = |kind: WidgetKind, cfg: &WidgetConfig| -> String {
            let mut w = Widget::new(kind.name(), kind, cfg.clone(), Section::Left);
            let online = ctx(&values, Some(&s), "MON-A");
            w.refresh(&online);
            let mut out = format!("{:?}", w.view());
            for g in [Gesture::Left, Gesture::Right, Gesture::Middle, Gesture::ScrollUp, Gesture::ScrollDown] {
                out.push_str(&format!("{:?}", w.action(g, Some(0), &online)));
            }
            w.refresh(&Context { offline: true, ..ctx(&values, None, "MON-A") });
            out.push_str(&format!("{:?}", w.view()));
            let bar = BarConfig {
                left: vec![kind.name().to_owned()],
                center: Vec::new(),
                right: Vec::new(),
                widgets: [(kind.name().to_owned(), cfg.clone())].into_iter().collect(),
                ..BarConfig::default()
            };
            out.push_str(&format!("{:?}", sources::plan(&bar)));
            out
        };
        // The same widget table on both sides; a probe sets its keys on one side only.
        let base = || WidgetConfig {
            label: Some("L".into()),
            command: Some("echo a".into()),
            location: Some("Berlin".into()),
            ..WidgetConfig::default()
        };
        type Probe = (&'static [&'static str], fn(&mut WidgetConfig, bool));
        let probes: [Probe; 26] = [
            (&["interval_ms"], |c, on| c.interval_ms = on.then_some(654_321)),
            (&["tooltip"], |c, on| c.tooltip = on.then(|| "probe".into())),
            (&["label"], |c, on| c.label = Some(if on { "PROBE" } else { "L" }.into())),
            (&["command"], |c, on| c.command = Some(if on { "echo b" } else { "echo a" }.into())),
            (&["warning"], |c, on| c.warning = on.then_some(50.0)),
            (&["critical"], |c, on| c.critical = on.then_some(50.0)),
            (&["hide_empty"], |c, on| c.hide_empty = on.then_some(true)),
            (&["path"], |c, on| c.path = on.then(|| "D:\\".into())),
            (&["interface"], |c, on| c.interface = on.then(|| "Ethernet".into())),
            (&["active_format"], |c, on| c.active_format = on.then(|| "A".into())),
            (&["populated_format"], |c, on| c.populated_format = on.then(|| "P".into())),
            (&["empty_format"], |c, on| c.empty_format = on.then(|| "E".into())),
            // `{icon}` in the format, so that the icon shows.
            (&["icons"], |c, on| {
                c.format = Some("{icon}".into());
                c.icons = on.then(|| ["1", "web", "bsp"].into_iter().map(|k| (k.to_owned(), "I".to_owned())).collect());
            }),
            (&["offline_label"], |c, on| c.offline_label = on.then(|| "OFF".into())),
            (&["step"], |c, on| c.step = on.then_some(37)),
            (&["location"], |c, on| c.location = Some(if on { "Paris" } else { "Berlin" }.into())),
            (&["latitude", "longitude"], |c, on| {
                c.latitude = on.then_some(1.0);
                c.longitude = on.then_some(2.0);
            }),
            (&["units"], |c, on| c.units = on.then_some(WeatherUnits::Imperial)),
            (&["scope"], |c, on| c.scope = on.then_some(tessera_config::bar::TaskbarScope::Monitor)),
            (&["icon_size"], |c, on| c.icon_size = on.then_some(24)),
            (&["offset_ms"], |c, on| c.offset_ms = on.then_some(400)),
            (&["online"], |c, on| c.online = on.then_some(false)),
            (&["lyrics_dir"], |c, on| c.lyrics_dir = on.then(|| "C:\\lrc".into())),
            (&["reveal"], |c, on| c.reveal = on.then_some(tessera_config::bar::LyricsReveal::Line)),
            // A folder whose query has no lyrics in the values, so that the fallback shows.
            (&["fallback"], |c, on| {
                c.lyrics_dir = Some("missing".into());
                c.fallback = on.then_some(tessera_config::bar::LyricsFallback::Hide);
            }),
            (&["week_start", "week_numbers"], |_, _| {}),
        ];
        let mut covered: Vec<&str> = probes.iter().flat_map(|(keys, _)| keys.iter().copied()).collect();
        covered.push("menu");
        for key in WIDGET_KIND_KEYS {
            assert!(covered.contains(&key), "{key} has no probe");
        }
        for kind in WidgetKind::ALL {
            for (keys, set) in &probes {
                let (mut without, mut with) = (base(), base());
                set(&mut without, false);
                set(&mut with, true);
                let uses = kind.uses(keys[0]);
                assert!(keys.iter().all(|k| kind.uses(k) == uses), "{kind:?} {keys:?}");
                if keys[0] == "week_start" {
                    // The calendar popup reads them.
                    assert_eq!(uses, PopupKind::of(kind) == Some(PopupKind::Calendar), "{kind:?} {keys:?}");
                    continue;
                }
                let changed = observe(kind, &without) != observe(kind, &with);
                assert_eq!(changed, uses, "{kind:?} {keys:?}: fields() says {uses}, the widget says {changed}");
            }
            // The power menu reads `menu`.
            assert_eq!(kind.uses("menu"), PopupKind::of(kind) == Some(PopupKind::PowerMenu), "{kind:?}");
            // The built-in actions that do something on this kind.
            for action in BarAction::ALL {
                let cfg = WidgetConfig {
                    alt_format: Some("alt".into()),
                    on_click: Some(action.into()),
                    ..WidgetConfig::default()
                };
                let w = widget(kind, cfg);
                let does = w.action(Gesture::Left, None, &ctx(&values, Some(&s), "MON-A")) != Action::None;
                assert_eq!(does, action.applies_to(kind), "{kind:?} {action:?}");
            }
        }
    }

    /// P4v9-N5: what a lyrics widget shows in each state.
    #[test]
    fn lyrics_states() {
        use crate::lyrics::LyricsSource;
        use tessera_config::bar::{LyricsFallback, LyricsReveal};
        let ready = |music| LyricsStatus::Ready { source: LyricsSource::Lrclib, estimated: true, music };
        let shown = |info: &LyricsInfo, cfg: &WidgetConfig| {
            lyrics_content(info, cfg).map(|c| {
                let line = c.lookup("line").map(|v| format!("{v:?}")).unwrap_or_default();
                (line, c.icon.into_owned(), c.tone, c.tooltip.unwrap_or_default())
            })
        };
        let cfg = WidgetConfig::default();
        let (line, icon, tone, tooltip) = shown(&lyrics_info(ready(false)), &cfg).unwrap();
        assert!(line.contains("\"Hello\"") && !line.contains("world"), "{line}");
        assert_eq!((icon.as_str(), tone), (icons::LYRICS, Tone::Normal));
        assert_eq!(tooltip, "Band \u{2013} Song \u{b7} next: Next line \u{b7} LRCLIB, word timing estimated");
        let whole = WidgetConfig { reveal: Some(LyricsReveal::Line), ..WidgetConfig::default() };
        assert!(shown(&lyrics_info(ready(false)), &whole).unwrap().0.contains("Hello world"));
        assert!(shown(&lyrics_info(ready(true)), &cfg).unwrap().0.contains(lyrics::MUSIC), "music break");
        assert!(shown(&lyrics_info(LyricsStatus::Instrumental), &cfg).unwrap().0.contains(lyrics::MUSIC));
        // Paused: frozen line, muted, pause icon.
        let paused = LyricsInfo { playing: false, ..lyrics_info(ready(false)) };
        let (_, icon, tone, _) = shown(&paused, &cfg).unwrap();
        assert_eq!((icon.as_str(), tone), (icons::PAUSE, Tone::Muted));
        // Without lyrics: artist and title, muted (the default `fallback = "title"`), or hidden
        // with `fallback = "hide"`.
        assert_eq!(LyricsFallback::default(), LyricsFallback::Title);
        let title = WidgetConfig { fallback: Some(LyricsFallback::Title), ..WidgetConfig::default() };
        let hide = WidgetConfig { fallback: Some(LyricsFallback::Hide), ..WidgetConfig::default() };
        for (status, about) in [
            (LyricsStatus::Missing, "no synchronized lyrics"),
            (LyricsStatus::Searching, "looking up lyrics"),
            (LyricsStatus::Unavailable, "lyrics cannot be fetched right now"),
        ] {
            assert!(shown(&lyrics_info(status), &hide).is_none(), "{status:?} hides with fallback = hide");
            for with in [&cfg, &title] {
                let (line, _, tone, tooltip) = shown(&lyrics_info(status), with).unwrap();
                assert!(line.contains("Band \u{2013} Song") && tone == Tone::Muted, "{line}");
                assert!(tooltip.ends_with(about), "{tooltip}");
            }
        }
        // Without artist and title there is nothing to fall back to.
        let unknown = LyricsInfo { title: String::new(), artist: String::new(), ..lyrics_info(LyricsStatus::Missing) };
        assert!(shown(&unknown, &cfg).is_none());
        // Long lines keep their end.
        assert_eq!(keep_tail("one two three four", 9), "\u{2026}ree four");
        assert_eq!(keep_tail("short", 9), "short");
        assert_eq!(keep_tail("abc", 0), "");
    }
}
