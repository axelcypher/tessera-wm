// Review phase 4, attempt 9 (addendum: the `lyrics` widget).
//
// To run: create `crates/bar/tests/review_p4v9.rs` with
//
//     #![allow(clippy::unwrap_used)]
//     include!("../../../review-tests/phase-4-attempt-9.rs");
//
// and run `cargo test -p tessera-bar --test review_p4v9`.
//
// Expected at the time of the review (debug build):
// * `p4v9_tiny_playback_rate_does_not_panic` FAILS (P4v9-N1).
// * `p4v9_huge_time_stamp_does_not_overflow` FAILS (P4v9-N2; in release the sum wraps silently).
// * the others pass (`p4v9_a_length_change_is_a_new_track` documents P4v9-N3).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use tessera_bar::lyrics::lrc::{self, Shown};
use tessera_bar::lyrics::store::{Cached, LyricsStore};
use tessera_bar::lyrics::{Clock, Engine, LyricsQuery, Snapshot, Track};
use tessera_bar::widget::keep_tail;

/// A small deterministic generator (xorshift64*).
struct P4v9Rng(u64);

impl P4v9Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

#[derive(Default)]
struct P4v9Store {
    cache: RefCell<HashMap<String, Cached>>,
}

impl LyricsStore for P4v9Store {
    fn local(&self, _dir: &Path, _track: &Track) -> Option<String> {
        None
    }
    fn cached(&self, track: &Track) -> Option<Cached> {
        self.cache.borrow().get(&format!("{}|{:?}", track.title, track.duration_ms)).cloned()
    }
    fn store(&self, track: &Track, entry: &Cached) {
        self.cache.borrow_mut().insert(format!("{}|{:?}", track.title, track.duration_ms), entry.clone());
    }
}

/// A positive, finite but tiny playback rate (as a foreign player may report it) must not end
/// the bar: `Clock::when` turns it into a `Duration` of more than `u64::MAX` seconds.
#[test]
fn p4v9_tiny_playback_rate_does_not_panic() {
    let t0 = Instant::now();
    let result = std::panic::catch_unwind(|| {
        let mut c = Clock::default();
        c.sync(0, true, 1e-20, t0);
        c.when(1_000, t0)
    });
    assert!(result.is_ok(), "Clock::when panics for rate 1e-20");
}

/// An absurd but parseable time stamp (from a broken file or a broken LRCLIB entry) must not
/// overflow the end of the estimated line.
#[test]
fn p4v9_huge_time_stamp_does_not_overflow() {
    let result = std::panic::catch_unwind(|| lrc::parse("[307445734561825:51.10]x"));
    assert!(result.is_ok(), "start_ms + span overflows");
}

/// Random LRC made of typical fragments: parsing never panics, and `show` keeps its promises
/// (at least one word, a valid index, the next change strictly later).
#[test]
fn p4v9_random_lrc_keeps_the_invariants() {
    const PARTS: [&str; 14] = [
        "[00:01.00]", "[00:01.00]", "[01:02.50]", "[00:30]", "[offset:+300]", "[ar:x]", "<00:01.20>", "<00:00.50>",
        "<00:40.00>", "Hello ", "world", " 君の", "\n", "\n",
    ];
    let mut rng = P4v9Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..400 {
        let text: String = (0..rng.below(30)).map(|_| PARTS[rng.below(PARTS.len() as u64) as usize]).collect();
        let Some(l) = lrc::parse(&text) else { continue };
        for _ in 0..20 {
            let pos = rng.below(90_000);
            let (shown, next) = lrc::show(&l, pos);
            if let Shown::Line { index, words } = shown {
                let line = &l.lines[index];
                assert!(words >= 1 && words <= line.words.len(), "{text:?} at {pos}");
            }
            assert!(next.is_none_or(|n| n > pos), "{text:?} at {pos}: next {next:?}");
        }
    }
}

/// Documents P4v9-N3: the length is part of the track's identity, so a player that reports the
/// length late (or a timeline that changes before the properties) starts a second lookup of the
/// same song.
#[test]
fn p4v9_a_length_change_is_a_new_track() {
    let store = P4v9Store::default();
    let mut e = Engine::new(vec![LyricsQuery { offset_ms: 0, dir: None, online: true }]);
    let t0 = Instant::now();
    let track = |d| Track { title: "Song".into(), artist: "Band".into(), album: String::new(), duration_ms: d };
    let snap = |d| Snapshot { track: Some(track(d)), position_ms: 0, playing: true, rate: 1.0 };
    assert!(e.observe(&snap(None), t0, &store).is_some());
    assert!(e.observe(&snap(Some(200_000)), t0 + Duration::from_millis(500), &store).is_some(), "second request");
}

/// A pause freezes and `next_change` never lies in the past, also with offsets.
#[test]
fn p4v9_next_change_is_never_in_the_past() {
    let store = P4v9Store::default();
    let t = Track { title: "S".into(), artist: String::new(), album: String::new(), duration_ms: None };
    store.store(&t, &Cached::Synced("[00:01.00]a b c\n[00:04.00]d e\n[00:20.00]f".into()));
    let queries = vec![
        LyricsQuery { offset_ms: -10_000, dir: None, online: false },
        LyricsQuery { offset_ms: 0, dir: None, online: false },
        LyricsQuery { offset_ms: 10_000, dir: None, online: false },
    ];
    let mut e = Engine::new(queries);
    let t0 = Instant::now();
    for step in 0..60u64 {
        let now = t0 + Duration::from_millis(step * 500);
        let snapshot = Snapshot { track: Some(t.clone()), position_ms: step * 500, playing: step % 13 != 0, rate: 1.0 };
        e.observe(&snapshot, now, &store);
        if let Some(next) = e.next_change(now) {
            assert!(next >= now, "step {step}");
        }
        assert_eq!(e.infos(now).len(), 3);
    }
}

/// `keep_tail` keeps the newest words and never exceeds the limit.
#[test]
fn p4v9_keep_tail() {
    assert_eq!(keep_tail("short", 10), "short");
    let tail = keep_tail("one two three four five", 10);
    assert!(tail.starts_with('\u{2026}') && tail.ends_with("five"), "{tail}");
    assert!(tail.chars().count() <= 10, "{tail}");
    assert_eq!(keep_tail("abc", 0), "");
    assert!(keep_tail("君の名は君の名は", 4).ends_with("名は"));
}
