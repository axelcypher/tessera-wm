//! Platform independent arithmetic behind the data sources: CPU load from two time samples,
//! network rates from interface counters, battery state, sizes and uptime formatting.
//!
//! The Windows samplers only read raw counters; everything that can go wrong with them
//! (counters going backwards, interfaces appearing and disappearing, unknown battery values)
//! is handled here and covered by unit tests.

use std::collections::HashMap;
use std::time::Duration;

/// One `GetSystemTimes` sample (100 ns units; `kernel` includes `idle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTimes {
    /// Time all processors spent idle.
    pub idle: u64,
    /// Time spent in kernel mode, idle time included.
    pub kernel: u64,
    /// Time spent in user mode.
    pub user: u64,
}

/// CPU load in percent between two samples, or `None` if no time passed or the counters went
/// backwards (which happens when the system resumes or the counters are reset).
#[must_use]
pub fn cpu_usage(prev: CpuTimes, cur: CpuTimes) -> Option<f32> {
    let idle = cur.idle.checked_sub(prev.idle)?;
    let kernel = cur.kernel.checked_sub(prev.kernel)?;
    let user = cur.user.checked_sub(prev.user)?;
    let total = kernel.checked_add(user)?;
    if total == 0 {
        return None;
    }
    let busy = total.saturating_sub(idle);
    #[allow(clippy::cast_precision_loss)]
    let percent = (busy as f64 / total as f64 * 100.0) as f32;
    Some(percent.clamp(0.0, 100.0))
}

/// Physical memory as reported by `GlobalMemoryStatusEx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryInfo {
    /// Installed physical memory in bytes.
    pub total: u64,
    /// Memory available for new allocations in bytes.
    pub available: u64,
}

impl MemoryInfo {
    /// Memory in use in bytes.
    #[must_use]
    pub const fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }

    /// Memory in use in percent (`0` if the total is unknown).
    #[must_use]
    pub fn percent(&self) -> f32 {
        percent_of(self.used(), self.total)
    }
}

/// Space on a volume as reported by `GetDiskFreeSpaceExW`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiskInfo {
    /// Size of the volume in bytes.
    pub total: u64,
    /// Free bytes on the volume.
    pub free: u64,
}

impl DiskInfo {
    /// Bytes in use.
    #[must_use]
    pub const fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }

    /// Space in use in percent (`0` if the size is unknown).
    #[must_use]
    pub fn percent(&self) -> f32 {
        percent_of(self.used(), self.total)
    }
}

/// `part / whole` in percent, clamped to `0..=100`; `0` for an empty whole.
#[must_use]
pub fn percent_of(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let p = (part as f64 / whole as f64 * 100.0) as f32;
    p.clamp(0.0, 100.0)
}

/// Bytes transferred between two readings of a byte counter.
///
/// * `cur >= prev`: the difference.
/// * Both values fit into 32 bits and `cur < prev`: a 32-bit counter wrapped around; the
///   difference is computed modulo 2³².
/// * Otherwise the counter was reset (driver restart, interface reconnect): the transfer since
///   the reset is unknown, so `0` is returned instead of a huge bogus spike.
#[must_use]
pub fn counter_delta(prev: u64, cur: u64) -> u64 {
    if cur >= prev {
        return cur - prev;
    }
    let max32 = u64::from(u32::MAX);
    if prev <= max32 && cur <= max32 && prev - cur > max32 / 2 {
        return (max32 - prev) + cur + 1;
    }
    0
}

/// Byte counters of one network interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InterfaceCounters {
    /// Stable identifier of the interface (e.g. its LUID).
    pub id: u64,
    /// Bytes received.
    pub received: u64,
    /// Bytes sent.
    pub sent: u64,
}

/// Transfer rates in bytes per second.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NetRates {
    /// Upload rate.
    pub up: f64,
    /// Download rate.
    pub down: f64,
}

/// Turns successive counter readings into rates. Interfaces are tracked individually so that
/// an interface disappearing (whose counters would otherwise subtract from the total) or
/// appearing (whose whole history would otherwise count as one interval) does not produce
/// spikes.
#[derive(Debug, Clone, Default)]
pub struct NetRateMeter {
    prev: HashMap<u64, (u64, u64)>,
    primed: bool,
}

impl NetRateMeter {
    /// Shortest interval that yields a rate; shorter intervals would amplify jitter.
    pub const MIN_INTERVAL: Duration = Duration::from_millis(100);

    /// Creates a meter without history.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a reading taken `elapsed` after the previous one and returns the rates, or
    /// `None` for the first reading and for intervals shorter than [`Self::MIN_INTERVAL`] (in
    /// which case the reading is ignored and the next one is measured against the previous).
    pub fn update(&mut self, readings: &[InterfaceCounters], elapsed: Duration) -> Option<NetRates> {
        if self.primed && elapsed < Self::MIN_INTERVAL {
            return None;
        }
        let mut up = 0u64;
        let mut down = 0u64;
        let mut next = HashMap::with_capacity(readings.len());
        for r in readings {
            if let Some(&(rx, tx)) = self.prev.get(&r.id) {
                down = down.saturating_add(counter_delta(rx, r.received));
                up = up.saturating_add(counter_delta(tx, r.sent));
            }
            next.insert(r.id, (r.received, r.sent));
        }
        self.prev = next;
        let was_primed = std::mem::replace(&mut self.primed, true);
        if !was_primed {
            return None;
        }
        let secs = elapsed.as_secs_f64();
        #[allow(clippy::cast_precision_loss)]
        Some(NetRates { up: up as f64 / secs, down: down as f64 / secs })
    }
}

/// Charging state of the battery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BatteryState {
    /// Connected to power and charging.
    Charging,
    /// Running on battery.
    Discharging,
    /// Connected to power and fully charged.
    Full,
    /// Connected to power, not charging (e.g. charge limit reached).
    PluggedIn,
    /// The system does not report the state.
    Unknown,
}

impl BatteryState {
    /// Text for the `{status}` placeholder.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Charging => "charging",
            Self::Discharging => "discharging",
            Self::Full => "full",
            Self::PluggedIn => "plugged in",
            Self::Unknown => "unknown",
        }
    }
}

/// Battery status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BatteryInfo {
    /// Remaining charge in percent, if known.
    pub percent: Option<u8>,
    /// Charging state.
    pub state: BatteryState,
    /// Estimated remaining run time on battery, if known.
    pub seconds_left: Option<u32>,
}

/// `SYSTEM_POWER_STATUS.BatteryFlag`: no system battery.
const BATTERY_FLAG_NO_BATTERY: u8 = 128;
/// `SYSTEM_POWER_STATUS.BatteryFlag`: charging.
const BATTERY_FLAG_CHARGING: u8 = 8;
/// `SYSTEM_POWER_STATUS.BatteryFlag`: status unknown.
const BATTERY_FLAG_UNKNOWN: u8 = 255;

/// Interprets the raw fields of `SYSTEM_POWER_STATUS` (`ACLineStatus`, `BatteryFlag`,
/// `BatteryLifePercent`, `BatteryLifeTime`). Returns `None` when the system has no battery.
#[must_use]
pub fn battery_from_power_status(ac_line: u8, flag: u8, percent: u8, life_time: u32) -> Option<BatteryInfo> {
    if flag != BATTERY_FLAG_UNKNOWN && flag & BATTERY_FLAG_NO_BATTERY != 0 {
        return None;
    }
    let percent = (percent <= 100).then_some(percent);
    let charging = flag != BATTERY_FLAG_UNKNOWN && flag & BATTERY_FLAG_CHARGING != 0;
    let state = match (ac_line, charging) {
        (_, true) => BatteryState::Charging,
        (0, false) => BatteryState::Discharging,
        (1, false) if percent.is_some_and(|p| p >= 100) => BatteryState::Full,
        (1, false) => BatteryState::PluggedIn,
        _ => BatteryState::Unknown,
    };
    if flag == BATTERY_FLAG_UNKNOWN && percent.is_none() && state == BatteryState::Unknown {
        // Nothing is known at all: treat like "no battery" rather than showing "?%".
        return None;
    }
    let seconds_left = (life_time != u32::MAX && state == BatteryState::Discharging).then_some(life_time);
    Some(BatteryInfo { percent, state, seconds_left })
}

/// Formats a remaining time as `"2h 05m"` or `"45m"`.
#[must_use]
pub fn format_time_left(seconds: u32) -> String {
    let minutes = seconds / 60;
    let (h, m) = (minutes / 60, minutes % 60);
    if h > 0 { format!("{h}h {m:02}m") } else { format!("{m}m") }
}

/// Formats an uptime as `"3d 4h 12m"`, `"4h 12m"` or `"12m"`.
#[must_use]
pub fn format_uptime(uptime: Duration) -> String {
    let minutes = uptime.as_secs() / 60;
    let (days, hours, mins) = (minutes / (24 * 60), minutes / 60 % 24, minutes % 60);
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

/// Volume of the default audio output device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VolumeInfo {
    /// Master volume in percent.
    pub percent: u8,
    /// The device is muted.
    pub muted: bool,
}

impl VolumeInfo {
    /// Converts a scalar volume (`0.0..=1.0`) into a percentage.
    #[must_use]
    pub fn from_scalar(scalar: f32, muted: bool) -> Self {
        let s = if scalar.is_finite() { scalar.clamp(0.0, 1.0) } else { 0.0 };
        // `s * 100` is in 0..=100, the cast cannot truncate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let percent = (s * 100.0).round() as u8;
        Self { percent, muted }
    }

    /// The scalar volume after changing it by `delta` percentage points, clamped to `0..=1`.
    #[must_use]
    pub fn stepped_scalar(current: f32, delta: i8) -> f32 {
        let cur = if current.is_finite() { current.clamp(0.0, 1.0) } else { 0.0 };
        // Snap to whole percents so that repeated steps do not accumulate float error.
        let percent = (cur * 100.0).round() + f32::from(delta);
        (percent / 100.0).clamp(0.0, 1.0)
    }
}

/// Playback state of a media session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaybackState {
    /// Playing.
    Playing,
    /// Paused.
    Paused,
    /// Stopped, opened, changing or closed.
    Stopped,
}

impl PlaybackState {
    /// Text for the `{status}` placeholder.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
        }
    }
}

/// The current media session (Windows "System Media Transport Controls").
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MediaInfo {
    /// Track title.
    pub title: String,
    /// Artist.
    pub artist: String,
    /// Album title.
    pub album: String,
    /// Playback state.
    pub state: PlaybackState,
}

/// The keyboard layout (input language) of the foreground window.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyboardInfo {
    /// Locale name such as `en-US`.
    pub name: String,
    /// Upper case language code such as `EN`.
    pub lang: String,
}

impl KeyboardInfo {
    /// Builds the info from a locale name (`en-US` → `EN`, `zh-Hans-CN` → `ZH`).
    #[must_use]
    pub fn from_locale_name(name: &str) -> Self {
        let lang = name.split(['-', '_']).next().unwrap_or_default().to_ascii_uppercase();
        Self { name: name.to_owned(), lang }
    }
}

/// State of the Wi-Fi adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WifiState {
    /// Connected to a network.
    Connected,
    /// Not connected (the adapter is on).
    Disconnected,
    /// The adapter or its radio is off.
    Off,
}

impl WifiState {
    /// Text for the `{state}` placeholder.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::Off => "off",
        }
    }
}

/// The Wi-Fi connection of the first wireless adapter.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WifiInfo {
    /// Connection state.
    pub state: WifiState,
    /// Network name; `None` when it is not known (Windows 11 24H2 and newer only tell it to
    /// apps with location access).
    pub ssid: Option<String>,
    /// Signal quality in percent.
    pub signal: Option<u8>,
}

/// The name of a network from the raw SSID bytes (UTF-8, else Latin-1; control characters
/// are removed). `None` for an empty SSID (hidden network).
#[must_use]
pub fn ssid_text(bytes: &[u8]) -> Option<String> {
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    };
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The Wi-Fi state from the adapter's interface state and the software and hardware switches
/// of its radios (`(software on, hardware on)` per radio). A connected interface is connected
/// whatever the radio query says; the adapter is off when no radio has both switches on.
#[must_use]
pub fn wifi_state(connected: bool, radios: &[(bool, bool)]) -> WifiState {
    if connected {
        WifiState::Connected
    } else if !radios.is_empty() && !radios.iter().any(|(sw, hw)| *sw && *hw) {
        WifiState::Off
    } else {
        WifiState::Disconnected
    }
}

/// Bluetooth state.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BluetoothInfo {
    /// The radio is on.
    pub on: bool,
    /// Number of connected devices.
    pub connected: u32,
    /// Names of the connected devices.
    pub devices: Vec<String>,
}

impl BluetoothInfo {
    /// The state from the radio switch and the names of the connected devices. A device that is
    /// connected over Bluetooth Classic and Low Energy at the same time is listed once; the
    /// names are sorted so that the order does not change between readings.
    #[must_use]
    pub fn new(on: bool, names: impl IntoIterator<Item = String>) -> Self {
        let mut devices: Vec<String> =
            names.into_iter().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect();
        devices.sort_by_key(|n| n.to_lowercase());
        devices.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let devices = if on { devices } else { Vec::new() };
        Self { on, connected: u32::try_from(devices.len()).unwrap_or(u32::MAX), devices }
    }
}

/// GPU usage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuInfo {
    /// Utilisation of the busiest engine in percent.
    pub percent: f32,
    /// Dedicated video memory in use (bytes), if known.
    pub memory: Option<u64>,
}

/// The engine of a `\GPU Engine(*)` performance counter instance such as
/// `pid_1234_luid_0x00000000_0x0000D1A5_phys_0_eng_3_engtype_3D`: the part from `luid` to the
/// engine number, which identifies the engine across processes. `None` for other names.
#[must_use]
pub fn gpu_engine(instance: &str) -> Option<&str> {
    let start = instance.find("luid_")?;
    let rest = &instance[start..];
    let end = rest.find("_engtype_").unwrap_or(rest.len());
    let engine = &rest[..end];
    engine.contains("_eng_").then_some(engine)
}

/// GPU usage the way Task Manager shows it: the utilisation of every engine is summed over the
/// processes using it, and the busiest engine is the GPU's usage (clamped to 0–100). `None`
/// without any engine instance.
#[must_use]
pub fn gpu_usage<'a>(samples: impl IntoIterator<Item = (&'a str, f64)>) -> Option<f32> {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for (instance, value) in samples {
        let Some(engine) = gpu_engine(instance) else { continue };
        let value = if value.is_finite() { value.max(0.0) } else { 0.0 };
        *engines.entry(engine).or_insert(0.0) += value;
    }
    let max = engines.values().copied().fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))))?;
    // Clamped to 0..=100; the cast cannot truncate meaningfully.
    #[allow(clippy::cast_possible_truncation)]
    Some(max.clamp(0.0, 100.0) as f32)
}

/// The language identifier (low word) of a keyboard layout handle (`HKL`).
#[must_use]
pub const fn lang_id_of_hkl(hkl: usize) -> u16 {
    (hkl & 0xFFFF) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_usage_from_deltas() {
        let a = CpuTimes { idle: 1_000, kernel: 2_000, user: 1_000 };
        // 1000 ticks passed: kernel +600 (400 of it idle), user +400 → busy = 600.
        let b = CpuTimes { idle: 1_400, kernel: 2_600, user: 1_400 };
        assert_eq!(cpu_usage(a, b), Some(60.0));
        assert_eq!(cpu_usage(a, a), None, "no time passed");
        let back = CpuTimes { idle: 0, kernel: 0, user: 0 };
        assert_eq!(cpu_usage(a, back), None, "counter reset");
        // Idle can never exceed total; a bogus sample is clamped instead of going negative.
        let odd = CpuTimes { idle: 5_000, kernel: 2_600, user: 1_400 };
        assert_eq!(cpu_usage(a, odd), Some(0.0));
        let idle = CpuTimes { idle: 2_000, kernel: 3_000, user: 1_000 };
        assert_eq!(cpu_usage(a, idle), Some(0.0));
        let busy = CpuTimes { idle: 1_000, kernel: 3_000, user: 2_000 };
        assert_eq!(cpu_usage(a, busy), Some(100.0));
    }

    #[test]
    fn counter_deltas_handle_wrap_and_reset() {
        assert_eq!(counter_delta(100, 150), 50);
        assert_eq!(counter_delta(0, 0), 0);
        // 32-bit wrap.
        assert_eq!(counter_delta(u64::from(u32::MAX) - 9, 10), 20);
        // Reset to a small value: unknown transfer, no spike.
        assert_eq!(counter_delta(5_000_000_000, 1_000), 0);
        assert_eq!(counter_delta(1_000, 10), 0);
        assert_eq!(counter_delta(u64::MAX, 0), 0);
    }

    #[test]
    fn net_rates_per_interface() {
        let mut m = NetRateMeter::new();
        let secs = Duration::from_secs(2);
        let r = |id, received, sent| InterfaceCounters { id, received, sent };
        assert_eq!(m.update(&[r(1, 1_000, 500), r(2, 0, 0)], secs), None, "first reading");
        let rates = m.update(&[r(1, 3_000, 1_500), r(2, 1_000, 1_000)], secs).unwrap();
        assert_eq!(rates, NetRates { up: 1_000.0, down: 1_500.0 });
        // Interface 2 disappears, interface 3 appears with a large history: neither causes a
        // negative or bogus rate.
        let rates = m.update(&[r(1, 5_000, 1_500), r(3, 9_000_000, 9_000_000)], secs).unwrap();
        assert_eq!(rates, NetRates { up: 0.0, down: 1_000.0 });
        // Interface 1 resets.
        let rates = m.update(&[r(1, 10, 10), r(3, 9_000_200, 9_000_000)], secs).unwrap();
        assert_eq!(rates, NetRates { up: 0.0, down: 100.0 });
        // Too short intervals are ignored and do not consume the previous reading.
        assert_eq!(m.update(&[r(1, 1_000_010, 10)], Duration::from_millis(5)), None);
        let rates = m.update(&[r(1, 2_010, 10), r(3, 9_000_200, 9_000_000)], Duration::from_secs(1)).unwrap();
        assert_eq!(rates.down, 2_000.0);
    }

    #[test]
    fn battery_states() {
        assert_eq!(battery_from_power_status(1, 128, 255, u32::MAX), None, "no battery");
        let b = battery_from_power_status(0, 1, 80, 7_500).unwrap();
        assert_eq!(b, BatteryInfo { percent: Some(80), state: BatteryState::Discharging, seconds_left: Some(7_500) });
        let b = battery_from_power_status(1, 8 | 1, 55, u32::MAX).unwrap();
        assert_eq!(b.state, BatteryState::Charging);
        assert_eq!(b.seconds_left, None);
        assert_eq!(battery_from_power_status(1, 1, 100, u32::MAX).unwrap().state, BatteryState::Full);
        assert_eq!(battery_from_power_status(1, 1, 80, u32::MAX).unwrap().state, BatteryState::PluggedIn);
        let unknown = battery_from_power_status(255, 255, 42, u32::MAX).unwrap();
        assert_eq!(unknown, BatteryInfo { percent: Some(42), state: BatteryState::Unknown, seconds_left: None });
        assert_eq!(battery_from_power_status(255, 255, 255, u32::MAX), None);
        assert_eq!(battery_from_power_status(0, 2, 255, u32::MAX).unwrap().percent, None);
        assert_eq!(BatteryState::PluggedIn.label(), "plugged in");
    }

    #[test]
    fn durations() {
        assert_eq!(format_time_left(7_500), "2h 05m");
        assert_eq!(format_time_left(59), "0m");
        assert_eq!(format_time_left(2_700), "45m");
        assert_eq!(format_uptime(Duration::from_secs(0)), "0m");
        assert_eq!(format_uptime(Duration::from_secs(12 * 60 + 59)), "12m");
        assert_eq!(format_uptime(Duration::from_secs(4 * 3600 + 12 * 60)), "4h 12m");
        assert_eq!(format_uptime(Duration::from_secs(3 * 86_400 + 4 * 3600 + 12 * 60)), "3d 4h 12m");
        assert_eq!(format_uptime(Duration::from_secs(86_400)), "1d 0h 0m");
    }

    #[test]
    fn sizes_and_percentages() {
        let m = MemoryInfo { total: 16, available: 4 };
        assert_eq!((m.used(), m.percent()), (12, 75.0));
        assert_eq!(MemoryInfo { total: 0, available: 4 }.percent(), 0.0);
        let d = DiskInfo { total: 100, free: 150 };
        assert_eq!((d.used(), d.percent()), (0, 0.0));
        assert_eq!(percent_of(5, 4), 100.0);
    }

    #[test]
    fn volume_conversion() {
        assert_eq!(VolumeInfo::from_scalar(0.333, false).percent, 33);
        assert_eq!(VolumeInfo::from_scalar(1.7, true), VolumeInfo { percent: 100, muted: true });
        assert_eq!(VolumeInfo::from_scalar(f32::NAN, false).percent, 0);
        assert!((VolumeInfo::stepped_scalar(0.5, 2) - 0.52).abs() < 1e-6);
        assert_eq!(VolumeInfo::stepped_scalar(0.99, 2), 1.0);
        assert_eq!(VolumeInfo::stepped_scalar(0.01, -2), 0.0);
        assert!((VolumeInfo::stepped_scalar(0.506, -2) - 0.49).abs() < 1e-6);
    }

    #[test]
    fn wifi_names() {
        assert_eq!(ssid_text(b"Home Net").as_deref(), Some("Home Net"));
        assert_eq!(ssid_text("Café".as_bytes()).as_deref(), Some("Café"));
        assert_eq!(ssid_text(&[0x43, 0x61, 0x66, 0xE9]).as_deref(), Some("Café"), "Latin-1");
        assert_eq!(ssid_text(b"\x07bad\n"), Some("bad".to_owned()));
        assert_eq!(ssid_text(b""), None, "hidden network");
        assert_eq!(WifiState::Off.label(), "off");
    }

    #[test]
    fn wifi_state_from_interface_and_radios() {
        assert_eq!(wifi_state(true, &[]), WifiState::Connected);
        assert_eq!(wifi_state(false, &[]), WifiState::Disconnected, "unknown radio state");
        assert_eq!(wifi_state(false, &[(true, true)]), WifiState::Disconnected);
        assert_eq!(wifi_state(false, &[(false, true), (true, false)]), WifiState::Off);
    }

    #[test]
    fn bluetooth_devices_are_listed_once() {
        let b = BluetoothInfo::new(true, ["Mouse".to_owned(), " buds ".to_owned(), "Buds".to_owned(), String::new()]);
        assert_eq!(b.devices, ["buds", "Mouse"]);
        assert_eq!(b.connected, 2);
        let off = BluetoothInfo::new(false, ["Mouse".to_owned()]);
        assert_eq!((off.on, off.connected), (false, 0));
    }

    #[test]
    fn gpu_usage_like_task_manager() {
        let samples = [
            ("pid_100_luid_0x00000000_0x0000D1A5_phys_0_eng_0_engtype_3D", 20.0),
            ("pid_200_luid_0x00000000_0x0000D1A5_phys_0_eng_0_engtype_3D", 15.5),
            ("pid_100_luid_0x00000000_0x0000D1A5_phys_0_eng_3_engtype_VideoDecode", 30.0),
            ("pid_300_luid_0x00000000_0x0000D1A5_phys_0_eng_5_engtype_Copy", f64::NAN),
            ("_Total", 99.0),
        ];
        assert_eq!(gpu_usage(samples), Some(35.5), "3D engine: 20 + 15.5");
        assert_eq!(gpu_usage([("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 250.0)]), Some(100.0));
        assert_eq!(gpu_usage([("_Total", 5.0)]), None);
        assert_eq!(gpu_usage([]), None);
        assert_eq!(
            gpu_engine("pid_7_luid_0x00000000_0x0000D1A5_phys_0_eng_12_engtype_Compute_0"),
            Some("luid_0x00000000_0x0000D1A5_phys_0_eng_12")
        );
    }

    #[test]
    fn keyboard_names() {
        assert_eq!(KeyboardInfo::from_locale_name("en-US").lang, "EN");
        assert_eq!(KeyboardInfo::from_locale_name("zh-Hans-CN").lang, "ZH");
        assert_eq!(KeyboardInfo::from_locale_name("").lang, "");
        assert_eq!(lang_id_of_hkl(0x0407_0409), 0x0409);
    }
}
