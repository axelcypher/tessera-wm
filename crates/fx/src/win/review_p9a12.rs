//! Review tests of phase 9, attempt 12 (re-check of P9v11-N1 to N3), adopted from
//! `review-tests/phase-9-attempt-12.rs`; the sweep over the gap now checks the fix of P9v12-N1.
//!
//! - `Line::over_ms`: how long a line is "over" before the next one, swept over the gap between
//!   the last word and the next line (enhanced LRC without end stamp, and with an end stamp just
//!   before the next line).
//! - `lrc::show`: the over moment is a change point, and `over_ms` never lies after `end_ms`
//!   (music breaks and the linger are unchanged).
//! - Widgets: piece ids stay distinct across widgets and the line text keeps id 0.
//! - DirectWrite: a last word that starts a wrapped row falls back to its reading direction.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp
)]

use std::collections::HashMap;
use std::sync::Arc;

use tessera_config::widget::{LastWord, WallpaperWidget, WidgetKind};
use tessera_lyrics::lrc::{self, OVER_LEAD_MS, Shown};
use tessera_lyrics::{LyricsInfo, LyricsSource, LyricsStatus};

use crate::lyrics::{ShownText, TextRequest, query_of};
use crate::widgets::{WidgetPlan, Widgets};
use crate::win::text::TextRasterizer;

/// Milliseconds line 0 is shown and over before line 1 (enhanced LRC, last word at 10.5 s).
fn window(text: &str) -> Option<u64> {
    let l = lrc::parse(text).unwrap();
    let next = l.lines[1].start_ms;
    let over = l.lines[0].over_ms(Some(next))?;
    assert!(over <= l.lines[0].end_ms, "never later than the end");
    assert!(over >= l.lines[0].words.last().unwrap().start_ms, "every word sung");
    Some(next - over)
}

/// The window before the next line, by gap between the last word and the next line.
#[test]
fn over_window_by_gap() {
    let mut rows = Vec::new();
    for gap in [100u64, 300, 500, 599, 600, 601, 610, 650, 700, 850, 900, 2000] {
        let next = 10_500 + gap;
        let no_end = format!("[00:10.00]<00:10.00>one <00:10.50>two\n[{}]three", stamp(next));
        let end_20 = format!("[00:10.00]<00:10.00>one <00:10.50>two <{}>\n[{}]three", stamp(next - 20), stamp(next));
        rows.push((gap, window(&no_end), window(&end_20)));
    }
    // P9v12-N1: from a gap of twice the lead on, the line is over at least the lead before the
    // next one (earlier where it ends earlier: 600 ms after the last word without an end stamp),
    // also with an end stamp shortly before the next line; below that, after half of the last
    // word's time.
    let at = |g| rows.iter().find(|r| r.0 == g).unwrap();
    for gap in [500, 599, 600, 601, 610, 650, 700, 850] {
        assert_eq!((at(gap).1, at(gap).2), (Some(OVER_LEAD_MS), Some(OVER_LEAD_MS)), "gap {gap}: {rows:?}");
    }
    assert_eq!((at(900).1, at(2000).1, at(2000).2), (Some(300), Some(1_400), Some(OVER_LEAD_MS)), "{rows:?}");
    assert_eq!((at(100).1, at(300).1), (Some(50), Some(150)), "half of the last word's time");
}

fn stamp(ms: u64) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// `show` reports the over moment as a change point and the break after the linger is
/// unchanged.
#[test]
fn show_change_points_with_the_lead() {
    let l = lrc::parse("[00:10.00]<00:10.00>one <00:11.00>two <00:12.00>\n[00:12.00]three\n[00:30.00]four").unwrap();
    assert_eq!(lrc::show(&l, 11_000).1, Some(11_750));
    assert_eq!(lrc::show(&l, 11_750), (Shown::Line { index: 0, words: 2 }, Some(12_000)));
    // Line 1: no lead (the last line before a break), break after end + linger.
    let end = l.lines[1].end_ms;
    assert_eq!(l.lines[1].over_ms(Some(30_000)), Some(end));
    assert_eq!(lrc::show(&l, end + lrc::LINGER_MS).0, Shown::Break);
}

fn info(line: &str, over: bool) -> Option<LyricsInfo> {
    Some(LyricsInfo {
        title: "Song".into(),
        artist: "Band".into(),
        album: String::new(),
        playing: true,
        status: LyricsStatus::Ready { source: LyricsSource::Cache, estimated: false, music: false },
        sung: line.into(),
        line: line.into(),
        over,
        next: String::new(),
    })
}

/// Two widgets of the same query on one surface: their pieces get different ids; the lines
/// keep id 0.
#[test]
fn piece_ids_differ_across_widgets() {
    let w = WallpaperWidget { kind: WidgetKind::Lyrics, last_word: LastWord::BreakOff, ..WallpaperWidget::default() };
    let q = query_of(&w);
    let w = Arc::new(w);
    let plans = [0, 1].map(|m| WidgetPlan {
        index: m,
        monitor: m,
        area: [1920.0 * m as f32, 0.0, 1920.0, 1080.0],
        scale: 1.0,
        widget: Arc::clone(&w),
    });
    let mut widgets = Widgets::default();
    widgets.sync(&plans);
    let mut infos = HashMap::new();
    infos.insert(q.clone(), info("go go", false));
    widgets.set_lyrics(&infos);
    infos.insert(q, info("go go", true));
    widgets.set_lyrics(&infos);
    let ids: Vec<u64> = widgets.pieces().map(|(_, t)| t.piece).collect();
    assert_eq!(ids, vec![1, 2]);
    assert!(widgets.texts().all(|(_, t)| t.piece == 0));
}

/// A last word that starts a wrapped row: the space before it ends the row above, so the
/// side comes from its reading direction (left in left-to-right text, right in right-to-left).
#[test]
fn a_word_starting_a_wrapped_row_falls_back_to_its_direction() {
    let r = TextRasterizer::new().unwrap();
    let w = WallpaperWidget { kind: WidgetKind::Lyrics, shadow: false, ..WallpaperWidget::default() };
    let plan = WidgetPlan { index: 0, monitor: 0, area: [0.0, 0.0, 1920.0, 1080.0], scale: 1.0, widget: Arc::new(w) };
    for (line, rtl) in [
        ("wwwwwwww wwwwwwww", false),
        (
            "\u{05e9}\u{05dc}\u{05d5}\u{05dd}\u{05e9}\u{05dc}\u{05d5}\u{05dd} \u{05e9}\u{05dc}\u{05d5}\u{05dd}\u{05e9}\u{05dc}\u{05d5}\u{05dd}",
            true,
        ),
    ] {
        let start = crate::lyrics::last_word_start(line).unwrap();
        let mut request = TextRequest::of(&plan, &ShownText { from: start, ..ShownText::whole(line.into(), false) });
        let mut whole = TextRequest::of(&plan, &ShownText::whole(line.into(), false));
        // About one word wide: the last word wraps.
        let single =
            r.render(&TextRequest::of(&plan, &ShownText::whole(line[start..].into(), false))).unwrap().unwrap();
        let width = single.width as f32 * 0.8;
        request.layout.max_width = width;
        whole.layout.max_width = width;
        let all = r.render(&whole).unwrap().unwrap();
        assert_eq!(all.lines, 2, "{line}: wraps onto two rows");
        let piece = r.render(&request).unwrap().unwrap();
        let pivot = piece.pivot.unwrap();
        let centre = piece.at[0] + piece.width as f32 / 2.0;
        assert_eq!(pivot.rtl, rtl, "{line}: {pivot:?}");
        assert_eq!(pivot.point[0] > centre, rtl, "{line}: {pivot:?} {piece:?}");
    }
}
