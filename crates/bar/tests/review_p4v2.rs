//! Review phase 4 (attempt 2): the reviewer's tests for tessera-bar, kept as regression tests
//! (V2-N2, V2-N3, V2-N4, V2-N9, V2-N17, V2-N19) together with the fuzz and property tests of the
//! review. The tests that modelled the code of the Windows layer now run the code it uses.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::cast_precision_loss)]
#![allow(clippy::needless_update)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

use chrono::{Datelike, FixedOffset, NaiveDate, TimeZone};
use tessera_bar::format::{ClockFormat, Span, Template, Value, truncate_spans};
use tessera_bar::layout::{LayoutItem, LayoutParams, arrange, hit_test};
use tessera_bar::monitors;
use tessera_bar::popup::{month_weeks, place};
use tessera_bar::schedule::Scheduler;
use tessera_bar::sources::{PollJob, PollKind};
use tessera_bar::weather::{FetchPolicy, MIN_REFETCH, WeatherPlace, WeatherQuery};
use tessera_bar::widget::Section;
use tessera_config::bar::WeekStart;
use tessera_core::snapshot::MonitorSnapshot;
use tessera_core::{Rect, StateSnapshot};

// ---------------------------------------------------------------------------------------------
// Allocation counter (for the per-event cost of the reconcile path)
// ---------------------------------------------------------------------------------------------

struct Counting;

thread_local! {
    /// Allocations of the current thread (the tests run in parallel).
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards to the system allocator and only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // Const-initialised, so counting never allocates; ignored while the thread ends.
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: forwarded unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }

    fn float(&mut self, max: f32) -> f32 {
        self.below(10_000) as f32 / 10_000.0 * max
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len() as u32) as usize]
    }
}

// ---------------------------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------------------------

/// The invariants of `arrange` with what the existing property test leaves out: widget margins
/// (`lead`/`trail`) and widgets with several cells (workspace buttons).
#[test]
fn layout_invariants_with_margins_and_multi_cell_widgets() {
    let mut rng = Lcg(0xB00);
    for case in 0..10_000 {
        let params = LayoutParams {
            width: if rng.below(25) == 0 { 0.0 } else { 40.0 + rng.float(2_500.0) },
            padding: rng.float(20.0),
            spacing: rng.float(12.0),
        };
        let mut items = Vec::new();
        for w in 0..rng.below(9) as usize {
            let section = match rng.below(3) {
                0 => Section::Left,
                1 => Section::Center,
                _ => Section::Right,
            };
            let cells = if rng.below(4) == 0 { 1 + rng.below(6) as usize } else { 1 };
            let margin = if rng.below(2) == 0 { rng.float(10.0).round() } else { 0.0 };
            for c in 0..cells {
                let natural = (rng.float(300.0) + 1.0).ceil();
                let shrinkable = cells == 1 && rng.below(3) == 0;
                let min = if shrinkable { rng.float(natural).floor() } else { natural };
                items.push(LayoutItem {
                    widget: w,
                    cell: c,
                    section,
                    natural,
                    min,
                    shrinkable,
                    lead: if c == 0 { margin } else { 0.0 },
                    trail: if c + 1 == cells { margin } else { 0.0 },
                });
            }
        }
        let boxes = arrange(&items, &params);
        let ctx = format!("case {case}: {params:?}\n{items:?}\n-> {boxes:?}");
        let padding = params.padding.min(params.width / 2.0);
        let avail = params.width - 2.0 * padding;
        let eps = 0.51;
        let item_of = |b: &tessera_bar::layout::CellBox| {
            items.iter().find(|i| i.widget == b.widget && i.cell == b.cell).copied().unwrap()
        };
        let mut used = 0.0f32;
        for b in &boxes {
            let i = item_of(b);
            assert!(b.width <= i.natural + 1e-3 && b.width + 1e-3 >= i.min.min(i.natural), "width: {ctx}");
            assert!(b.x - i.lead + eps >= padding, "margin outside the bar (left): {ctx}");
            assert!(b.right() + i.trail <= params.width - padding + eps, "margin outside the bar (right): {ctx}");
            used += i.lead + b.width + i.trail;
        }
        used += boxes.len().saturating_sub(1) as f32 * params.spacing;
        assert!(used <= avail + 1.5 + params.spacing, "too wide ({used} > {avail}): {ctx}");
        let mut sorted = boxes.clone();
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
        for pair in sorted.windows(2) {
            let (a, b) = (item_of(&pair[0]), item_of(&pair[1]));
            assert!(pair[0].right() + a.trail <= pair[1].x - b.lead + eps, "margins overlap: {ctx}");
        }
        if boxes.iter().any(|b| b.truncated) {
            assert!(avail - used < 1.0 + 1e-3, "{} DIPs unused while a cell is truncated: {ctx}", avail - used);
        }
        for b in boxes.iter().filter(|b| b.width >= 1.0) {
            assert_eq!(hit_test(&boxes, b.x + b.width / 2.0).map(|h| (h.widget, h.cell)), Some((b.widget, b.cell)));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Format strings
// ---------------------------------------------------------------------------------------------

/// Random format strings parse, render and never panic; the result has no outer whitespace and
/// no empty spans.
#[test]
fn template_parse_and_render_survive_random_input() {
    let alphabet = [
        "{",
        "}",
        "{{",
        "}}",
        ":",
        ".",
        "1",
        "2",
        "99",
        "GB",
        "KiB",
        "k",
        "x",
        "icon",
        "percent",
        "used",
        "rate",
        "name",
        "-",
        "_",
        " ",
        "\t",
        "é",
        "\u{1F468}\u{200D}\u{1F469}",
        "\u{0301}",
        "%",
        "\u{202E}",
    ];
    let mut rng = Lcg(1);
    for _ in 0..20_000 {
        let len = rng.below(24) as usize;
        let src: String = (0..len).map(|_| rng.pick(&alphabet)).collect();
        let t = Template::parse(&src);
        let spans = t.render("\u{E700}", |name| match name {
            "percent" => Some(Value::Number(f64::from(rng.below(1000)) / 7.0)),
            "used" => Some(Value::Bytes(u64::from(rng.next()) << rng.below(30))),
            "rate" => Some(Value::Rate(if rng.below(5) == 0 { f64::NAN } else { f64::from(rng.next()) })),
            "name" => Some(Value::text("  x  ")),
            _ => None,
        });
        assert!(spans.iter().all(|s| !s.text.is_empty()), "{src:?} -> {spans:?}");
        if let Some(first) = spans.first().filter(|s| !s.icon) {
            assert_eq!(first.text.trim_start(), first.text, "{src:?}");
        }
        if let Some(last) = spans.last().filter(|s| !s.icon) {
            assert_eq!(last.text.trim_end(), last.text, "{src:?}");
        }
    }
}

/// Random strftime formats: validation never panics and a validated format never panics when it
/// is rendered (chrono's lazy formatter panics on invalid items).
#[test]
fn clock_formats_survive_random_input() {
    let alphabet = [
        "%", "H", "M", "S", "a", "A", "b", "B", "d", "e", "j", "Y", "y", "Z", "z", ":z", "::z", "#z", ".3f", "f", "-",
        "_", "0", "+", "s", "c", "x", "X", "r", "R", "T", "D", "F", "v", "n", "t", "{", "}", "icon", "{icon}", "é",
        " ", "#", "3", ".", "U", "W", "G", "g", "V", "u", "w", "C", "I", "l", "k", "p", "P", "h", "q", "E", "O", "L",
        "9", "%%",
    ];
    let mut rng = Lcg(2);
    let tz = FixedOffset::east_opt(5 * 3600 + 1800).unwrap();
    let times = [
        tz.with_ymd_and_hms(2026, 10, 14, 21, 5, 9).unwrap(),
        tz.with_ymd_and_hms(1, 1, 1, 0, 0, 0).unwrap(),
        tz.with_ymd_and_hms(9999, 12, 31, 23, 59, 59).unwrap(),
    ];
    let mut valid = 0;
    for _ in 0..30_000 {
        let len = rng.below(10) as usize;
        let src: String = (0..len).map(|_| rng.pick(&alphabet)).collect();
        if let Ok(format) = ClockFormat::parse(&src) {
            valid += 1;
            for t in &times {
                let _ = format.render(t, "\u{E700}");
            }
        }
    }
    assert!(valid > 1_000, "only {valid} valid formats were exercised");
}

/// Windows' strftime (Python on Windows, i.e. yasb) writes "no leading zero" as `%#d`; chrono
/// does not know `%#`. See the config test `yasb_windows_strftime_flags_are_converted_or_reported`.
#[test]
fn clock_format_with_windows_no_padding_flag_is_invalid() {
    assert!(ClockFormat::parse("%a %#d. %b %#H:%M").is_err());
    assert!(ClockFormat::parse("%a %-d. %b %-H:%M").is_ok());
}

/// Truncation never shows more clusters than allowed and never drops the icons before the cut.
#[test]
fn truncation_respects_the_maximum() {
    let words = ["a", "bc", " ", "é", "e\u{0301}", "\u{1F1E9}\u{1F1EA}", "\u{1F468}\u{200D}\u{1F4BB}", "xyz "];
    let mut rng = Lcg(3);
    for _ in 0..10_000 {
        let n = rng.below(5) as usize;
        let mut spans: Vec<Span> = (0..n)
            .map(|_| {
                let text: String = (0..1 + rng.below(4)).map(|_| rng.pick(&words)).collect();
                if rng.below(4) == 0 { Span::icon("\u{E700}") } else { Span::text(text) }
            })
            .collect();
        let max = rng.below(8) as usize;
        let before = spans.clone();
        truncate_spans(&mut spans, max);
        let count: usize = spans.iter().filter(|s| !s.icon).map(|s| tessera_bar::text::cluster_count(&s.text)).sum();
        assert!(count <= max, "{before:?} max {max} -> {spans:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Weather rate limiting
// ---------------------------------------------------------------------------------------------

/// `FetchPolicy` promises "never more than once per MIN_REFETCH however often the source is
/// refreshed". After a failed request a refresh (display on, unlock, resume, a `refresh` click)
/// is allowed at once, every time, regardless of the backoff.
#[test]
fn weather_refresh_during_backoff_is_rate_limited() {
    let t0 = Instant::now();
    let mut p = FetchPolicy::default();
    let interval = Duration::from_secs(30 * 60);
    let retry = p.failed(t0, interval);
    assert_eq!(retry.after, Duration::from_secs(120));
    let refreshes: Vec<bool> = (1..=10).map(|i| p.wait(t0 + Duration::from_secs(i * 10)).is_none()).collect();
    assert!(
        refreshes.iter().filter(|allowed| **allowed).count() <= 1,
        "{} of 10 refreshes within 100 s after a failure may request again (MIN_REFETCH = {MIN_REFETCH:?})",
        refreshes.iter().filter(|allowed| **allowed).count()
    );
}

// ---------------------------------------------------------------------------------------------
// Pollers
// ---------------------------------------------------------------------------------------------

/// V2-N3: a poller started while the session is locked or the display is off must not take a
/// reading (for the weather an HTTPS request) before it handles its pause. `platform/poller.rs`
/// (and the sampler) create their scheduler with `Scheduler::started(.., paused, ..)` and then
/// run the due jobs before they read their control channel; this runs that sequence.
#[test]
fn poller_started_while_paused_takes_no_reading_model() {
    let query = WeatherQuery { place: WeatherPlace::Name("Berlin".into()), imperial: false };
    let job = PollJob { kind: PollKind::Weather(query), interval: Duration::from_secs(1800) };
    let now = Instant::now();
    // run(): the scheduler, paused from the start ...
    let mut schedule: Scheduler<()> = Scheduler::started(std::slice::from_ref(&job), None, true, now, |_| ());
    // ... then the due jobs, before any message is received.
    let readings = schedule.due(now).count();
    assert_eq!(readings, 0, "the poller read its source although it was started paused");
    assert_eq!(schedule.deadline(), None, "it waits for its resume");
    // Resuming takes the reading at once.
    assert!(schedule.set_paused(false, now));
    assert_eq!(schedule.due(now).count(), 1);
}

// ---------------------------------------------------------------------------------------------
// Calendar and popups
// ---------------------------------------------------------------------------------------------

#[test]
fn calendar_weeks_cover_every_month_exactly() {
    for year in 1900..=2100 {
        for month in 1..=12 {
            for start in [WeekStart::Monday, WeekStart::Sunday, WeekStart::Saturday] {
                let weeks = month_weeks(year, month, start);
                assert!((4..=6).contains(&weeks.len()), "{year}-{month} {start:?}: {} weeks", weeks.len());
                let days: Vec<NaiveDate> = weeks.iter().flatten().copied().collect();
                assert!(days.windows(2).all(|w| w[1] - w[0] == chrono::Duration::days(1)), "{year}-{month}");
                let inside = days.iter().filter(|d| d.year() == year && d.month() == month).count();
                let last = NaiveDate::from_ymd_opt(year + i32::from(month == 12), month % 12 + 1, 1).unwrap()
                    - chrono::Duration::days(1);
                assert_eq!(inside as u32, last.day(), "{year}-{month} {start:?}");
            }
        }
    }
}

#[test]
fn popups_stay_on_their_monitor() {
    let mut rng = Lcg(5);
    for _ in 0..20_000 {
        let monitor = Rect::new(
            rng.below(4000) as i32 - 2000,
            rng.below(2000) as i32 - 1000,
            200 + rng.below(4000) as i32,
            200 + rng.below(3000) as i32,
        );
        let bar = Rect::new(monitor.x, monitor.y, monitor.width, 32);
        let anchor =
            Rect::new(monitor.x + rng.below(monitor.width as u32) as i32, monitor.y, 1 + rng.below(300) as i32, 32);
        let size = (1 + rng.below(800) as i32, 1 + rng.below(800) as i32);
        let r = place(anchor, size, bar, monitor, rng.below(2) == 0, 6);
        assert!(r.x >= monitor.x && r.right() <= monitor.right().max(monitor.x + r.width), "{r:?} {monitor:?}");
        assert!(r.y >= monitor.y && r.bottom() <= monitor.bottom().max(monitor.y + r.height), "{r:?} {monitor:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Custom commands
// ---------------------------------------------------------------------------------------------

/// Batch files are refused (cmd.exe would parse their arguments with other rules). Windows
/// ignores trailing dots of file names, so `run.bat.` is the batch file `run.bat`.
#[test]
fn batch_files_with_a_trailing_dot_are_refused() {
    let r = tessera_bar::cmdline::resolve_program("C:\\tools\\run.bat.", &[], |_| true);
    assert!(r.is_err(), "{r:?}");
}

// ---------------------------------------------------------------------------------------------
// Per-monitor configuration: cost per window manager event
// ---------------------------------------------------------------------------------------------

/// V2-N19: `App::on_snapshot` reconciled the bars (cloning every bar's effective configuration
/// and rebuilding the source plan, 135 allocations with two monitors) for every window manager
/// notification. Now it first asks `monitors::same_assignment` whether the snapshot changed the
/// monitor indices or names; for a focus change it does not, and that check allocates nothing.
#[test]
fn reconcile_path_allocations_per_event() {
    let monitor = |index: usize, id: &str| MonitorSnapshot {
        index,
        id: id.into(),
        name: format!("Monitor {id}"),
        alias: (index == 0).then(|| "main".to_owned()),
        rect: Rect::new(1920 * i32::try_from(index).unwrap(), 0, 1920, 1080),
        work_area: Rect::new(1920 * i32::try_from(index).unwrap(), 0, 1920, 1040),
        dpi: 96,
        focused_workspace: 0,
        workspaces: Vec::new(),
    };
    let state = StateSnapshot { monitors: vec![monitor(0, "A"), monitor(1, "B")], ..StateSnapshot::default() };
    let mut focus_changed = state.clone();
    focus_changed.monitors[1].focused_workspace = 2;
    let before = ALLOCATIONS.with(Cell::get);
    let start = Instant::now();
    let unchanged = monitors::same_assignment(Some(&state), &focus_changed);
    let took = start.elapsed();
    let allocations = ALLOCATIONS.with(Cell::get) - before;
    assert!(unchanged, "a focus change keeps the monitor assignment");
    assert_eq!(allocations, 0, "the check per event allocates nothing ({took:?})");
    let mut renamed = state.clone();
    renamed.monitors[1].alias = Some("side".into());
    assert!(!monitors::same_assignment(Some(&state), &renamed), "a new name is reconciled");
}

// ---------------------------------------------------------------------------------------------
// Clock formats: the bar and `tesserac check` agree
// ---------------------------------------------------------------------------------------------

/// V2-N9: the configuration's validation of clock formats (`tesserac check`) accepts exactly
/// the formats the bar can use.
#[test]
fn clock_format_validation_matches_the_bar() {
    let alphabet = [
        "%",
        "H",
        "M",
        "S",
        "a",
        "d",
        "e",
        "Y",
        "Z",
        "z",
        ":z",
        "#z",
        "#d",
        ".3f",
        "-",
        "_",
        "0",
        "c",
        "x",
        "T",
        "q",
        "Q",
        "{",
        "}",
        "{{",
        "}}",
        "icon",
        "{icon}",
        "{icon:.1}",
        "{x}",
        "é",
        " ",
        "#",
        "%%",
    ];
    let mut rng = Lcg(9);
    let mut valid = 0;
    for _ in 0..30_000 {
        let len = rng.below(8) as usize;
        let src: String = (0..len).map(|_| rng.pick(&alphabet)).collect();
        let bar = ClockFormat::parse(&src).is_ok();
        let check = tessera_config::bar::clock_format_error(&src).is_none();
        assert_eq!(bar, check, "{src:?}");
        valid += usize::from(bar);
    }
    assert!(valid > 1_000, "only {valid} valid formats were compared");
}
