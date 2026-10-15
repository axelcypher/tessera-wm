//! Review Phase 4 – Statusleiste tessera-bar, Versuch 3: Tests des Review-Agenten.
//!
//! Die Datei hat zwei Teile, die in verschiedenen Crates laufen:
//!
//! * `mod bar_part` – den Block (ohne die `mod`-Klammer) nach `crates/bar/tests/review_p4v3.rs`
//!   kopieren, dann `cargo test -p tessera-bar --test review_p4v3`.
//! * `mod config_part` – den Block nach `crates/config/tests/review_p4v3.rs` kopieren, dann
//!   `cargo test -p tessera-config --test review_p4v3`.
//!
//! Erwartete Ergebnisse auf Commit b7720c3 (siehe docs/reviews/phase-4-attempt-3.md):
//!
//! bar_part (10 Tests): FEHLSCHLAG `sections_never_overlap_with_a_tiny_spacing` und
//! `left_and_right_pills_that_fill_the_bar` (Rest von V2-N2),
//! `brightness_read_back_does_not_undo_newer_requests_model` (V3-N1),
//! `a_refresh_shortly_after_a_forecast_does_not_cause_a_request_model` (V3-N2),
//! `bar_md_does_not_say_the_bar_runs_elevated_with_the_daemon` (V3-N4); alle anderen (Property-,
//! Fuzz- und Modelltests zu V2-N2, V2-N3, V2-N9, V2-N17, V2-N19) bestehen.
//!
//! config_part (9 Tests): FEHLSCHLAG `floating_bar_check_ignores_unscaled_offsets` und
//! `floating_bar_check_ignores_overrides` (V3-N3),
//! `floating_bottom_bar_on_a_1080p_monitor_stays_at_the_bottom` (V3-N5),
//! `yasb_app_bar_keeps_the_komorebi_offset` (V3-N6); alle anderen (V2-M1 als Fuzz-Test über
//! 3 000 yasb-Konfigurationen, V2-N10, V2-N11) bestehen.

mod bar_part {
    // Review phase 4 (attempt 3): the reviewer's tests for tessera-bar.

    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::cast_precision_loss)]
    #![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::needless_update)]

    use std::collections::VecDeque;
    use std::time::{Duration, Instant};

    use tessera_bar::cmdline::{is_batch_file, resolve_program};
    use tessera_bar::format::ClockFormat;
    use tessera_bar::layout::{CellBox, LayoutItem, LayoutParams, arrange};
    use tessera_bar::monitors;
    use tessera_bar::schedule::{PollerMsg, Scheduler, coalesce_levels};
    use tessera_bar::sources::{PollJob, PollKind, SourceUpdate};
    use tessera_bar::weather::{FetchPolicy, MIN_INTERVAL};
    use tessera_bar::widget::Section;
    use tessera_core::snapshot::MonitorSnapshot;
    use tessera_core::{MonitorInfo, Rect, StateSnapshot};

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
    // Layout (V2-N2): strict overlap check
    // ---------------------------------------------------------------------------------------------

    fn random_items(rng: &mut Lcg, fractional: bool) -> Vec<LayoutItem> {
        let mut items = Vec::new();
        for w in 0..rng.below(9) as usize {
            let section = match rng.below(3) {
                0 => Section::Left,
                1 => Section::Center,
                _ => Section::Right,
            };
            let cells = if rng.below(4) == 0 { 1 + rng.below(6) as usize } else { 1 };
            let margin = if rng.below(2) == 0 { rng.float(10.0) } else { 0.0 };
            let margin = if fractional { margin } else { margin.round() };
            for c in 0..cells {
                let natural = rng.float(300.0) + 1.0;
                let natural = if fractional { natural } else { natural.ceil() };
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
        items
    }

    /// The largest overlap of two neighbouring boxes (margins included) of a layout.
    fn worst_overlap(items: &[LayoutItem], boxes: &[CellBox]) -> f32 {
        let item_of =
            |b: &CellBox| items.iter().find(|i| i.widget == b.widget && i.cell == b.cell).copied().unwrap();
        let mut sorted = boxes.to_vec();
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
        sorted
            .windows(2)
            .map(|p| (p[0].right() + item_of(&p[0]).trail) - (p[1].x - item_of(&p[1]).lead))
            .fold(0.0f32, f32::max)
    }

    /// V2-N2 asked that rounding never makes sections overlap. With a widget spacing of at least
    /// 0.5 DIP this now holds strictly (no tolerance); see the next test for smaller spacings.
    #[test]
    fn sections_never_overlap_with_the_usual_spacing() {
        let mut rng = Lcg(0x5EC7);
        for case in 0..40_000 {
            let params = LayoutParams {
                width: 40.0 + rng.float(2_500.0),
                padding: rng.float(20.0),
                spacing: 0.5 + rng.float(12.0),
            };
            let items = random_items(&mut rng, case % 2 == 0);
            let boxes = arrange(&items, &params);
            let overlap = worst_overlap(&items, &boxes);
            assert!(overlap <= 1e-3, "case {case}: overlap {overlap}: {params:?}\n{items:?}\n-> {boxes:?}");
        }
    }

    /// With `widget_spacing` below 0.5 DIP (the documented range is 0–100) the rounded start of the
    /// right section can still pull it up to half a DIP into the left or centre section.
    /// FAILS: e.g. two pills with margins touch and overlap by about 0.5 DIP.
    #[test]
    fn sections_never_overlap_with_a_tiny_spacing() {
        let mut rng = Lcg(0x5EC8);
        let mut worst = (0.0f32, String::new());
        for case in 0..40_000 {
            let params = LayoutParams { width: 40.0 + rng.float(2_500.0), padding: rng.float(20.0), spacing: rng.float(0.5) };
            let items = random_items(&mut rng, true);
            let boxes = arrange(&items, &params);
            let overlap = worst_overlap(&items, &boxes);
            if overlap > worst.0 {
                worst = (overlap, format!("case {case}: {params:?}\n{items:?}\n-> {boxes:?}"));
            }
        }
        assert!(worst.0 <= 1e-3, "overlap of {} DIP: {}", worst.0, worst.1);
    }

    /// A minimal case of the above: a left and a right pill that (almost) fill the bar.
    /// FAILS: the right section starts at round(104.35) = 104, the left pill ends at 104.3.
    #[test]
    fn left_and_right_pills_that_fill_the_bar() {
        let pill = |widget, section, natural: f32| LayoutItem {
            widget,
            cell: 0,
            section,
            natural,
            min: natural,
            shrinkable: false,
            lead: 2.0,
            trail: 2.0,
        };
        // 2 + 100.3 + 2 + 0 (spacing) + 2 + 95.4 + 2 = 203.7; 0.05 DIP are left over.
        let items = [pill(0, Section::Left, 100.3), pill(1, Section::Right, 95.4)];
        let params = LayoutParams { width: 203.75, padding: 0.0, spacing: 0.0 };
        let boxes = arrange(&items, &params);
        assert_eq!(boxes.len(), 2, "both fit");
        let overlap = worst_overlap(&items, &boxes);
        assert!(overlap <= 1e-3, "the right pill's margin overlaps the left pill by {overlap} DIP: {boxes:?}");
    }

    // ---------------------------------------------------------------------------------------------
    // Clock formats: `tesserac check` and the bar agree (broader alphabet than the regression test)
    // ---------------------------------------------------------------------------------------------

    #[test]
    fn clock_format_validation_matches_the_bar_broad() {
        let alphabet = [
            "%", "%%", "%#", "%-", "%_", "%0", "%.3f", "%:z", "%::z", "%:::z", "%+", "%s", "%e", "%j", "%U", "%G",
            "%Ec", "%Oy", "%P", "%q", "{", "}", "{{", "}}", "{icon}", "{icon:.1}", "{icon:GB}", "{icon:x}", "{ icon }",
            "{ICON}", "{x}", "{x:.2}", "{-}", "icon", ":", ".", "1", "H", "M", "d", "#", "-", " ", "é", "\u{E700}",
            "\u{1F600}", "%{icon}",
        ];
        let mut rng = Lcg(0xC10C);
        let mut valid = 0;
        for _ in 0..60_000 {
            let len = rng.below(9) as usize;
            let src: String = (0..len).map(|_| rng.pick(&alphabet)).collect();
            let bar = ClockFormat::parse(&src).is_ok();
            let check = tessera_config::bar::clock_format_error(&src).is_none();
            assert_eq!(bar, check, "{src:?}");
            valid += usize::from(bar);
        }
        assert!(valid > 2_000, "only {valid} valid formats were compared");
    }

    // ---------------------------------------------------------------------------------------------
    // Batch files (V2-N17)
    // ---------------------------------------------------------------------------------------------

    /// Random disguises of batch file names (trailing dots and spaces, streams, case, drive
    /// prefixes, directories) are all refused; names that only contain `.bat` elsewhere are not.
    #[test]
    fn batch_file_disguises_are_refused() {
        let mut rng = Lcg(0xBA7);
        let dirs = ["", "C:\\tools\\", "C:", "\\\\?\\C:\\x\\", "..\\", "D:/x/", "\\\\server\\share\\a.bat\\"];
        let exts = ["bat", "BAT", "Bat", "cmd", "CMD", "cMd"];
        let tails = ["", ".", " ", ". .", "...", "::$DATA", ":s", ":s.", " ::$DATA", ":"];
        for _ in 0..20_000 {
            let name = format!(
                "{}{}.{}{}",
                rng.pick(&dirs),
                rng.pick(&["run", "a b", "x.y", "r"]),
                rng.pick(&exts),
                rng.pick(&tails)
            );
            assert!(is_batch_file(&name), "{name:?}");
            assert!(resolve_program(&name, &[], |_| true).is_err(), "{name:?}");
        }
        for name in ["run.exe", "C:\\a.bat\\run.exe", "run.bat.exe", "batch", "run.cmdline", "run.bat_", "C:run"] {
            assert!(!is_batch_file(name), "{name:?}");
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Pollers: started paused (V2-N3), level coalescing (V2-N13)
    // ---------------------------------------------------------------------------------------------

    /// Pause, refresh and interval messages that reach a poller started paused never make it read
    /// before it is resumed; the first reading after the resume comes at once.
    #[test]
    fn a_paused_poller_never_reads_whatever_it_is_sent() {
        let job = PollJob { kind: PollKind::Brightness, interval: Duration::from_secs(5) };
        let mut rng = Lcg(0x9A05E);
        for _ in 0..5_000 {
            let t0 = Instant::now();
            let mut s: Scheduler<()> = Scheduler::started(std::slice::from_ref(&job), None, true, t0, |_| ());
            let mut paused = true;
            for step in 0..20u64 {
                let now = t0 + Duration::from_secs(step * 7);
                let msg = match rng.below(4) {
                    0 => PollerMsg::Refresh,
                    1 => PollerMsg::Interval(Duration::from_secs(u64::from(1 + rng.below(30)))),
                    2 => PollerMsg::Pause(rng.below(2) == 0),
                    _ => PollerMsg::SetLevel(50),
                };
                match msg {
                    PollerMsg::Refresh | PollerMsg::SetLevel(_) => s.refresh(now),
                    PollerMsg::Interval(i) => s.set_plan(&[PollJob { kind: PollKind::Brightness, interval: i }], None, now, |_| ()),
                    PollerMsg::Pause(p) => {
                        let resumed = paused && !p;
                        s.set_paused(p, now);
                        paused = p;
                        if resumed {
                            assert_eq!(s.due(now).count(), 1, "a resumed poller reads at once");
                            for j in s.jobs().iter() {
                                assert!(j.next <= now);
                            }
                        }
                    }
                }
                if paused {
                    assert_eq!(s.due(now + Duration::from_secs(3600)).count(), 0, "read while paused");
                    assert_eq!(s.deadline(), None);
                } else {
                    for j in s.due(now) {
                        j.run_after(now, j.interval);
                    }
                }
            }
        }
    }

    /// A model of the loop of `platform/poller.rs` (`run`) with a brightness probe whose `set_level`
    /// is slow (WMI): while it sets one level the user turns the wheel on, and the UI (`App::set_level`)
    /// shows each requested level at once. After every `SetLevel` the poller refreshes and its next
    /// pass reads the level back *before* it looks at the queued levels, so the UI receives the
    /// level of the first request while a newer one is pending.
    /// FAILS: the widget shows 65, then 55 again (the reading), then 65; a wheel step in between
    /// starts from 55.
    #[test]
    fn brightness_read_back_does_not_undo_newer_requests_model() {
        let job = PollJob { kind: PollKind::Brightness, interval: Duration::from_secs(5) };
        let t0 = Instant::now();
        let mut schedule: Scheduler<()> = Scheduler::started(std::slice::from_ref(&job), None, false, t0, |_| ());
        let mut device = 50u8; // the display
        let mut queue: VecDeque<PollerMsg> = VecDeque::new();
        // UI side: the value the widget shows (optimistic, see App::set_level) and what it saw.
        let mut shown = Some(50u8);
        let mut history = Vec::new();
        let mut requested: Vec<u8> = Vec::new();
        // Three wheel notches (step 5): the first request reaches the idle poller; the other two
        // arrive while it sets the first one.
        let wheel = |shown: &mut Option<u8>, queue: &mut VecDeque<PollerMsg>, requested: &mut Vec<u8>| {
            let target = shown.unwrap() + 5;
            *shown = Some(target);
            requested.push(target);
            queue.push_back(PollerMsg::SetLevel(target));
        };
        // Initial reading.
        let mut now = t0;
        for j in schedule.due(now) {
            let update = SourceUpdate::Brightness(Some(device));
            if j.is_new(&update) {
                shown = Some(device);
            }
            j.run_after(now, j.interval);
        }
        wheel(&mut shown, &mut queue, &mut requested);
        history.push(shown.unwrap());
        let mut user_steps = 2;
        for _ in 0..6 {
            // recv + try_iter + coalesce, as in `run`.
            let Some(first) = queue.pop_front() else { break };
            let batch = coalesce_levels(std::iter::once(first).chain(queue.drain(..)));
            now += Duration::from_millis(10);
            for msg in batch {
                if let PollerMsg::SetLevel(p) = msg {
                    // set_level: slow; the user goes on meanwhile.
                    while user_steps > 0 {
                        wheel(&mut shown, &mut queue, &mut requested);
                        history.push(shown.unwrap());
                        user_steps -= 1;
                    }
                    device = p;
                    schedule.refresh(now);
                }
            }
            // Next pass of the loop: due jobs first.
            for j in schedule.due(now) {
                let update = SourceUpdate::Brightness(Some(device));
                if j.is_new(&update) {
                    // App::drain -> values.apply: the widget shows the reading.
                    shown = Some(device);
                    history.push(device);
                }
                j.run_after(now, j.interval);
            }
        }
        assert_eq!(device, 65, "the last level is set in the end");
        let latest_request_before = |i: usize| history[..i].iter().copied().max().unwrap_or(0);
        let regressions: Vec<(usize, u8)> =
            history.iter().copied().enumerate().filter(|&(i, v)| i > 0 && v < latest_request_before(i)).collect();
        assert!(
            regressions.is_empty(),
            "the widget went back to an older level while a newer one was pending: shown {history:?} (requests {requested:?})"
        );
    }

    // ---------------------------------------------------------------------------------------------
    // Weather: refreshes shortly after a forecast
    // ---------------------------------------------------------------------------------------------

    /// A model of `platform/weather.rs` (`WeatherProbe::read`) driven by the scheduler: a refresh
    /// (display on, unlock, a `refresh` click) one minute after a successful forecast must not cause
    /// a request (docs/bar.md: "Refreshes ... request again only when the last forecast is older
    /// than five minutes"); the next request is due after the interval (30 min).
    /// FAILS: the refresh reschedules the reading to `wait` (4 min), so a second request goes out
    /// five minutes after the first instead of after 30 minutes.
    #[test]
    fn a_refresh_shortly_after_a_forecast_does_not_cause_a_request_model() {
        let interval = Duration::from_secs(30 * 60).max(MIN_INTERVAL);
        let job = PollJob {
            kind: PollKind::Weather(tessera_bar::weather::WeatherQuery {
                place: tessera_bar::weather::WeatherPlace::Name("Berlin".into()),
                imperial: false,
            }),
            interval,
        };
        let t0 = Instant::now();
        let mut schedule: Scheduler<()> = Scheduler::started(std::slice::from_ref(&job), None, false, t0, |_| ());
        let mut policy = FetchPolicy::default();
        let mut requests = Vec::new();
        // WeatherProbe::read, with a fetch that always succeeds.
        let mut read = |now: Instant, requests: &mut Vec<Duration>| -> Duration {
            if let Some(wait) = policy.wait(now) {
                return wait;
            }
            requests.push(now - t0);
            policy.succeeded(now);
            interval
        };
        let refresh_at = t0 + Duration::from_secs(60);
        let mut refreshed = false;
        let mut now = t0;
        while now < t0 + Duration::from_secs(29 * 60) {
            if !refreshed && now >= refresh_at {
                schedule.refresh(now);
                refreshed = true;
            }
            for j in schedule.due(now) {
                let next = read(now, &mut requests);
                j.run_after(now, next);
            }
            now += Duration::from_secs(10);
        }
        assert_eq!(requests.len(), 1, "requests within the first 29 minutes at {requests:?}");
    }

    // ---------------------------------------------------------------------------------------------
    // Reconcile skip (V2-N19): the cheap check never hides a change of the assignment
    // ---------------------------------------------------------------------------------------------

    /// Whenever `same_assignment` says that nothing changed, `resolve` gives the same targets for
    /// both snapshots, for any displays.
    #[test]
    fn same_assignment_implies_the_same_targets() {
        let mut rng = Lcg(0xA551);
        let ids = ["A", "B", "C", "D"];
        let snapshot = |rng: &mut Lcg| StateSnapshot {
            monitors: (0..rng.below(4) as usize)
                .map(|i| MonitorSnapshot {
                    index: rng.below(4) as usize,
                    id: ids[(i + rng.below(2) as usize) % 4].into(),
                    name: "M".into(),
                    alias: (rng.below(3) == 0).then(|| ["x", "y"][rng.below(2) as usize].to_owned()),
                    rect: Rect::new(0, 0, 10, 10),
                    work_area: Rect::new(0, 0, 10, 10),
                    dpi: 96,
                    focused_workspace: rng.below(3) as usize,
                    workspaces: Vec::new(),
                })
                .collect(),
            ..StateSnapshot::default()
        };
        let mut same = 0;
        for _ in 0..50_000 {
            let old = snapshot(&mut rng);
            let new = if rng.below(2) == 0 {
                let mut n = old.clone();
                if let Some(m) = n.monitors.first_mut() {
                    m.focused_workspace += 1;
                }
                n
            } else {
                snapshot(&mut rng)
            };
            let displays: Vec<MonitorInfo> = ids
                .iter()
                .take(1 + rng.below(4) as usize)
                .enumerate()
                .map(|(i, id)| MonitorInfo {
                    id: (*id).into(),
                    name: "M".into(),
                    serial: String::new(),
                    rect: Rect::new(1920 * i as i32, 0, 1920, 1080),
                    work_area: Rect::new(1920 * i as i32, 0, 1920, 1040),
                    dpi: 96,
                    primary: i == 0,
                })
                .collect();
            if monitors::same_assignment(Some(&old), &new) {
                same += 1;
                assert_eq!(monitors::resolve(&displays, Some(&old)), monitors::resolve(&displays, Some(&new)));
            }
        }
        assert!(same > 10_000);
    }

    // ---------------------------------------------------------------------------------------------
    // Documentation: elevation
    // ---------------------------------------------------------------------------------------------

    /// Since d005b06 an elevated daemon starts its companions, the bar among them, with the user's
    /// normal rights (`daemon/src/win/platform.rs`, `spawn_companion`), and `docs/bar.md` says so
    /// for `exec` ("with the user's normal rights, also when Tessera runs elevated").
    /// FAILS: the troubleshooting section still says that the bar runs elevated with the daemon.
    #[test]
    fn bar_md_does_not_say_the_bar_runs_elevated_with_the_daemon() {
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/bar.md")).unwrap();
        assert!(
            !doc.contains("When the daemon runs elevated, the bar does too"),
            "docs/bar.md (troubleshooting) contradicts the daemon and its own section on actions"
        );
    }
}

mod config_part {
    // Review phase 4 (attempt 3): the reviewer's tests for the bar configuration, its validation
    // and the komorebi-bar and yasb migrations.

    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::cast_possible_truncation)]

    use std::time::{Duration, Instant};

    use tessera_config::bar::{BarMonitors, BarPosition, MonitorFacts};
    use tessera_config::migrate::{MigrationInput, MigrationReport, migrate};
    use tessera_config::{Config, Severity};
    use tessera_core::{Event, MonitorInfo, Rect, WindowManager};

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as u32
        }

        fn below(&mut self, n: u32) -> u32 {
            self.next() % n.max(1)
        }
    }

    fn komorebi_bar(json: &str) -> (Config, MigrationReport) {
        migrate(&MigrationInput { bar_json: Some(json.to_owned()), ..MigrationInput::default() })
    }

    fn warnings(cfg: &Config) -> Vec<String> {
        tessera_config::validate(cfg)
            .into_iter()
            .filter(|d| d.severity == Severity::Warning)
            .map(|d| d.to_string())
            .collect()
    }

    // ---------------------------------------------------------------------------------------------
    // komorebi-bar position heuristic (V2-N11 fix)
    // ---------------------------------------------------------------------------------------------

    /// A floating bottom bar on a 1080 px monitor at the origin (the most common setup): a 32 px bar
    /// with 16 px space below it starts at y = 1032. Attempt 2 made it a bottom bar; the new
    /// heuristic takes 1032 for "the top edge of a monitor below a 1024 px one" (8 px away) rather
    /// than "the bottom edge of this 1080 px monitor" (16 px away) and makes it a top bar.
    /// FAILS (regression).
    #[test]
    fn floating_bottom_bar_on_a_1080p_monitor_stays_at_the_bottom() {
        for (y, h) in [(1032, 32), (1052, 24), (1026, 50), (1030, 40), (1370, 50)] {
            let json = format!(r#"{{"position": {{"start": {{"x": 0, "y": {y}}}, "end": {{"x": 1920, "y": {h}}}}}}}"#);
            let (cfg, report) = komorebi_bar(&json);
            assert_eq!(
                cfg.bar.position,
                BarPosition::Bottom,
                "start.y = {y}, height {h}: a bottom bar became a top bar\n{}",
                report.to_markdown()
            );
        }
    }

    /// The cases the heuristic was made for still work (sanity check, passes).
    #[test]
    fn bars_of_other_monitors_are_recognised() {
        let (cfg, _) = komorebi_bar(r#"{"position": {"start": {"x": 0, "y": 1080}, "end": {"x": 1920, "y": 30}}}"#);
        assert_eq!(cfg.bar.position, BarPosition::Top);
        let (cfg, _) = komorebi_bar(r#"{"position": {"start": {"x": 0, "y": 1048}, "end": {"x": 1920, "y": 32}}}"#);
        assert_eq!(cfg.bar.position, BarPosition::Bottom);
    }

    // ---------------------------------------------------------------------------------------------
    // Work area offsets of a migrated yasb bar
    // ---------------------------------------------------------------------------------------------

    const KOMOREBI_TOP_10: &str = r#"{"global_work_area_offset": {"left": 0, "top": 10, "right": 0, "bottom": 0}}"#;

    fn yasb_with_komorebi(komorebi: &str, screens: &str) -> (Config, MigrationReport) {
        let yaml = format!(
            "bars:\n  b:\n    screens: {screens}\n    window_flags: {{ windows_app_bar: true }}\n    dimensions: {{ height: 32 }}\n    widgets: {{ left: ['clock'] }}\nwidgets:\n  clock: {{ type: 'yasb.clock.ClockWidget' }}\n"
        );
        migrate(&MigrationInput {
            komorebi_json: Some(komorebi.into()),
            yasb_config: Some(yaml),
            ..MigrationInput::default()
        })
    }

    /// yasb with `windows_app_bar: true` is an AppBar: Windows already shrank the work area for it,
    /// and komorebi (which tiles in the work area, `rcWork`) added its offset on top. A 10 px top
    /// offset was therefore a gap the user wanted between the bar and the windows, not space for
    /// the bar. Tessera's bar is an AppBar as well (`reserve_space = true`), so the offset means the
    /// same as before and should be kept.
    /// FAILS: the offset is reduced by the bar height to 0 (the gap is lost), with the reason
    /// "to avoid a doubled gap" that only applies to bars that are not AppBars (komorebi-bar).
    #[test]
    fn yasb_app_bar_keeps_the_komorebi_offset() {
        let (cfg, report) = yasb_with_komorebi(KOMOREBI_TOP_10, "['*']");
        assert!(cfg.bar.reserve_space);
        assert_eq!(
            cfg.general.global_work_area_offset.top,
            10,
            "the gap below the yasb AppBar is lost\n{}",
            report.to_markdown()
        );
    }

    /// The same yasb AppBar on `['primary']` instead of `['*']`: the offset is kept there (the
    /// migration cannot tell which `[[monitors]]` entry is primary) - the result depends on how the
    /// screens were written. With the offset on a `[[monitors]]` entry and no global offset nothing
    /// is reported at all. (Documents the inconsistency; passes.)
    #[test]
    fn yasb_app_bar_offsets_depend_on_how_the_screens_are_written() {
        let (all, _) = yasb_with_komorebi(KOMOREBI_TOP_10, "['*']");
        let (primary, _) = yasb_with_komorebi(KOMOREBI_TOP_10, "['primary']");
        assert_eq!(all.general.global_work_area_offset.top, 0);
        assert_eq!(primary.general.global_work_area_offset.top, 10);
        let per_monitor = r#"{"monitors": [{"work_area_offset": {"left": 0, "top": 40, "right": 0, "bottom": 0}}]}"#;
        let (cfg, report) = yasb_with_komorebi(per_monitor, "['primary']");
        assert_eq!(cfg.monitors[0].work_area_offset.top, 40);
        assert!(!report.to_markdown().contains("was not reduced"), "nothing is reported");
    }

    // ---------------------------------------------------------------------------------------------
    // Floating bar check (`tesserac check`) and the units of work area offsets
    // ---------------------------------------------------------------------------------------------

    /// `validate` compares the bar's band (logical pixels) with the work area offsets, which are
    /// logical pixels only with `layout.scale_with_dpi = true`. Every komorebi migration writes
    /// `scale_with_dpi = false`, and then the window manager applies the offsets in physical pixels
    /// (`WindowManager::monitor_area`, scale 1.0). On a 150 % monitor a floating 32 px bar is 48
    /// physical pixels high, the 32 px offset keeps only 32 of them free, `tesserac check` is
    /// satisfied, and the bar covers 16 px of every tiled window.
    /// FAILS: no warning although the work area starts 16 physical pixels under the bar's bottom edge.
    #[test]
    fn floating_bar_check_ignores_unscaled_offsets() {
        let cfg = tessera_config::parse_str(
            "[general]\nglobal_work_area_offset = { top = 32 }\n[layout]\nscale_with_dpi = false\n[bar]\nreserve_space = false\nheight = 32\n",
            "test",
        )
        .unwrap();
        // What the window manager does with it on a 150 % (144 dpi) monitor.
        let mut wm = WindowManager::new(cfg.wm_settings()).unwrap();
        let monitor = MonitorInfo {
            id: "M".into(),
            name: "Laptop".into(),
            serial: String::new(),
            rect: Rect::new(0, 0, 2880, 1800),
            work_area: Rect::new(0, 0, 2880, 1800),
            dpi: 144,
            primary: true,
        };
        wm.handle_event(Event::MonitorsChanged(vec![monitor]), 1_000);
        let work_top = wm.snapshot().monitors[0].work_area.y;
        let bar_bottom = (f64::from(cfg.bar.height) * 1.5).round() as i32;
        assert_eq!((work_top, bar_bottom), (32, 48), "tiled windows start 16 px under the bar");
        let w = warnings(&cfg);
        assert!(
            w.iter().any(|w| w.contains("bar.reserve_space")),
            "tiled windows reach {} px under the floating bar, but `tesserac check` reports nothing: {w:?}",
            bar_bottom - work_top
        );
    }

    // ---------------------------------------------------------------------------------------------
    // yasb screens (V2-M1): every screen of every enabled bar shows a bar
    // ---------------------------------------------------------------------------------------------

    #[test]
    fn yasb_every_screen_of_every_bar_gets_a_bar() {
        let screens = ["'*'", "'primary'", "'Primary'", "'DELL U2720Q'", "'LG HDR 4K'", "'\\\\.\\DISPLAY3'"];
        let mut rng = Lcg(0x5C2E);
        for case in 0..3_000 {
            let bars = 1 + rng.below(3) as usize;
            let mut yaml = String::from("bars:\n");
            let mut chosen: Vec<Vec<&str>> = Vec::new();
            for b in 0..bars {
                let n = 1 + rng.below(3) as usize;
                let list: Vec<&str> = (0..n).map(|_| screens[rng.below(screens.len() as u32) as usize]).collect();
                yaml.push_str(&format!(
                    "  bar{b}:\n    screens: [{}]\n    widgets: {{ left: ['clock'] }}\n",
                    list.join(", ")
                ));
                chosen.push(list);
            }
            yaml.push_str("widgets:\n  clock: { type: 'yasb.clock.ClockWidget' }\n");
            let (cfg, report) = migrate(&MigrationInput { yasb_config: Some(yaml.clone()), ..MigrationInput::default() });
            let md = report.to_markdown();
            // The result loads, validates and round-trips.
            let text = toml::to_string(&cfg).unwrap();
            let back = tessera_config::parse_str(&text, "migrated").unwrap_or_else(|e| panic!("case {case}: {e}\n{text}"));
            assert_eq!(back.bar.monitors, cfg.bar.monitors);
            assert!(
                tessera_config::validate(&back).iter().all(|d| d.severity != Severity::Error),
                "case {case}\n{text}"
            );
            let facts = |s: &str| -> MonitorFacts<'static> {
                match s {
                    "'primary'" | "'Primary'" => MonitorFacts { index: 0, primary: true, model: "BOE", alias: None, id: "D0" },
                    "'DELL U2720Q'" => MonitorFacts { index: 1, primary: false, model: "DELL U2720Q", alias: None, id: "D1" },
                    "'LG HDR 4K'" => MonitorFacts { index: 2, primary: false, model: "LG HDR 4K", alias: None, id: "D2" },
                    _ => MonitorFacts { index: 3, primary: false, model: "X", alias: None, id: "\\\\.\\DISPLAY3" },
                }
            };
            for s in chosen.iter().flatten().filter(|s| **s != "'*'") {
                assert!(cfg.bar.monitors.matches(&facts(s)), "case {case}: {s} has no bar: {:?}\n{yaml}\n{md}", cfg.bar.monitors);
            }
            if chosen.iter().flatten().any(|s| *s == "'*'") {
                assert_eq!(cfg.bar.monitors, BarMonitors::default(), "case {case}");
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // YAML node counting (V2-N10)
    // ---------------------------------------------------------------------------------------------

    /// Random anchors and aliases: the reader never panics, never hangs, and a document within the
    /// limit migrates.
    #[test]
    fn yasb_yaml_with_random_aliases() {
        let mut rng = Lcg(0xA11A5);
        let started = Instant::now();
        for _ in 0..3_000 {
            let levels = 1 + rng.below(12) as usize;
            let fanout = 1 + rng.below(9) as usize;
            let mut yaml = String::from("x0: &a0 [1, 2]\n");
            for l in 1..levels {
                let refs: Vec<String> = (0..fanout).map(|_| format!("*a{}", rng.below(l as u32))).collect();
                yaml.push_str(&format!("x{l}: &a{l} [{}]\n", refs.join(", ")));
            }
            if rng.below(3) == 0 {
                yaml.push_str("---\ny: *a0\n");
            }
            yaml.push_str("bars:\n  b:\n    widgets: { left: ['clock'] }\nwidgets:\n  clock: { type: 'yasb.clock.ClockWidget' }\n");
            let t = Instant::now();
            let _ = migrate(&MigrationInput { yasb_config: Some(yaml.clone()), ..MigrationInput::default() });
            assert!(t.elapsed() < Duration::from_secs(5), "{:?} for\n{yaml}", t.elapsed());
        }
        assert!(started.elapsed() < Duration::from_secs(120));
    }

    /// Nine levels of eight aliases (8^9 = 134 million values) are refused at once.
    #[test]
    fn yasb_billion_laughs_is_refused_quickly() {
        let mut yaml = String::from("a0: &a0 [x, x, x, x, x, x, x, x]\n");
        for l in 1..10 {
            let p = l - 1;
            yaml.push_str(&format!("a{l}: &a{l} [*a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}]\n"));
        }
        let t = Instant::now();
        let (_, report) = migrate(&MigrationInput { yasb_config: Some(yaml), ..MigrationInput::default() });
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        assert!(report.to_markdown().contains("100000"), "{}", report.to_markdown());
    }

    /// The floating bar check reads only `[bar]`: an override that moves the bar of one monitor to
    /// the bottom edge (or makes it taller) is not looked at. Here the bar of monitor 1 floats over
    /// the bottom 32 px of the windows, which have no bottom offset at all, and a 60 px high bar on
    /// monitor 2 floats over windows that start 40 px below the edge.
    /// FAILS: no warning.
    #[test]
    fn floating_bar_check_ignores_overrides() {
        let base = "[general]\nglobal_work_area_offset = { top = 40 }\n[bar]\nreserve_space = false\nheight = 32\n";
        assert!(warnings(&tessera_config::parse_str(base, "test").unwrap()).is_empty(), "the base case is fine");
        for (case, extra) in [
            ("bottom", "[[bar.overrides]]\nmonitors = [1]\nposition = \"bottom\"\n"),
            ("taller", "[[bar.overrides]]\nmonitors = [2]\nheight = 60\n"),
            ("margin", "[[bar.overrides]]\nmonitors = \"primary\"\nmargin = { top = 20 }\n"),
        ] {
            let cfg = tessera_config::parse_str(&format!("{base}{extra}"), "test").unwrap();
            let w = warnings(&cfg);
            assert!(
                w.iter().any(|w| w.contains("bar.reserve_space") || w.contains("bar.overrides")),
                "{case}: the bar covers tiled windows on the monitors of the override, but nothing is reported: {w:?}"
            );
        }
    }
}
