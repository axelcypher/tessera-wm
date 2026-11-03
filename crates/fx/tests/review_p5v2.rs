//! Regression tests of the phase 5 review, attempt 2 (`docs/reviews/phase-5-attempt-2.md`),
//! against the public API of `tessera-fx`.
//!
//! * P5v2-N1: a shuffled playlist of two wallpapers never shows one twice in a row.
//! * P5v2-N2: schedule changes at daylight saving changes are on time. The `review2_spring_*`
//!   and `review2_fall_back_*` tests use the system clock and time zone: they need
//!   `TZ=Europe/Berlin` and skip themselves otherwise; the fall-back ones also need a wall clock
//!   inside the repeated hour of 2026-10-25 (the review shifted `CLOCK_REALTIME` with an
//!   `LD_PRELOAD` shim). The same arithmetic is tested with fixed time zones and clocks in
//!   `playlist::tests::wall_times_convert_across_daylight_saving_changes`.
//! * P5v2-M1 and P5v2-N7: the review documented the old behaviour of the GPU guard (driver
//!   updates locked GPU work out for good, a hang right after start-up quarantined every new
//!   program); these tests now check the fixed behaviour.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{Offset, TimeZone};
use tessera_config::fx::WallpaperSchedule;
use tessera_core::{MonitorInfo, Rect};
use tessera_fx::gpu_guard::{GpuGuard, HISTORY, LOCKOUT_MIN, LossCause, MAX_LOSSES, ProgramRun, RECENT_START};
use tessera_fx::package::{Origin, SearchDir};
use tessera_fx::playlist::{self, LocalClock, LocalTime, SystemClock, WallTime};
use tessera_fx::schedule::{MAX_DELTA, ShaderClock};
use tessera_fx::service::{Input, SearchFn, Service};

fn shuffled(names: &[&str], interval: u32) -> Vec<WallpaperSchedule> {
    vec![WallpaperSchedule {
        playlist: names.iter().map(|n| (*n).to_owned()).collect(),
        interval_minutes: Some(interval),
        shuffle: true,
        ..WallpaperSchedule::default()
    }]
}

/// Slots (from 0) at which a shuffled playlist shows the same wallpaper as in the slot before.
fn repeats(schedule: &[WallpaperSchedule], interval: i64, slots: i64) -> Vec<i64> {
    let mut out = Vec::new();
    let mut previous: Option<String> = None;
    for slot in 0..slots {
        let name = playlist::pick(schedule, 0, WallTime::from_minutes(slot * interval)).unwrap().1.to_owned();
        if previous.as_deref() == Some(name.as_str()) {
            out.push(slot);
        }
        previous = Some(name);
    }
    out
}

/// docs/wallpapers.md, `shuffle`: "never the same wallpaper twice in a row at the boundary
/// between rounds" — also with two wallpapers (which simply alternate).
#[test]
fn review2_two_entry_shuffle_never_repeats_across_rounds() {
    let r = repeats(&shuffled(&["a", "b"], 10), 10, 400);
    assert!(r.is_empty(), "{} repeats in 400 slots, first at slots {:?}", r.len(), &r[..r.len().min(8)]);
}

/// Control: with three or more wallpapers the guarantee holds.
#[test]
fn review2_three_entry_shuffle_never_repeats() {
    assert!(repeats(&shuffled(&["a", "b", "c"], 10), 10, 600).is_empty());
    assert!(repeats(&shuffled(&["a", "b", "c", "d", "e", "f", "g"], 7), 7, 700).is_empty());
}

/// Ranges across midnight: the boundaries of today and tomorrow are found, also from inside the
/// range after midnight, and the playlist inside the range rotates on the wall clock.
#[test]
fn review2_ranges_across_midnight_and_playlists_inside_them() {
    let night = WallpaperSchedule {
        from: Some("22:00".parse().unwrap()),
        to: Some("06:00".parse().unwrap()),
        playlist: vec!["a".into(), "b".into(), "c".into()],
        interval_minutes: Some(45),
        ..WallpaperSchedule::default()
    };
    let s = vec![night];
    let at = |d: i64, h: i64, m: i64| WallTime::from_minutes(d * 1440 + h * 60 + m);
    assert!(playlist::pick(&s, 0, at(3, 21, 59)).is_none());
    assert!(playlist::pick(&s, 0, at(3, 22, 0)).is_some());
    assert!(playlist::pick(&s, 0, at(4, 5, 59)).is_some());
    assert!(playlist::pick(&s, 0, at(4, 6, 0)).is_none());
    // 23:59 -> next step at 00:00 (1440 is a multiple of 45), then 00:45 ...
    assert_eq!(playlist::next_change(&s, &[0], at(3, 23, 59)), Some(at(4, 0, 0)));
    assert_eq!(playlist::next_change(&s, &[0], at(4, 5, 40)), Some(at(4, 6, 0)), "end of the range");
    assert_eq!(playlist::next_change(&s, &[0], at(4, 12, 0)), Some(at(4, 22, 0)), "start of tonight's range");
    // "24:00" as the end of a range.
    let evening = vec![WallpaperSchedule {
        from: Some("18:00".parse().unwrap()),
        to: Some("24:00".parse().unwrap()),
        wallpaper: Some("e".into()),
        ..WallpaperSchedule::default()
    }];
    assert_eq!(playlist::next_change(&evening, &[0], at(1, 20, 0)), Some(at(2, 0, 0)));
}

fn berlin() -> bool {
    std::env::var("TZ").is_ok_and(|tz| tz == "Europe/Berlin")
}

fn days_of(y: i32, m: u32, d: u32) -> i64 {
    LocalTime::from_civil(y, m, d, 0).unwrap().wall.days
}

/// 2027-03-28 02:30 does not exist in Europe/Berlin (02:00 CET -> 03:00 CEST): the change is
/// due when the clock jumps, at 03:00 CEST = 01:00 UTC.
#[test]
fn review2_spring_forward_change_happens_when_the_clock_jumps() {
    if !berlin() {
        eprintln!("skipped: run with TZ=Europe/Berlin");
        return;
    }
    let skipped = WallTime { days: days_of(2027, 3, 28), millis: (2 * 60 + 30) * 60_000 };
    let jump = chrono::Utc.with_ymd_and_hms(2027, 3, 28, 1, 0, 0).unwrap();
    let expected = (jump - chrono::Utc::now()).to_std().unwrap();
    let actual = SystemClock.until(skipped);
    let diff = actual.as_secs_f64() - expected.as_secs_f64();
    assert!(diff.abs() < 5.0, "waits {diff:.0} s longer than until the jump at 03:00 CEST");
}

/// The autumn change (2026-10-25 in Europe/Berlin: 02:00–03:00 local time occurs twice, first
/// in CEST = 00:00–01:00 UTC, then in CET = 01:00–02:00 UTC). A change at the wall time 02:30
/// is due at the *next* 02:30 after now.
fn fall_back_window(first_pass: bool) -> Option<chrono::DateTime<chrono::Utc>> {
    let now = chrono::Utc::now();
    let hour = u32::from(!first_pass);
    let window = chrono::Utc.with_ymd_and_hms(2026, 10, 25, hour, 0, 0).unwrap()
        ..chrono::Utc.with_ymd_and_hms(2026, 10, 25, hour, 25, 0).unwrap();
    if !berlin() || !window.contains(&now) {
        eprintln!(
            "skipped: needs TZ=Europe/Berlin and a wall clock in 2026-10-25 0{hour}:00-0{hour}:25 UTC (see the file header)"
        );
        return None;
    }
    let offset = chrono::Local.from_utc_datetime(&now.naive_utc()).offset().fix().local_minus_utc();
    assert_eq!(offset, if first_pass { 7200 } else { 3600 });
    Some(now)
}

fn fall_back_wait(first_pass: bool) -> Option<(Duration, Duration)> {
    let now = fall_back_window(first_pass)?;
    let target = WallTime { days: days_of(2026, 10, 25), millis: (2 * 60 + 30) * 60_000 };
    let due = chrono::Utc.with_ymd_and_hms(2026, 10, 25, u32::from(!first_pass), 30, 0).unwrap();
    Some(((due - now).to_std().unwrap(), SystemClock.until(target)))
}

/// First pass (now 02:10 CEST = 00:10 UTC): the change at 02:30 is 20 minutes away.
#[test]
fn review2_fall_back_first_pass_change_is_on_time() {
    let Some((expected, actual)) = fall_back_wait(true) else { return };
    let diff = actual.as_secs_f64() - expected.as_secs_f64();
    assert!(diff.abs() < 5.0, "until(02:30) = {actual:?}, but the next 02:30 is {expected:?} away");
}

/// Second pass (now 02:10 CET = 01:10 UTC): the change at 02:30 is 20 minutes away.
#[test]
fn review2_fall_back_second_pass_change_is_on_time() {
    let Some((expected, actual)) = fall_back_wait(false) else { return };
    let diff = actual.as_secs_f64() - expected.as_secs_f64();
    assert!(diff.abs() < 5.0, "until(02:30) = {actual:?}, but the next 02:30 is {expected:?} away");
}

fn monitor() -> MonitorInfo {
    MonitorInfo {
        id: "M".into(),
        name: "M".into(),
        serial: String::new(),
        rect: Rect::new(0, 0, 1920, 1080),
        work_area: Rect::new(0, 0, 1920, 1040),
        dpi: 96,
        primary: true,
    }
}

/// The consequence for the service in the first pass: with a 30-minute playlist the controller
/// wakes up for the 02:30 step, 20 minutes away.
#[test]
fn review2_fall_back_schedule_wakes_for_the_next_step() {
    let Some(now) = fall_back_window(true) else { return };
    let due = (chrono::Utc.with_ymd_and_hms(2026, 10, 25, 0, 30, 0).unwrap() - now).to_std().unwrap();
    let config = tessera_config::parse_str(
        "[wallpaper]\nenabled = true\n[[wallpaper.schedule]]\nplaylist = [\"plasma\", \"waves\"]\ninterval_minutes = 30\n",
        "test",
    )
    .unwrap();
    let search: SearchFn = std::sync::Arc::new(|kind, _| {
        vec![SearchDir { path: PathBuf::from("/nonexistent/review").join(kind.dir_name()), origin: Origin::User }]
    });
    let mut service = Service::new(&config, PathBuf::from("tessera.toml"), None, search);
    let _ = service.start();
    let _ = service.handle(Input::Monitors(vec![monitor()]), Instant::now());
    let _ = service.handle(Input::Tick, Instant::now());
    let wake = service.next_wake().unwrap();
    assert!(
        wake < due + Duration::from_secs(5),
        "the controller wakes after {wake:?}; the playlist step at 02:30 CEST is {due:?} away"
    );
}

/// P5-M1 at the lowest allowed rate: at 1 fps the shader time still follows real time.
#[test]
fn review2_one_fps_keeps_real_time() {
    let mut clock = ShaderClock::default();
    clock.set_interval(Duration::from_secs(1));
    let t0 = Instant::now();
    let mut time = 0.0;
    for i in 0..=10u64 {
        time = clock.tick(t0 + Duration::from_secs(i)).time;
    }
    assert!((time - 10.0).abs() < 1e-3, "time after 10 s at 1 fps: {time}");
    // A real stall (10 s at 30 fps) still counts as at most max(MAX_DELTA, 2 intervals).
    let mut clock = ShaderClock::default();
    clock.set_interval(Duration::from_millis(33));
    clock.tick(t0);
    let tick = clock.tick(t0 + Duration::from_secs(10));
    assert!(tick.delta <= MAX_DELTA.as_secs_f32() + 1e-6, "{tick:?}");
}

/// P5v2-M1: device losses that Windows attributes to a driver update or a removed adapter
/// (`DXGI_ERROR_DEVICE_REMOVED`, not caused by Tessera) blame nobody and do not stop GPU work;
/// a lockout from losses that may be ours ends by itself.
#[test]
fn review2_driver_removals_do_not_lock_out_gpu_work() {
    let t0 = Instant::now();
    let mut guard = GpuGuard::default();
    let aurora = ProgramRun { hash: 1, probing: false, since: Some(t0), builtin: true };
    for i in 0..MAX_LOSSES as u64 * 3 {
        let v = guard.device_lost(t0 + Duration::from_secs(30 * i), LossCause::Removed, &[aurora]);
        assert!(v.quarantine.is_empty(), "a removed device blames no program");
        assert!(v.disable.is_none(), "driver updates within {HISTORY:?} do not stop GPU work");
    }
    assert!(guard.disabled().is_none());
    // Hangs do, but only for a while.
    let hung = t0 + Duration::from_secs(400);
    let mut disabled = None;
    for i in 0..MAX_LOSSES as u64 {
        disabled = guard.device_lost(hung + Duration::from_secs(i), LossCause::Hung, &[]).disable.or(disabled);
    }
    assert!(disabled.is_some());
    let end = hung + Duration::from_secs(MAX_LOSSES as u64 - 1) + LOCKOUT_MIN;
    assert!(!guard.expire(end - Duration::from_secs(1)));
    assert!(guard.expire(end), "the lockout ends by itself");
    assert!(guard.disabled().is_none());
}

/// P5v2-N7: a hang right after start-up no longer quarantines every program that started
/// within 15 s: both become suspects, start again one at a time, and the effect that runs
/// cleanly next to the hanging wallpaper is cleared.
#[test]
fn review2_a_hang_after_start_up_suspects_both_and_clears_the_innocent_one() {
    let t0 = Instant::now();
    let mut guard = GpuGuard::default();
    let run = |hash, since| ProgramRun { hash, probing: false, since, builtin: false };
    let v = guard.device_lost(
        t0 + Duration::from_secs(8),
        LossCause::Hung,
        &[run(10, Some(t0)), run(20, Some(t0 + Duration::from_secs(1)))],
    );
    assert!(v.quarantine.is_empty(), "{v:?}");
    let mut suspects = v.suspects.clone();
    suspects.sort_unstable();
    assert_eq!(suspects, [10, 20]);
    // The effect gets its turn first; the wallpaper waits.
    let back = t0 + Duration::from_secs(10);
    assert!(guard.admit(20) && !guard.admit(10));
    assert_eq!(guard.check_trial(back + RECENT_START, &[run(20, Some(back))]), Some(20));
    // The wallpaper hangs again on its own: now it alone is quarantined.
    assert!(guard.admit(10));
    let started = back + RECENT_START;
    let v = guard.device_lost(
        started + Duration::from_secs(2),
        LossCause::Hung,
        &[run(20, Some(back)), run(10, Some(started))],
    );
    assert_eq!(v.quarantine.iter().map(|q| q.0).collect::<Vec<_>>(), [10]);
    assert!(guard.quarantined(20).is_none());
}
