//! Review Phase 4 – Statusleiste tessera-bar, Versuch 4 (Nachtrag zu 199d498): Tests des
//! Review-Agenten.
//!
//! Drei Teile:
//!
//! * `mod config_part` – den Block (ohne die `mod`-Klammer) nach
//!   `crates/config/tests/review_p4v4.rs` kopieren, dann
//!   `cargo test -p tessera-config --test review_p4v4`.
//! * `mod bar_part` – den Block nach `crates/bar/tests/review_p4v4.rs` kopieren, dann
//!   `cargo test -p tessera-bar --test review_p4v4`.
//! * `mod poller_part` – braucht die private Schleife `platform::poller::poll` (nur Windows):
//!   den Block nach `crates/bar/src/platform/review_p4v4_poller.rs` kopieren und am Ende von
//!   `crates/bar/src/platform/poller.rs` vorübergehend
//!   `#[cfg(test)] #[path = "review_p4v4_poller.rs"] mod review_p4v4_poller;` anfügen, dann
//!   `cargo test -p tessera-bar --lib review_p4v4`.
//!
//! Erwartete Ergebnisse auf d247904 (siehe docs/reviews/phase-4-attempt-4.md):
//!
//! config_part: FEHLSCHLAG `one_monitor_with_an_offset_hides_the_others` (Rest von V3-N3),
//! `floating_bottom_bar_starting_at_a_common_height_stays_at_the_bottom` (Rest von V3-N5,
//! Migration); grün `unscaled_offsets_and_overrides_are_checked`,
//! `floating_bottom_bars_of_attempt_3_stay_at_the_bottom`.
//! bar_part: grün `a_refresh_shortly_after_a_forecast_keeps_the_regular_request` (V3-N2);
//! FEHLSCHLAG `a_refresh_during_a_long_backoff_keeps_the_next_retry` (Doku-Abweichung, Niedrig).
//! poller_part: FEHLSCHLAG `a_level_requested_during_the_read_back_is_not_undone` (Rest von V3-N1;
//! der Fall „während des Setzens“ ist durch den Test des Projekts `read_back_waits_for_newer_levels`
//! abgedeckt und grün).

mod config_part {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use tessera_config::bar::BarPosition;
    use tessera_config::migrate::{MigrationInput, MigrationReport, migrate};
    use tessera_config::{Config, Severity};

    fn warnings(text: &str) -> Vec<String> {
        let cfg = tessera_config::parse_str(text, "test").unwrap();
        tessera_config::validate(&cfg)
            .into_iter()
            .filter(|d| d.severity == Severity::Warning)
            .map(|d| d.to_string())
            .collect()
    }

    fn komorebi_bar(json: &str) -> (Config, MigrationReport) {
        migrate(&MigrationInput { bar_json: Some(json.to_owned()), ..MigrationInput::default() })
    }

    /// V3-N3, verified: overrides and unscaled offsets are checked now.
    #[test]
    fn unscaled_offsets_and_overrides_are_checked() {
        let base = "[general]\nglobal_work_area_offset = { top = 40 }\n[bar]\nreserve_space = false\nheight = 32\n";
        assert!(warnings(base).is_empty());
        let w = warnings(&format!("{base}[[bar.overrides]]\nmonitors = [1]\nposition = \"bottom\"\n"));
        assert!(w.iter().any(|w| w.contains("bar.overrides[0]")), "{w:?}");
        let w = warnings("[layout]\nscale_with_dpi = false\n[general]\nglobal_work_area_offset = { top = 40 }\n[bar]\nreserve_space = false\nheight = 32\n");
        assert!(w.iter().any(|w| w.contains("physical pixels")), "{w:?}");
    }

    /// Rest of V3-N3 (Niedrig): the check takes the largest offset of all `[[monitors]]` entries,
    /// so one monitor with enough space hides the warning for every other one. Here the bar floats
    /// on both monitors; only the first keeps 40 px free, the second 0 px.
    /// FAILS: no warning.
    #[test]
    fn one_monitor_with_an_offset_hides_the_others() {
        let text = "[[monitors]]\nwork_area_offset = { top = 40 }\n[[monitors]]\nwork_area_offset = { top = 0 }\n\
                    [bar]\nreserve_space = false\nheight = 32\n";
        let w = warnings(text);
        assert!(!w.is_empty(), "the bar covers the top 32 px of the tiled windows on the second monitor: {w:?}");
    }

    /// V3-N5, verified: the cases of attempt 3 stay at the bottom.
    #[test]
    fn floating_bottom_bars_of_attempt_3_stay_at_the_bottom() {
        for (y, h) in [(1032, 32), (1052, 24), (1026, 50), (1030, 40), (1370, 50)] {
            let json = format!(r#"{{"position": {{"start": {{"x": 0, "y": {y}}}, "end": {{"x": 1920, "y": {h}}}}}}}"#);
            assert_eq!(komorebi_bar(&json).0.bar.position, BarPosition::Bottom, "y = {y}, height {h}");
        }
        let (cfg, _) = komorebi_bar(r#"{"position": {"start": {"x": 0, "y": 1080}, "end": {"x": 1920, "y": 30}}}"#);
        assert_eq!(cfg.bar.position, BarPosition::Top, "the top edge of a monitor below a 1080p one");
    }

    /// Rest of V3-N5 (Niedrig, Migration): a floating bottom bar whose start happens to be a
    /// common monitor height still becomes a top bar, e.g. a 24 px bar 6 px above the bottom of a
    /// 1080p monitor (y = 1050) or a 40 px bar 16 px above it (y = 1024).
    /// FAILS: top.
    #[test]
    fn floating_bottom_bar_starting_at_a_common_height_stays_at_the_bottom() {
        for (y, h) in [(1050, 24), (1024, 40), (1200, 24)] {
            let json = format!(r#"{{"position": {{"start": {{"x": 0, "y": {y}}}, "end": {{"x": 1920, "y": {h}}}}}}}"#);
            let (cfg, report) = komorebi_bar(&json);
            assert_eq!(cfg.bar.position, BarPosition::Bottom, "y = {y}, height {h}\n{}", report.to_markdown());
        }
    }
}

mod bar_part {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::time::{Duration, Instant};

    use tessera_bar::weather::{FetchPolicy, MIN_REFETCH};

    /// V3-N2, verified with the real `FetchPolicy::deferred`: a refresh one minute after a
    /// forecast keeps the regular next request (29 min later).
    #[test]
    fn a_refresh_shortly_after_a_forecast_keeps_the_regular_request() {
        let interval = Duration::from_secs(30 * 60);
        let t0 = Instant::now();
        let mut p = FetchPolicy::default();
        p.succeeded(t0);
        let t = t0 + Duration::from_secs(60);
        assert_eq!(p.deferred(t, interval), Some(Duration::from_secs(29 * 60)));
        // Also with a longer interval and a refresh just before five minutes.
        let t = t0 + MIN_REFETCH - Duration::from_secs(1);
        assert_eq!(p.deferred(t, Duration::from_secs(3600)), Some(Duration::from_secs(3600) - (t - t0)));
    }

    /// docs/bar.md: "A refresh that does not request again shows the last forecast and leaves the
    /// next regular request where it was." During a long backoff (third failure: 8 min) a refresh
    /// one minute after the failure moves the next request from 8 to 5 minutes after the failure
    /// (`wait` caps the backoff at `MIN_REFETCH`).
    /// FAILS: Some(4 min) instead of Some(7 min). (By design of V2-N4 a refresh may ask after five
    /// minutes; the new sentence in the documentation does not hold for this case.)
    #[test]
    fn a_refresh_during_a_long_backoff_keeps_the_next_retry() {
        let interval = Duration::from_secs(30 * 60);
        let t0 = Instant::now();
        let mut p = FetchPolicy::default();
        p.succeeded(t0);
        let mut t = t0 + interval;
        let mut after = Duration::ZERO;
        for _ in 0..3 {
            after = p.failed(t, interval).after;
            t += after;
        }
        let failed_at = t - after;
        assert_eq!(after, Duration::from_secs(8 * 60), "third failure: 8 minutes");
        let refresh = failed_at + Duration::from_secs(60);
        assert_eq!(p.deferred(refresh, interval), Some(Duration::from_secs(7 * 60)));
    }
}

mod poller_part {
    // Unit test inside `crates/bar/src/platform/poller.rs` (see the top of the file).
    use std::time::Duration;

    use crossbeam_channel::Sender;

    use super::*;

    /// A display whose read-back is slow: while the level set first is read back, the user turns
    /// the wheel on (`during_read`).
    struct SlowRead {
        level: u8,
        reads: usize,
        during_read: Option<(Sender<PollerMsg>, u8)>,
    }

    impl Probe for SlowRead {
        fn read(&mut self, interval: Duration) -> Reading {
            self.reads += 1;
            let level = self.level;
            // The second reading is the read-back after the first `SetLevel`.
            if self.reads == 2
                && let Some((tx, next)) = self.during_read.take()
            {
                tx.send(PollerMsg::SetLevel(next)).expect("the poller listens");
            }
            Reading::new(Some(SourceUpdate::Brightness(Some(level))), interval)
        }

        fn set_level(&mut self, percent: u8) {
            self.level = percent;
        }
    }

    /// Rest of V3-N1 (Niedrig): a level the user asks for while the previous one is being *read
    /// back* (WMI query) is still overtaken by that older reading: the UI shows 60 at once (as
    /// requested), then the read-back 55, then 60 again. The fix covers requests that arrive
    /// while a level is *set*.
    /// FAILS: posted [50, 55, 60] – the 55 arrives after 60 was requested.
    #[test]
    fn a_level_requested_during_the_read_back_is_not_undone() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut display = SlowRead { level: 50, reads: 0, during_read: Some((tx.clone(), 60)) };
        tx.send(PollerMsg::SetLevel(55)).expect("the poller listens");
        drop(tx);
        let mut posted = Vec::new();
        let job = PollJob { kind: PollKind::Brightness, interval: Duration::from_secs(5) };
        poll(&rx, &mut display, job, false, |update| posted.push(update));
        assert_eq!(display.level, 60);
        assert!(
            !posted.contains(&SourceUpdate::Brightness(Some(55))),
            "a reading older than the last request reached the UI: {posted:?}"
        );
    }
}
