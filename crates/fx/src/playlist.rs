//! Wallpaper schedules and playlists (`[[wallpaper.schedule]]`) and the local clock (pure).
//!
//! [`pick`] decides which wallpaper the schedule shows on a monitor at a local time: the first
//! entry that applies to the monitor and whose time range contains the time wins; a playlist
//! shows its wallpapers in turn, each for `interval_minutes`. Rotation follows the local wall
//! clock (slot `n` covers minutes `n·interval .. (n+1)·interval` since 1970-01-01 00:00 local
//! time), so every monitor, every restart and every machine agree, and an interval of 60
//! switches on the full hour. [`next_change`] says when the decision can change next: the
//! service sleeps until then (or until something else changes) instead of polling.
//!
//! Times are local wall clock times ([`WallTime`]); converting one into a real duration
//! (across daylight saving changes) is the job of the [`LocalClock`].

use std::time::Duration;

use tessera_config::fx::WallpaperSchedule;

use crate::shader::Fnv1a;

/// Milliseconds per day.
const DAY_MS: u32 = 86_400_000;

/// A local wall clock time: days since 1970-01-01 and milliseconds since midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WallTime {
    /// Days since 1970-01-01 (local calendar).
    pub days: i64,
    /// Milliseconds since local midnight (`0..86_400_000`).
    pub millis: u32,
}

impl WallTime {
    /// From minutes since 1970-01-01 00:00.
    #[must_use]
    pub fn from_minutes(minutes: i64) -> Self {
        Self { days: minutes.div_euclid(1440), millis: u32::try_from(minutes.rem_euclid(1440) * 60_000).unwrap_or(0) }
    }

    /// Minutes since 1970-01-01 00:00 (rounded down).
    #[must_use]
    pub fn minutes(self) -> i64 {
        self.days * 1440 + i64::from(self.millis / 60_000)
    }

    /// Milliseconds from `self` to `later` on the wall clock (0 if `later` is not later).
    #[must_use]
    pub fn until(self, later: Self) -> Duration {
        let ms = (later.days - self.days) * i64::from(DAY_MS) + i64::from(later.millis) - i64::from(self.millis);
        Duration::from_millis(u64::try_from(ms).unwrap_or(0))
    }
}

/// The local date and time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    /// Year.
    pub year: i32,
    /// Month, 1–12.
    pub month: u32,
    /// Day of the month, 1–31.
    pub day: u32,
    /// Day of the week, 0 = Monday … 6 = Sunday.
    pub weekday: u32,
    /// The wall clock time.
    pub wall: WallTime,
}

impl LocalTime {
    /// The local time of a civil date (`None` for an invalid date or `millis` beyond a day).
    #[must_use]
    pub fn from_civil(year: i32, month: u32, day: u32, millis: u32) -> Option<Self> {
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) || millis >= DAY_MS {
            return None;
        }
        let days = days_from_civil(year, month, day);
        // 1970-01-01 was a Thursday (weekday 3 when Monday is 0).
        let weekday = u32::try_from((days + 3).rem_euclid(7)).unwrap_or(0);
        Some(Self { year, month, day, weekday, wall: WallTime { days, millis } })
    }

    /// Seconds since local midnight (the `local_time` shader input).
    #[must_use]
    pub fn seconds(&self) -> f32 {
        self.wall.millis as f32 / 1000.0
    }

    /// The `date` shader input: year, month, day, weekday.
    #[must_use]
    pub fn date(&self) -> [u32; 4] {
        [u32::try_from(self.year).unwrap_or(0), self.month, self.day, self.weekday]
    }
}

const fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

const fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian; H. Hinnant's algorithm).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The local clock: the current local time, and the real time until a wall clock time.
pub trait LocalClock: Send {
    /// The current local time.
    fn now(&self) -> LocalTime;
    /// How long until the wall clock shows `at` (zero if it already passed). Implementations
    /// account for daylight saving changes.
    fn until(&self, at: WallTime) -> Duration;
}

/// The system clock and time zone.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl LocalClock for SystemClock {
    fn now(&self) -> LocalTime {
        use chrono::{Datelike, Timelike};
        let now = chrono::Local::now();
        let millis = now.num_seconds_from_midnight() * 1000 + (now.nanosecond() / 1_000_000).min(999);
        LocalTime::from_civil(now.year(), now.month(), now.day(), millis.min(DAY_MS - 1)).unwrap_or(LocalTime {
            year: 1970,
            month: 1,
            day: 1,
            weekday: 3,
            wall: WallTime { days: 0, millis: 0 },
        })
    }

    fn until(&self, at: WallTime) -> Duration {
        use chrono::TimeZone;
        let Some(date) = chrono::NaiveDate::from_ymd_opt(1970, 1, 1)
            .and_then(|epoch| epoch.checked_add_signed(chrono::TimeDelta::days(at.days)))
        else {
            return Duration::ZERO;
        };
        let Some(naive) =
            date.and_hms_milli_opt(0, 0, 0, 0).map(|d| d + chrono::TimeDelta::milliseconds(at.millis.into()))
        else {
            return Duration::ZERO;
        };
        // A wall time skipped by a daylight saving change happens when the clock jumps past it.
        let target = (0..4)
            .find_map(|hours| chrono::Local.from_local_datetime(&(naive + chrono::TimeDelta::hours(hours))).earliest());
        target.map_or(Duration::ZERO, |t| (t - chrono::Local::now()).to_std().unwrap_or(Duration::ZERO))
    }
}

/// Whether minute `t` of the day lies in `from..to` (wrapping at midnight when `to < from`).
fn in_range(t: u32, from: u32, to: u32) -> bool {
    if from <= to { from <= t && t < to } else { t >= from || t < to }
}

/// The wallpaper `entry` shows at `now` (`None`: it does not apply then, or is incomplete).
fn entry_choice(entry: &WallpaperSchedule, now: WallTime) -> Option<&str> {
    if let (Some(from), Some(to)) = (entry.from, entry.to) {
        let t = now.millis / 60_000;
        if !in_range(t, u32::from(from.minutes()), u32::from(to.minutes())) {
            return None;
        }
    }
    if let Some(name) = &entry.wallpaper {
        return Some(name.as_str());
    }
    let n = entry.playlist.len();
    let interval = entry.interval_minutes.filter(|m| *m > 0).map_or(i64::MAX, i64::from);
    let slot = now.minutes().div_euclid(interval);
    let index = if entry.shuffle && n > 1 {
        shuffled(entry, slot.div_euclid(n as i64))[usize::try_from(slot.rem_euclid(n as i64)).unwrap_or(0)]
    } else {
        usize::try_from(slot.rem_euclid(n.max(1) as i64)).unwrap_or(0)
    };
    entry.playlist.get(index).map(String::as_str)
}

/// The order of a shuffled playlist in round `round`: a permutation that depends only on the
/// round and the playlist, and that does not show the last wallpaper of the previous round first.
fn shuffled(entry: &WallpaperSchedule, round: i64) -> Vec<usize> {
    let order = |round: i64| {
        let mut seed = Fnv1a::default();
        seed.field(&round.to_le_bytes());
        for name in &entry.playlist {
            seed.field(name.as_bytes());
        }
        let mut state = seed.finish();
        let mut next = || {
            // splitmix64
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        let mut order: Vec<usize> = (0..entry.playlist.len()).collect();
        for i in (1..order.len()).rev() {
            let j = usize::try_from(next() % (i as u64 + 1)).unwrap_or(0);
            order.swap(i, j);
        }
        order
    };
    let mut current = order(round);
    let previous = order(round - 1);
    if current.len() > 1 && current.first() == previous.last() {
        current.swap(0, 1);
    }
    current
}

/// Which schedule entry applies to `monitor` at `now`, and the wallpaper it shows.
#[must_use]
pub fn pick(schedule: &[WallpaperSchedule], monitor: usize, now: WallTime) -> Option<(usize, &str)> {
    schedule
        .iter()
        .enumerate()
        .filter(|(_, e)| e.monitor.is_none_or(|m| m == monitor))
        .find_map(|(i, e)| entry_choice(e, now).map(|name| (i, name)))
}

/// The next wall clock time after `now` at which [`pick`] can return something else for one of
/// `monitors` (the monitors that follow the schedule): the start or end of a time range of an
/// entry for one of them, or the next step of a playlist that one of them shows. `None` when
/// the schedule never changes by itself.
#[must_use]
pub fn next_change(schedule: &[WallpaperSchedule], monitors: &[usize], now: WallTime) -> Option<WallTime> {
    let minute = now.minutes();
    let mut next: Option<i64> = None;
    let mut consider = |m: i64| {
        if m > minute {
            next = Some(next.map_or(m, |n| n.min(m)));
        }
    };
    let today = now.days * 1440;
    let relevant = |e: &WallpaperSchedule| e.monitor.is_none_or(|m| monitors.contains(&m)) && !monitors.is_empty();
    for e in schedule.iter().filter(|e| relevant(e)) {
        if let (Some(from), Some(to)) = (e.from, e.to) {
            for boundary in [i64::from(from.minutes()), i64::from(to.minutes())] {
                let boundary = boundary % 1440;
                consider(today + boundary);
                consider(today + 1440 + boundary);
            }
        }
    }
    for (index, e) in schedule.iter().enumerate() {
        let shown = monitors.iter().any(|&m| pick(schedule, m, now).is_some_and(|(i, _)| i == index));
        if let Some(interval) = e.interval_minutes.filter(|m| *m > 0 && e.playlist.len() > 1 && shown) {
            let interval = i64::from(interval);
            consider((minute.div_euclid(interval) + 1) * interval);
        }
    }
    next.map(WallTime::from_minutes)
}

#[cfg(test)]
mod tests {
    use tessera_config::fx::TimeOfDay;

    use super::*;

    fn at(days: i64, h: u32, m: u32) -> WallTime {
        WallTime { days, millis: (h * 60 + m) * 60_000 }
    }

    fn entry(monitor: Option<usize>, range: Option<(&str, &str)>, wallpaper: &str) -> WallpaperSchedule {
        WallpaperSchedule {
            monitor,
            from: range.map(|r| r.0.parse::<TimeOfDay>().unwrap()),
            to: range.map(|r| r.1.parse::<TimeOfDay>().unwrap()),
            wallpaper: Some(wallpaper.into()),
            ..WallpaperSchedule::default()
        }
    }

    fn playlist(names: &[&str], interval: u32, shuffle: bool) -> WallpaperSchedule {
        WallpaperSchedule {
            playlist: names.iter().map(|n| (*n).to_owned()).collect(),
            interval_minutes: Some(interval),
            shuffle,
            ..WallpaperSchedule::default()
        }
    }

    #[test]
    fn civil_dates() {
        let t = LocalTime::from_civil(1970, 1, 1, 0).unwrap();
        assert_eq!((t.wall.days, t.weekday), (0, 3), "a Thursday");
        let t = LocalTime::from_civil(2026, 10, 14, 13 * 3_600_000 + 500).unwrap();
        assert_eq!(t.weekday, 2, "2026-10-14 is a Wednesday");
        assert_eq!(t.date(), [2026, 10, 14, 2]);
        assert!((t.seconds() - 46_800.5).abs() < 0.01);
        assert_eq!(LocalTime::from_civil(2000, 3, 1, 0).unwrap().wall.days, 11_017);
        assert_eq!(LocalTime::from_civil(2024, 2, 29, 0).unwrap().weekday, 3);
        assert_eq!(LocalTime::from_civil(1969, 12, 31, 0).unwrap().wall.days, -1);
        for (y, m, d) in [(2023, 2, 29), (2024, 13, 1), (2024, 4, 31), (2024, 1, 0)] {
            assert!(LocalTime::from_civil(y, m, d, 0).is_none(), "{y}-{m}-{d}");
        }
        assert!(LocalTime::from_civil(2024, 1, 1, DAY_MS).is_none());
        let w = WallTime::from_minutes(-1);
        assert_eq!((w.days, w.millis), (-1, 1439 * 60_000));
        assert_eq!(at(1, 0, 0).until(at(1, 1, 30)), Duration::from_secs(5400));
        assert_eq!(at(1, 1, 0).until(at(1, 0, 0)), Duration::ZERO);
    }

    #[test]
    fn the_first_matching_entry_wins() {
        let schedule = vec![
            entry(Some(1), Some(("07:00", "19:00")), "day-1"),
            entry(None, Some(("22:00", "06:00")), "night"),
            entry(Some(1), None, "always-1"),
        ];
        assert_eq!(pick(&schedule, 1, at(0, 7, 0)), Some((0, "day-1")));
        assert_eq!(pick(&schedule, 1, at(0, 18, 59)), Some((0, "day-1")));
        assert_eq!(pick(&schedule, 1, at(0, 19, 0)), Some((2, "always-1")), "to is exclusive");
        assert_eq!(pick(&schedule, 1, at(0, 23, 0)), Some((1, "night")));
        assert_eq!(pick(&schedule, 0, at(0, 2, 0)), Some((1, "night")), "across midnight");
        assert_eq!(pick(&schedule, 0, at(0, 6, 0)), None, "no entry: the monitor's own assignment applies");
        assert_eq!(pick(&schedule, 0, at(0, 12, 0)), None);
        let all_day_end = vec![entry(None, Some(("18:00", "24:00")), "evening")];
        assert_eq!(pick(&all_day_end, 0, at(0, 23, 59)), Some((0, "evening")));
        assert_eq!(pick(&all_day_end, 0, at(1, 0, 0)), None);
    }

    #[test]
    fn playlists_rotate_on_the_wall_clock() {
        let schedule = vec![playlist(&["a", "b", "c"], 60, false)];
        // Hour 0 of day 0 is slot 0; every hour is the next slot.
        assert_eq!(pick(&schedule, 0, at(0, 0, 0)), Some((0, "a")));
        assert_eq!(pick(&schedule, 0, at(0, 0, 59)), Some((0, "a")));
        assert_eq!(pick(&schedule, 0, at(0, 1, 0)), Some((0, "b")));
        assert_eq!(pick(&schedule, 0, at(0, 2, 30)), Some((0, "c")));
        assert_eq!(pick(&schedule, 0, at(0, 3, 0)), Some((0, "a")));
        // Every monitor shows the same wallpaper at the same time.
        assert_eq!(pick(&schedule, 0, at(5, 7, 0)), pick(&schedule, 3, at(5, 7, 0)));
        // A single wallpaper never rotates.
        let one = vec![playlist(&["only"], 10, true)];
        assert_eq!(pick(&one, 0, at(9, 9, 9)), Some((0, "only")));
    }

    #[test]
    fn shuffled_playlists_show_every_wallpaper_once_per_round() {
        let names = ["a", "b", "c", "d", "e"];
        let schedule = vec![playlist(&names, 10, true)];
        let mut previous_last = None;
        let mut orders = Vec::new();
        for round in 0..20i64 {
            let shown: Vec<&str> = (0..5)
                .map(|slot| pick(&schedule, 0, WallTime::from_minutes((round * 5 + slot) * 10)).unwrap().1)
                .collect();
            let mut sorted = shown.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, names, "round {round}: {shown:?}");
            assert_ne!(Some(shown[0]), previous_last, "no wallpaper twice in a row across rounds");
            previous_last = Some(shown[4]);
            orders.push(shown);
        }
        orders.dedup();
        assert!(orders.len() > 10, "the order changes between rounds");
    }

    #[test]
    fn next_change_is_the_nearest_boundary_or_playlist_step() {
        let schedule = vec![entry(None, Some(("07:00", "19:00")), "day"), playlist(&["a", "b"], 45, false)];
        // At 06:00 the playlist is shown (until 07:00); its next step is 06:30 (slot of 45 minutes
        // since midnight of day 0: 360 / 45 = 8 -> 405 = 06:45).
        assert_eq!(next_change(&schedule, &[0], at(0, 6, 0)), Some(at(0, 6, 45)));
        // During the day the playlist is not shown: the next change is the end of the range.
        assert_eq!(next_change(&schedule, &[0], at(0, 12, 0)), Some(at(0, 19, 0)));
        // After the last boundary of the day: tomorrow's start, or the playlist step.
        assert_eq!(next_change(&schedule[..1], &[0], at(0, 20, 0)), Some(at(1, 7, 0)));
        // A fixed wallpaper without times never changes by itself.
        assert_eq!(next_change(&[entry(None, None, "x")], &[0, 1], at(3, 3, 3)), None);
        // A playlist shadowed for every monitor does not wake the service.
        let shadowed = vec![entry(None, None, "x"), playlist(&["a", "b"], 1, false)];
        assert_eq!(next_change(&shadowed, &[0], at(0, 0, 0)), None);
        // Neither do entries for monitors that do not follow the schedule (or do not exist).
        assert_eq!(next_change(&schedule, &[], at(0, 6, 0)), None);
        let other = vec![entry(Some(3), Some(("07:00", "19:00")), "x")];
        assert_eq!(next_change(&other, &[0, 1], at(0, 6, 0)), None);
        assert_eq!(next_change(&other, &[3], at(0, 6, 0)), Some(at(0, 7, 0)));
        // Mid-minute times round down: the change at 19:00 is still ahead at 18:59:30.
        let late = WallTime { days: 0, millis: (18 * 60 + 59) * 60_000 + 30_000 };
        assert_eq!(next_change(&schedule[..1], &[0], late), Some(at(0, 19, 0)));
        assert_eq!(late.until(at(0, 19, 0)), Duration::from_secs(30));
    }

    #[test]
    fn the_system_clock_is_plausible() {
        let clock = SystemClock;
        let now = clock.now();
        assert!(now.year >= 2024 && (1..=12).contains(&now.month) && now.weekday < 7, "{now:?}");
        let in_two_minutes = WallTime::from_minutes(now.wall.minutes() + 2);
        let wait = clock.until(in_two_minutes);
        assert!(wait <= Duration::from_secs(120) && wait >= Duration::from_secs(55), "{wait:?}");
        assert_eq!(clock.until(WallTime::from_minutes(now.wall.minutes() - 10)), Duration::ZERO);
    }
}
