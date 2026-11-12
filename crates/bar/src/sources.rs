//! Data sources: which ones a configuration needs, the updates they produce and the values the
//! widgets are rendered from.
//!
//! A source only runs when a widget of its kind is placed in the bar. Polling sources are
//! deduplicated (two `cpu` widgets share one sampler running at the shorter interval) and
//! parameterised sources (disk path, network interface, custom command) run once per distinct
//! parameter.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use tessera_config::BarConfig;
use tessera_config::bar::WidgetKind;

use crate::format::ClockFormat;
use crate::lyrics::{LyricsInfo, LyricsQuery};
use crate::metrics::{
    BatteryInfo, BluetoothInfo, DiskInfo, GpuInfo, KeyboardInfo, MediaInfo, MemoryInfo, NetRates, VolumeInfo, WifiInfo,
};
use crate::weather::{WeatherInfo, WeatherPlace, WeatherQuery, degrees_e4};

/// Default disk widget path.
pub const DEFAULT_DISK_PATH: &str = "C:\\";

/// Shortest polling interval accepted for built-in sources.
pub const MIN_INTERVAL: Duration = Duration::from_millis(100);
/// Shortest polling interval accepted for custom commands.
pub const MIN_CUSTOM_INTERVAL: Duration = Duration::from_secs(1);

/// A polled source and its parameter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PollKind {
    /// Processor load (`GetSystemTimes`).
    Cpu,
    /// Physical memory (`GlobalMemoryStatusEx`).
    Memory,
    /// Free space of a volume (`GetDiskFreeSpaceExW`).
    Disk(String),
    /// Transfer rates of one interface (`Some(alias)`) or all interfaces (`None`).
    Network(Option<String>),
    /// Battery state (`GetSystemPowerStatus`).
    Battery,
    /// Keyboard layout of the foreground window.
    KeyboardLayout,
    /// Time since boot (`GetTickCount64`).
    Uptime,
    /// Output of the command of a custom widget.
    Custom {
        /// Widget name.
        widget: String,
        /// Command line.
        command: String,
    },
    /// The Wi-Fi connection (WLAN API).
    Wifi,
    /// The Bluetooth radio and connected devices.
    Bluetooth,
    /// Brightness of the built-in display (WMI).
    Brightness,
    /// GPU utilisation (performance counters).
    Gpu,
    /// The weather at a place (Open-Meteo).
    Weather(WeatherQuery),
}

impl PollKind {
    /// Whether the source runs on a thread of its own ("poller") instead of the sampler thread:
    /// sources with expensive, slow or apartment bound state (performance counter queries, WMI
    /// and WinRT objects, HTTP requests), so that they never delay the clock or other sources.
    #[must_use]
    pub const fn dedicated(&self) -> bool {
        matches!(self, Self::Wifi | Self::Bluetooth | Self::Brightness | Self::Gpu | Self::Weather(_))
    }

    /// The widget kind the source is for.
    #[must_use]
    pub const fn widget_kind(&self) -> WidgetKind {
        match self {
            Self::Cpu => WidgetKind::Cpu,
            Self::Memory => WidgetKind::Memory,
            Self::Disk(_) => WidgetKind::Disk,
            Self::Network(_) => WidgetKind::Network,
            Self::Battery => WidgetKind::Battery,
            Self::KeyboardLayout => WidgetKind::KeyboardLayout,
            Self::Uptime => WidgetKind::Uptime,
            Self::Custom { .. } => WidgetKind::Custom,
            Self::Wifi => WidgetKind::Wifi,
            Self::Bluetooth => WidgetKind::Bluetooth,
            Self::Brightness => WidgetKind::Brightness,
            Self::Gpu => WidgetKind::Gpu,
            Self::Weather(_) => WidgetKind::Weather,
        }
    }
}

/// A polled source with its interval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollJob {
    /// What to sample.
    pub kind: PollKind,
    /// Sampling interval.
    pub interval: Duration,
}

/// Everything the configuration needs sampled.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourcePlan {
    /// Sources polled by the sampler thread (sorted, deduplicated).
    pub polls: Vec<PollJob>,
    /// Sources with a poller thread of their own (see [`PollKind::dedicated`]).
    pub dedicated: Vec<PollJob>,
    /// Clock ticks: `Some(true)` every second, `Some(false)` every minute, `None` without clock.
    ///
    /// [`plan`] derives it from the `format` of the clock widgets (the format shown at start).
    /// While a clock shows its `alt_format`, the UI thread replaces it with the resolution of the
    /// formats actually shown (see [`crate::model::BarModel::clock_needs_seconds`]), so a clock
    /// whose seconds are only in the alternative format ticks once a minute most of the time.
    pub clock_seconds: Option<bool>,
    /// The volume source (event driven) is needed.
    pub volume: bool,
    /// The microphone source (event driven) is needed.
    pub microphone: bool,
    /// The media source is needed, with its polling interval.
    pub media: Option<Duration>,
    /// The window list of the taskbar is needed (event driven).
    pub taskbar: bool,
    /// The lyrics source is needed.
    pub lyrics: Option<LyricsPlan>,
}

/// What the lyrics thread produces: one [`LyricsInfo`] per distinct query, reading the media
/// session every `interval`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsPlan {
    /// How often the media session is read (the shortest `interval_ms` of the lyrics widgets).
    pub interval: Duration,
    /// The distinct queries of the lyrics widgets, sorted.
    pub queries: Vec<LyricsQuery>,
}

/// Effective interval of a widget: `interval_ms` if configured, else the kind's default, clamped
/// to the minimum for the kind. `None` for event driven and static widgets.
#[must_use]
pub fn widget_interval(kind: WidgetKind, interval_ms: Option<u64>) -> Option<Duration> {
    let default = kind.default_interval_ms()?;
    let min = Duration::from_millis(kind.min_interval_ms()).max(MIN_INTERVAL);
    Some(Duration::from_millis(interval_ms.unwrap_or(default)).max(min))
}

/// The weather query of a weather widget (`None` without a place).
#[must_use]
pub fn weather_query(cfg: &tessera_config::bar::WidgetConfig) -> Option<WeatherQuery> {
    let imperial = cfg.units == Some(tessera_config::bar::WeatherUnits::Imperial);
    let place = match (cfg.latitude, cfg.longitude, cfg.location.as_deref().map(str::trim)) {
        (Some(lat), Some(lon), _) if lat.is_finite() && lon.is_finite() => {
            WeatherPlace::Coordinates { latitude: degrees_e4(lat), longitude: degrees_e4(lon) }
        }
        (_, _, Some(name)) if !name.is_empty() => WeatherPlace::Name(name.to_owned()),
        _ => return None,
    };
    Some(WeatherQuery { place, imperial })
}

/// Determines the sources needed by the widgets placed in the bar.
#[must_use]
pub fn plan(bar: &BarConfig) -> SourcePlan {
    plan_all([bar])
}

/// Determines the sources needed by the widgets placed in any of the bars (the effective
/// configurations of the bars on the connected monitors, see [`BarConfig::for_monitor`]).
#[must_use]
pub fn plan_all<'a>(bars: impl IntoIterator<Item = &'a BarConfig>) -> SourcePlan {
    let mut polls: BTreeMap<PollKind, Duration> = BTreeMap::new();
    let mut plan = SourcePlan::default();
    let mut add = |kind: PollKind, interval: Duration| {
        polls.entry(kind).and_modify(|i| *i = (*i).min(interval)).or_insert(interval);
    };
    let mut seen = std::collections::HashSet::new();
    for (bar, name) in bars.into_iter().flat_map(|b| b.referenced_widgets().map(move |n| (b, n))) {
        if !seen.insert(name) {
            continue;
        }
        let Some((kind, cfg)) = bar.widget(name) else { continue };
        let Some(interval) = widget_interval(kind, cfg.interval_ms) else { continue };
        match kind {
            WidgetKind::Cpu => add(PollKind::Cpu, interval),
            WidgetKind::Memory => add(PollKind::Memory, interval),
            WidgetKind::Disk => add(PollKind::Disk(disk_path(cfg.path.as_deref())), interval),
            WidgetKind::Network => add(PollKind::Network(network_interface(cfg.interface.as_deref())), interval),
            WidgetKind::Battery => add(PollKind::Battery, interval),
            WidgetKind::KeyboardLayout => add(PollKind::KeyboardLayout, interval),
            WidgetKind::Uptime => add(PollKind::Uptime, interval),
            WidgetKind::Custom => {
                if let Some(command) = cfg.command.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                    add(PollKind::Custom { widget: name.to_owned(), command: command.to_owned() }, interval);
                }
            }
            WidgetKind::Clock => {
                let format = cfg.format.as_deref().unwrap_or(ClockFormat::DEFAULT);
                let seconds = ClockFormat::parse_or_default(format).0.needs_seconds();
                plan.clock_seconds = Some(plan.clock_seconds.unwrap_or(false) || seconds);
            }
            WidgetKind::Volume => plan.volume = true,
            WidgetKind::Microphone => plan.microphone = true,
            WidgetKind::Media => plan.media = Some(plan.media.map_or(interval, |i| i.min(interval))),
            WidgetKind::Wifi => add(PollKind::Wifi, interval),
            WidgetKind::Bluetooth => add(PollKind::Bluetooth, interval),
            WidgetKind::Brightness => add(PollKind::Brightness, interval),
            WidgetKind::Gpu => add(PollKind::Gpu, interval),
            WidgetKind::Weather => {
                if let Some(query) = weather_query(&cfg) {
                    add(PollKind::Weather(query), interval);
                }
            }
            WidgetKind::Workspaces
            | WidgetKind::Layout
            | WidgetKind::Title
            | WidgetKind::Text
            | WidgetKind::Separator
            | WidgetKind::Power
            | WidgetKind::Tray => {}
            WidgetKind::Taskbar => plan.taskbar = true,
            WidgetKind::Lyrics => {
                let lyrics = plan.lyrics.get_or_insert_with(|| LyricsPlan { interval, queries: Vec::new() });
                lyrics.interval = lyrics.interval.min(interval);
                let query = LyricsQuery::of(&cfg);
                if let Err(i) = lyrics.queries.binary_search(&query) {
                    lyrics.queries.insert(i, query);
                }
            }
        }
    }
    let (dedicated, polls): (Vec<PollJob>, Vec<PollJob>) =
        polls.into_iter().map(|(kind, interval)| PollJob { kind, interval }).partition(|j| j.kind.dedicated());
    plan.polls = polls;
    plan.dedicated = dedicated;
    plan
}

/// The disk path of a widget (default `C:\`).
#[must_use]
pub fn disk_path(path: Option<&str>) -> String {
    path.map(str::trim).filter(|p| !p.is_empty()).unwrap_or(DEFAULT_DISK_PATH).to_owned()
}

/// The network interface of a widget (`None` = all interfaces).
#[must_use]
pub fn network_interface(interface: Option<&str>) -> Option<String> {
    interface.map(str::trim).filter(|i| !i.is_empty() && !i.eq_ignore_ascii_case("all")).map(str::to_owned)
}

/// Delay until the next clock boundary: the next full second (`seconds`) or minute, measured
/// from `since_epoch` (wall clock). A small margin makes sure the tick lands after the boundary.
#[must_use]
pub fn until_next_tick(since_epoch: Duration, seconds: bool) -> Duration {
    const MARGIN: Duration = Duration::from_millis(5);
    let period_ms: u128 = if seconds { 1_000 } else { 60_000 };
    let into = since_epoch.as_millis() % period_ms;
    let left = u64::try_from(period_ms - into).unwrap_or(1_000);
    Duration::from_millis(left) + MARGIN
}

/// Identity of an update for coalescing: only the newest update per key is kept.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SourceKey {
    /// [`SourceUpdate::Cpu`].
    Cpu,
    /// [`SourceUpdate::Memory`].
    Memory,
    /// [`SourceUpdate::Disk`].
    Disk(String),
    /// [`SourceUpdate::Network`].
    Network(Option<String>),
    /// [`SourceUpdate::Battery`].
    Battery,
    /// [`SourceUpdate::Volume`].
    Volume,
    /// [`SourceUpdate::Microphone`].
    Microphone,
    /// [`SourceUpdate::Wifi`].
    Wifi,
    /// [`SourceUpdate::Bluetooth`].
    Bluetooth,
    /// [`SourceUpdate::Brightness`].
    Brightness,
    /// [`SourceUpdate::Gpu`].
    Gpu,
    /// [`SourceUpdate::Weather`].
    Weather(WeatherQuery),
    /// [`SourceUpdate::Media`].
    Media,
    /// [`SourceUpdate::KeyboardLayout`].
    KeyboardLayout,
    /// [`SourceUpdate::Uptime`].
    Uptime,
    /// [`SourceUpdate::ClockTick`].
    Clock,
    /// [`SourceUpdate::Custom`].
    Custom(String),
    /// [`SourceUpdate::Lyrics`].
    Lyrics(LyricsQuery),
}

/// A new reading of a source.
#[derive(Debug, Clone, PartialEq)]
pub enum SourceUpdate {
    /// Processor load in percent.
    Cpu(f32),
    /// Memory usage.
    Memory(MemoryInfo),
    /// Space of a volume (`None` if the path cannot be queried).
    Disk {
        /// Path as configured.
        path: String,
        /// The reading.
        info: Option<DiskInfo>,
    },
    /// Network transfer rates.
    Network {
        /// Interface filter as configured.
        interface: Option<String>,
        /// The rates.
        rates: NetRates,
    },
    /// Battery state (`None` without battery).
    Battery(Option<BatteryInfo>),
    /// Volume (`None` without output device).
    Volume(Option<VolumeInfo>),
    /// Microphone level (`None` without recording device).
    Microphone(Option<VolumeInfo>),
    /// Wi-Fi connection (`None` without a wireless adapter).
    Wifi(Option<WifiInfo>),
    /// Bluetooth state (`None` without a Bluetooth radio).
    Bluetooth(Option<BluetoothInfo>),
    /// Brightness of the built-in display in percent (`None` if it cannot be read).
    Brightness(Option<u8>),
    /// GPU usage (`None` if unavailable).
    Gpu(Option<GpuInfo>),
    /// The weather at a place (`None` while unknown or after an error).
    Weather {
        /// The query.
        query: WeatherQuery,
        /// The weather.
        info: Option<WeatherInfo>,
    },
    /// Media session (`None` without session).
    Media(Option<MediaInfo>),
    /// Keyboard layout (`None` if unknown).
    KeyboardLayout(Option<KeyboardInfo>),
    /// Time since boot.
    Uptime(Duration),
    /// The clock reached a new second or minute.
    ClockTick,
    /// Output of a custom command (`None` if it failed).
    Custom {
        /// Widget name.
        widget: String,
        /// Sanitised first output line.
        output: Option<String>,
    },
    /// What a lyrics query shows (`None` without a track).
    Lyrics {
        /// The query.
        query: LyricsQuery,
        /// What it shows.
        info: Option<LyricsInfo>,
    },
}

impl SourceKey {
    /// The widget kind whose view depends on this source.
    #[must_use]
    pub const fn kind(&self) -> WidgetKind {
        match self {
            Self::Cpu => WidgetKind::Cpu,
            Self::Memory => WidgetKind::Memory,
            Self::Disk(_) => WidgetKind::Disk,
            Self::Network(_) => WidgetKind::Network,
            Self::Battery => WidgetKind::Battery,
            Self::Volume => WidgetKind::Volume,
            Self::Microphone => WidgetKind::Microphone,
            Self::Wifi => WidgetKind::Wifi,
            Self::Bluetooth => WidgetKind::Bluetooth,
            Self::Brightness => WidgetKind::Brightness,
            Self::Gpu => WidgetKind::Gpu,
            Self::Weather(_) => WidgetKind::Weather,
            Self::Media => WidgetKind::Media,
            Self::KeyboardLayout => WidgetKind::KeyboardLayout,
            Self::Uptime => WidgetKind::Uptime,
            Self::Clock => WidgetKind::Clock,
            Self::Custom(_) => WidgetKind::Custom,
            Self::Lyrics(_) => WidgetKind::Lyrics,
        }
    }
}

/// A set of widget kinds: the widgets an update can change. Refreshing only those keeps the
/// work per update proportional to what actually changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct KindSet(u32);

impl KindSet {
    /// No kind.
    pub const EMPTY: Self = Self(0);
    /// Every kind.
    pub const ALL: Self = Self((1 << WidgetKind::ALL.len()) - 1);
    /// The kinds rendered from the window manager state.
    pub const WINDOW_MANAGER: Self = Self(
        Self::bit(WidgetKind::Workspaces)
            | Self::bit(WidgetKind::Layout)
            | Self::bit(WidgetKind::Title)
            | Self::bit(WidgetKind::Taskbar),
    );

    const fn bit(kind: WidgetKind) -> u32 {
        let index = match kind {
            WidgetKind::Workspaces => 0,
            WidgetKind::Layout => 1,
            WidgetKind::Title => 2,
            WidgetKind::Clock => 3,
            WidgetKind::Cpu => 4,
            WidgetKind::Memory => 5,
            WidgetKind::Disk => 6,
            WidgetKind::Network => 7,
            WidgetKind::Battery => 8,
            WidgetKind::Volume => 9,
            WidgetKind::Media => 10,
            WidgetKind::KeyboardLayout => 11,
            WidgetKind::Uptime => 12,
            WidgetKind::Custom => 13,
            WidgetKind::Text => 14,
            WidgetKind::Separator => 15,
            WidgetKind::Power => 16,
            WidgetKind::Microphone => 17,
            WidgetKind::Wifi => 18,
            WidgetKind::Bluetooth => 19,
            WidgetKind::Brightness => 20,
            WidgetKind::Gpu => 21,
            WidgetKind::Weather => 22,
            WidgetKind::Tray => 23,
            WidgetKind::Taskbar => 24,
            WidgetKind::Lyrics => 25,
        };
        1 << index
    }

    /// The set containing only `kind`.
    #[must_use]
    pub const fn of(kind: WidgetKind) -> Self {
        Self(Self::bit(kind))
    }

    /// Adds `kind`.
    pub const fn insert(&mut self, kind: WidgetKind) {
        self.0 |= Self::bit(kind);
    }

    /// The union of both sets.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether `kind` is in the set.
    #[must_use]
    pub const fn contains(self, kind: WidgetKind) -> bool {
        self.0 & Self::bit(kind) != 0
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl SourceUpdate {
    /// The coalescing key.
    #[must_use]
    pub fn key(&self) -> SourceKey {
        match self {
            Self::Cpu(_) => SourceKey::Cpu,
            Self::Memory(_) => SourceKey::Memory,
            Self::Disk { path, .. } => SourceKey::Disk(path.clone()),
            Self::Network { interface, .. } => SourceKey::Network(interface.clone()),
            Self::Battery(_) => SourceKey::Battery,
            Self::Volume(_) => SourceKey::Volume,
            Self::Microphone(_) => SourceKey::Microphone,
            Self::Wifi(_) => SourceKey::Wifi,
            Self::Bluetooth(_) => SourceKey::Bluetooth,
            Self::Brightness(_) => SourceKey::Brightness,
            Self::Gpu(_) => SourceKey::Gpu,
            Self::Weather { query, .. } => SourceKey::Weather(query.clone()),
            Self::Media(_) => SourceKey::Media,
            Self::KeyboardLayout(_) => SourceKey::KeyboardLayout,
            Self::Uptime(_) => SourceKey::Uptime,
            Self::ClockTick => SourceKey::Clock,
            Self::Custom { widget, .. } => SourceKey::Custom(widget.clone()),
            Self::Lyrics { query, .. } => SourceKey::Lyrics(query.clone()),
        }
    }
}

/// The latest value of every source; widgets are rendered from it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemValues {
    /// Processor load in percent.
    pub cpu: Option<f32>,
    /// Memory usage.
    pub memory: Option<MemoryInfo>,
    /// Space per configured disk path.
    pub disks: HashMap<String, DiskInfo>,
    /// Rates per configured interface filter.
    pub networks: HashMap<Option<String>, NetRates>,
    /// Battery state.
    pub battery: Option<BatteryInfo>,
    /// Output volume.
    pub volume: Option<VolumeInfo>,
    /// Recording level.
    pub microphone: Option<VolumeInfo>,
    /// Wi-Fi connection.
    pub wifi: Option<WifiInfo>,
    /// Bluetooth state.
    pub bluetooth: Option<BluetoothInfo>,
    /// Display brightness in percent.
    pub brightness: Option<u8>,
    /// GPU usage.
    pub gpu: Option<GpuInfo>,
    /// Weather per query.
    pub weather: HashMap<WeatherQuery, WeatherInfo>,
    /// Current media session.
    pub media: Option<MediaInfo>,
    /// Keyboard layout of the foreground window.
    pub keyboard: Option<KeyboardInfo>,
    /// Time since boot.
    pub uptime: Option<Duration>,
    /// Output per custom widget.
    pub custom: HashMap<String, String>,
    /// The windows of the taskbar (`None` while no taskbar is placed).
    pub tasks: Option<crate::taskbar::TaskList>,
    /// What each lyrics query shows.
    pub lyrics: HashMap<LyricsQuery, LyricsInfo>,
}

impl SystemValues {
    /// Applies an update. Returns `true` if a value changed (clock ticks always count as a
    /// change because the time moved on).
    pub fn apply(&mut self, update: SourceUpdate) -> bool {
        fn set<T: PartialEq>(slot: &mut T, value: T) -> bool {
            if *slot == value {
                false
            } else {
                *slot = value;
                true
            }
        }
        match update {
            SourceUpdate::Cpu(v) => set(&mut self.cpu, Some(v)),
            SourceUpdate::Memory(v) => set(&mut self.memory, Some(v)),
            SourceUpdate::Disk { path, info } => replace_entry(&mut self.disks, path, info),
            SourceUpdate::Network { interface, rates } => replace_entry(&mut self.networks, interface, Some(rates)),
            SourceUpdate::Battery(v) => set(&mut self.battery, v),
            SourceUpdate::Volume(v) => set(&mut self.volume, v),
            SourceUpdate::Microphone(v) => set(&mut self.microphone, v),
            SourceUpdate::Wifi(v) => set(&mut self.wifi, v),
            SourceUpdate::Bluetooth(v) => set(&mut self.bluetooth, v),
            SourceUpdate::Brightness(v) => set(&mut self.brightness, v),
            SourceUpdate::Gpu(v) => set(&mut self.gpu, v),
            SourceUpdate::Weather { query, info } => replace_entry(&mut self.weather, query, info),
            SourceUpdate::Media(v) => set(&mut self.media, v),
            SourceUpdate::KeyboardLayout(v) => set(&mut self.keyboard, v),
            SourceUpdate::Uptime(v) => set(&mut self.uptime, Some(v)),
            SourceUpdate::ClockTick => true,
            SourceUpdate::Custom { widget, output } => {
                replace_entry(&mut self.custom, widget, output.filter(|o| !o.is_empty()))
            }
            SourceUpdate::Lyrics { query, info } => replace_entry(&mut self.lyrics, query, info),
        }
    }
}

impl SystemValues {
    /// Forgets the value of a source that no longer runs (its widgets were removed), so that a
    /// widget added later does not show a stale reading. Returns whether a value was removed.
    pub fn forget(&mut self, kind: &PollKind) -> bool {
        fn clear<T>(slot: &mut Option<T>) -> bool {
            slot.take().is_some()
        }
        match kind {
            PollKind::Cpu => clear(&mut self.cpu),
            PollKind::Memory => clear(&mut self.memory),
            PollKind::Disk(path) => self.disks.remove(path).is_some(),
            PollKind::Network(filter) => self.networks.remove(filter).is_some(),
            PollKind::Battery => clear(&mut self.battery),
            PollKind::KeyboardLayout => clear(&mut self.keyboard),
            PollKind::Uptime => clear(&mut self.uptime),
            PollKind::Custom { widget, .. } => self.custom.remove(widget).is_some(),
            PollKind::Wifi => clear(&mut self.wifi),
            PollKind::Bluetooth => clear(&mut self.bluetooth),
            PollKind::Brightness => clear(&mut self.brightness),
            PollKind::Gpu => clear(&mut self.gpu),
            PollKind::Weather(query) => self.weather.remove(query).is_some(),
        }
    }
}

/// Inserts, replaces or removes a map entry; returns whether the map changed.
fn replace_entry<K: Eq + std::hash::Hash, V: PartialEq>(map: &mut HashMap<K, V>, key: K, value: Option<V>) -> bool {
    match value {
        Some(v) => match map.get_mut(&key) {
            Some(old) if *old == v => false,
            Some(old) => {
                *old = v;
                true
            }
            None => {
                map.insert(key, v);
                true
            }
        },
        None => map.remove(&key).is_some(),
    }
}

#[cfg(test)]
mod tests {
    use tessera_config::bar::WidgetConfig;

    use super::*;

    fn bar(left: &[&str], widgets: &[(&str, WidgetConfig)]) -> BarConfig {
        BarConfig {
            left: left.iter().map(|s| (*s).to_owned()).collect(),
            center: vec![],
            right: vec![],
            widgets: widgets.iter().map(|(n, w)| ((*n).to_owned(), w.clone())).collect(),
            ..BarConfig::default()
        }
    }

    #[test]
    fn plan_only_includes_placed_widgets_and_deduplicates() {
        let cfg = bar(
            &["cpu", "cpu2", "memory", "clock", "volume", "workspaces", "disk", "d2"],
            &[
                ("cpu2", WidgetConfig { kind: Some(WidgetKind::Cpu), interval_ms: Some(500), ..Default::default() }),
                ("d2", WidgetConfig { kind: Some(WidgetKind::Disk), path: Some("D:\\".into()), ..Default::default() }),
                ("unused", WidgetConfig { kind: Some(WidgetKind::Battery), ..Default::default() }),
            ],
        );
        let p = plan(&cfg);
        let kinds: Vec<&PollKind> = p.polls.iter().map(|j| &j.kind).collect();
        assert_eq!(
            kinds,
            [&PollKind::Cpu, &PollKind::Memory, &PollKind::Disk("C:\\".into()), &PollKind::Disk("D:\\".into())]
        );
        assert_eq!(p.polls[0].interval, Duration::from_millis(500), "shortest interval wins");
        assert_eq!(p.clock_seconds, Some(false));
        assert!(p.volume);
        assert_eq!(p.media, None);
    }

    #[test]
    fn stopped_sources_are_forgotten() {
        let mut v = SystemValues { brightness: Some(50), gpu: None, ..SystemValues::default() };
        v.custom.insert("x".into(), "out".into());
        assert!(v.forget(&PollKind::Brightness));
        assert!(!v.forget(&PollKind::Brightness), "already gone");
        assert!(!v.forget(&PollKind::Gpu));
        assert!(v.forget(&PollKind::Custom { widget: "x".into(), command: "c".into() }));
        assert_eq!(v, SystemValues::default());
    }

    #[test]
    fn heavy_sources_get_their_own_pollers() {
        let cfg = bar(
            &["cpu", "gpu", "wifi", "weather", "rain", "nowhere"],
            &[
                ("weather", WidgetConfig { location: Some(" Berlin ".into()), ..Default::default() }),
                (
                    "rain",
                    WidgetConfig {
                        kind: Some(WidgetKind::Weather),
                        latitude: Some(52.52),
                        longitude: Some(13.41),
                        units: Some(tessera_config::bar::WeatherUnits::Imperial),
                        interval_ms: Some(1_000),
                        ..Default::default()
                    },
                ),
                ("nowhere", WidgetConfig { kind: Some(WidgetKind::Weather), ..Default::default() }),
            ],
        );
        let p = plan(&cfg);
        assert_eq!(p.polls.iter().map(|j| &j.kind).collect::<Vec<_>>(), [&PollKind::Cpu]);
        let dedicated: Vec<&PollKind> = p.dedicated.iter().map(|j| &j.kind).collect();
        assert_eq!(dedicated.len(), 4, "{dedicated:?}");
        assert!(dedicated.contains(&&PollKind::Gpu) && dedicated.contains(&&PollKind::Wifi));
        let rain = p.dedicated.iter().find(|j| matches!(&j.kind, PollKind::Weather(q) if q.imperial)).unwrap();
        assert_eq!(rain.interval, Duration::from_secs(600), "at most every 10 minutes");
        assert!(p.dedicated.iter().all(|j| j.kind.widget_kind() != WidgetKind::Cpu));
        let berlin = WeatherQuery { place: WeatherPlace::Name("Berlin".into()), imperial: false };
        assert!(dedicated.contains(&&PollKind::Weather(berlin)));
    }

    #[test]
    fn plans_of_several_bars_are_merged() {
        let a = bar(&["cpu"], &[]);
        let b = bar(&["memory", "cpu"], &[("cpu", WidgetConfig { interval_ms: Some(500), ..Default::default() })]);
        let p = plan_all([&a, &b]);
        let kinds: Vec<&PollKind> = p.polls.iter().map(|j| &j.kind).collect();
        assert_eq!(kinds, [&PollKind::Cpu, &PollKind::Memory]);
        assert_eq!(plan_all([]), SourcePlan::default(), "no bar, no sources");
    }

    #[test]
    fn plan_clock_resolution_follows_the_initial_format() {
        let with = |format: Option<&str>, alt: Option<&str>| {
            let cfg =
                WidgetConfig { format: format.map(Into::into), alt_format: alt.map(Into::into), ..Default::default() };
            plan(&bar(&["clock"], &[("clock", cfg)])).clock_seconds
        };
        assert_eq!(with(None, None), Some(false), "the default format has minutes only");
        assert_eq!(with(Some("%H:%M:%S"), None), Some(true));
        assert_eq!(with(None, Some("%H:%M:%S")), Some(false), "seconds only while the alt format is shown");
        assert_eq!(with(Some("%Q invalid"), None), Some(false), "invalid formats fall back to the default");
        assert_eq!(plan(&bar(&["cpu"], &[])).clock_seconds, None);
    }

    #[test]
    fn kind_sets() {
        let mut set = KindSet::EMPTY;
        assert!(set.is_empty());
        set.insert(WidgetKind::Cpu);
        assert!(set.contains(WidgetKind::Cpu) && !set.contains(WidgetKind::Memory));
        assert!(WidgetKind::ALL.iter().all(|k| KindSet::ALL.contains(*k)));
        let distinct: std::collections::HashSet<u32> = WidgetKind::ALL.iter().map(|k| KindSet::of(*k).0).collect();
        assert_eq!(distinct.len(), WidgetKind::ALL.len(), "every kind has its own bit");
        assert!(KindSet::WINDOW_MANAGER.contains(WidgetKind::Title));
        assert!(!KindSet::WINDOW_MANAGER.contains(WidgetKind::Clock));
        assert_eq!(KindSet::of(WidgetKind::Clock).union(KindSet::of(WidgetKind::Cpu)).0.count_ones(), 2);
        assert_eq!(SourceKey::Disk("C:\\".into()).kind(), WidgetKind::Disk);
        assert_eq!(SourceUpdate::ClockTick.key().kind(), WidgetKind::Clock);
    }

    #[test]
    fn plan_clock_seconds_and_custom_commands() {
        let cfg = bar(
            &["clock", "weather", "broken"],
            &[
                ("clock", WidgetConfig { format: Some("%H:%M:%S".into()), ..Default::default() }),
                (
                    "weather",
                    WidgetConfig {
                        kind: Some(WidgetKind::Custom),
                        command: Some(" curl wttr.in ".into()),
                        interval_ms: Some(10),
                        ..Default::default()
                    },
                ),
                ("broken", WidgetConfig { kind: Some(WidgetKind::Custom), ..Default::default() }),
            ],
        );
        let p = plan(&cfg);
        assert_eq!(p.clock_seconds, Some(true));
        assert_eq!(
            p.polls,
            vec![PollJob {
                kind: PollKind::Custom { widget: "weather".into(), command: "curl wttr.in".into() },
                interval: MIN_CUSTOM_INTERVAL,
            }]
        );
        assert!(plan(&bar(&["text"], &[])).polls.is_empty());
    }

    #[test]
    fn intervals_and_parameters() {
        assert_eq!(widget_interval(WidgetKind::Cpu, None), Some(Duration::from_secs(2)));
        assert_eq!(widget_interval(WidgetKind::Cpu, Some(1)), Some(MIN_INTERVAL));
        assert_eq!(widget_interval(WidgetKind::Workspaces, Some(500)), None);
        assert_eq!(disk_path(Some("  ")), "C:\\");
        assert_eq!(disk_path(Some("D:\\")), "D:\\");
        assert_eq!(network_interface(Some("All")), None);
        assert_eq!(network_interface(Some("Ethernet")).as_deref(), Some("Ethernet"));
    }

    #[test]
    fn clock_ticks_align_to_boundaries() {
        let t = Duration::from_millis(1_700_000_000_250);
        assert_eq!(until_next_tick(t, true), Duration::from_millis(755));
        // 1_700_000_000_250 ms is 20.25 s into its minute.
        assert_eq!(until_next_tick(t, false), Duration::from_millis(39_755));
        assert_eq!(until_next_tick(Duration::from_secs(60), false), Duration::from_millis(60_005));
    }

    #[test]
    fn values_report_changes() {
        let mut v = SystemValues::default();
        assert!(v.apply(SourceUpdate::Cpu(5.0)));
        assert!(!v.apply(SourceUpdate::Cpu(5.0)));
        assert!(v.apply(SourceUpdate::Disk { path: "C:\\".into(), info: Some(DiskInfo { total: 2, free: 1 }) }));
        assert!(!v.apply(SourceUpdate::Disk { path: "C:\\".into(), info: Some(DiskInfo { total: 2, free: 1 }) }));
        assert!(v.apply(SourceUpdate::Disk { path: "C:\\".into(), info: None }));
        assert!(!v.apply(SourceUpdate::Disk { path: "C:\\".into(), info: None }));
        assert!(v.apply(SourceUpdate::Custom { widget: "w".into(), output: Some("x".into()) }));
        assert!(v.apply(SourceUpdate::Custom { widget: "w".into(), output: Some(String::new()) }));
        assert!(v.custom.is_empty());
        assert!(v.apply(SourceUpdate::ClockTick));
        assert!(!v.apply(SourceUpdate::Battery(None)));
        assert_eq!(SourceUpdate::Custom { widget: "w".into(), output: None }.key(), SourceKey::Custom("w".into()));
    }
}
