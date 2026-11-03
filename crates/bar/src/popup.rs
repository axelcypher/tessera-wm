//! The content of the popups (flyouts) the bar opens next to a widget: the calendar of a clock
//! and the slider of a level (volume, microphone, brightness).
//!
//! A popup is described as a [`PopupScene`]: its size, the drawing operations (the same
//! [`Op`]s the bar uses) and the clickable areas. The Windows layer only shows the scene in a
//! popup window, turns clicks into [`PopupHit`]s and applies what they mean, so everything the
//! user sees and every click is decided (and tested) here.
//!
//! All lengths are DIPs, derived from the bar's font size.

use chrono::{Datelike, Duration as Days, NaiveDate, Weekday};
use tessera_config::bar::WeekStart;
use tessera_core::{Color, Rect};

use crate::scene::{Align, Op, RectF, highlight_color};
use crate::widget::{Level, icons, volume_icon};

/// Colours and size of a popup (from the bar's configuration).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopupStyle {
    /// Text size.
    pub font_size: f32,
    /// Text colour.
    pub foreground: Color,
    /// Popup background (opaque enough to read).
    pub background: Color,
    /// Highlights (today, the filled part of a slider).
    pub accent: Color,
    /// De-emphasised text (weekday names, days of other months).
    pub muted: Color,
    /// Border colour.
    pub border: Color,
    /// Corner radius.
    pub radius: f32,
}

impl PopupStyle {
    /// The style for a bar: its colours, with the background made at least 95 % opaque.
    #[must_use]
    pub fn from_bar(bar: &tessera_config::BarConfig) -> Self {
        let size = if bar.font_size.is_finite() { bar.font_size.clamp(8.0, 24.0) } else { 13.0 };
        Self {
            font_size: size,
            foreground: bar.foreground,
            background: bar.background.with_alpha(bar.background.a.max(0xF2)),
            accent: bar.accent,
            muted: bar.muted,
            border: bar.border_color,
            radius: 8.0,
        }
    }
}

/// A clickable area of a popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PopupHit {
    /// Calendar: show the previous month.
    PreviousMonth,
    /// Calendar: show the next month.
    NextMonth,
    /// Calendar: show the current month.
    Today,
    /// Slider: the track (the value follows the x coordinate).
    Track,
    /// Slider: the mute button.
    Mute,
}

/// What a popup shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PopupScene {
    /// Width (DIPs).
    pub width: f32,
    /// Height (DIPs).
    pub height: f32,
    /// Drawing operations, in order.
    pub ops: Vec<Op>,
    /// Clickable areas.
    pub hits: Vec<(RectF, PopupHit)>,
}

impl PopupScene {
    /// The area under `(x, y)`.
    #[must_use]
    pub fn hit(&self, x: f32, y: f32) -> Option<(RectF, PopupHit)> {
        self.hits.iter().copied().find(|(r, _)| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
    }
}

fn frame(width: f32, height: f32, style: &PopupStyle) -> Vec<Op> {
    let rect = RectF::new(0.0, 0.0, width, height);
    vec![
        Op::Fill { rect, radius: style.radius, color: style.background },
        Op::Stroke {
            rect: rect.inset(0.5, 0.5),
            radius: (style.radius - 0.5).max(0.0),
            width: 1.0,
            color: style.border,
        },
    ]
}

fn label(rect: RectF, text: impl Into<String>, color: Color, size: f32, align: Align) -> Op {
    Op::Label { rect, text: text.into(), color, size, bold: false, icon: false, align }
}

// ---------------------------------------------------------------------------------------------
// Calendar
// ---------------------------------------------------------------------------------------------

const fn first_weekday(start: WeekStart) -> Weekday {
    match start {
        WeekStart::Monday => Weekday::Mon,
        WeekStart::Sunday => Weekday::Sun,
        WeekStart::Saturday => Weekday::Sat,
    }
}

/// The weeks shown for a month: every week that contains a day of the month, as the dates of
/// its seven days (days of the neighbouring months included), starting on `start`.
#[must_use]
pub fn month_weeks(year: i32, month: u32, start: WeekStart) -> Vec<[NaiveDate; 7]> {
    let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else { return Vec::new() };
    let offset = (7 + first.weekday().num_days_from_monday() - first_weekday(start).num_days_from_monday()) % 7;
    let mut day = first - Days::days(i64::from(offset));
    let mut weeks = Vec::new();
    loop {
        let week: [NaiveDate; 7] = std::array::from_fn(|i| day + Days::days(i64::try_from(i).unwrap_or(0)));
        if !week.iter().any(|d| d.month() == month && d.year() == year) {
            break;
        }
        weeks.push(week);
        day += Days::days(7);
    }
    weeks
}

/// Two-letter names of the weekdays in display order.
#[must_use]
pub fn weekday_names(start: WeekStart) -> [&'static str; 7] {
    const NAMES: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    let first = first_weekday(start).num_days_from_monday() as usize;
    std::array::from_fn(|i| NAMES[(first + i) % 7])
}

/// The calendar popup of a clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    year: i32,
    month: u32,
    today: NaiveDate,
    week_start: WeekStart,
    week_numbers: bool,
}

impl Calendar {
    /// A calendar showing the month of `today`.
    #[must_use]
    pub fn new(today: NaiveDate, week_start: WeekStart, week_numbers: bool) -> Self {
        Self { year: today.year(), month: today.month(), today, week_start, week_numbers }
    }

    /// The month shown (year, month 1–12).
    #[must_use]
    pub const fn month(&self) -> (i32, u32) {
        (self.year, self.month)
    }

    /// Moves the shown month by `months`.
    pub fn shift(&mut self, months: i32) {
        let index = self.year * 12 + i32::try_from(self.month).unwrap_or(1) - 1 + months;
        self.year = index.div_euclid(12);
        self.month = u32::try_from(index.rem_euclid(12)).unwrap_or(0) + 1;
    }

    /// Updates "today" (the popup stays open over midnight). Returns whether it changed.
    pub fn set_today(&mut self, today: NaiveDate) -> bool {
        std::mem::replace(&mut self.today, today) != today
    }

    /// Applies a click. Returns whether the calendar changed.
    pub fn click(&mut self, hit: PopupHit) -> bool {
        let before = (self.year, self.month);
        match hit {
            PopupHit::PreviousMonth => self.shift(-1),
            PopupHit::NextMonth => self.shift(1),
            PopupHit::Today => (self.year, self.month) = (self.today.year(), self.today.month()),
            PopupHit::Track | PopupHit::Mute => {}
        }
        before != (self.year, self.month)
    }

    /// The scene of the calendar.
    #[must_use]
    pub fn scene(&self, style: &PopupStyle) -> PopupScene {
        let f = style.font_size;
        let pad = (f * 0.8).round();
        let cell = (f * 2.3).round();
        let head = cell;
        let names_h = (f * 1.8).round();
        let cols = if self.week_numbers { 8.0 } else { 7.0 };
        let weeks = month_weeks(self.year, self.month, self.week_start);
        #[allow(clippy::cast_precision_loss)]
        let rows = weeks.len() as f32;
        let width = 2.0 * pad + cols * cell;
        let height = 2.0 * pad + head + names_h + rows * cell;
        let mut ops = frame(width, height, style);
        let mut hits = Vec::new();
        // Header: ‹ Month Year ›
        let prev = RectF::new(pad, pad, cell, head);
        let next = RectF::new(width - pad - cell, pad, cell, head);
        let title = RectF::new(prev.right(), pad, next.x - prev.right(), head);
        ops.push(label(prev, "\u{2039}", style.foreground, f * 1.3, Align::Center));
        ops.push(label(next, "\u{203A}", style.foreground, f * 1.3, Align::Center));
        let month_name = NaiveDate::from_ymd_opt(self.year, self.month, 1)
            .map_or_else(String::new, |d| d.format("%B %Y").to_string());
        ops.push(Op::Label {
            rect: title,
            text: month_name,
            color: style.foreground,
            size: f,
            bold: true,
            icon: false,
            align: Align::Center,
        });
        hits.extend([(prev, PopupHit::PreviousMonth), (next, PopupHit::NextMonth), (title, PopupHit::Today)]);
        // Weekday names (and the week number column).
        let x0 = pad + if self.week_numbers { cell } else { 0.0 };
        let names_y = pad + head;
        if self.week_numbers {
            ops.push(label(RectF::new(pad, names_y, cell, names_h), "Wk", style.muted, f * 0.85, Align::Center));
        }
        for (i, name) in weekday_names(self.week_start).iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let x = x0 + i as f32 * cell;
            ops.push(label(RectF::new(x, names_y, cell, names_h), *name, style.muted, f * 0.85, Align::Center));
        }
        // Days.
        let highlight = highlight_color(style.accent);
        for (r, week) in weeks.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = names_y + names_h + r as f32 * cell;
            if self.week_numbers {
                // The ISO week of the row's Thursday is the row's week (also for Sunday starts).
                let thursday = week.iter().find(|d| d.weekday() == Weekday::Thu).copied().unwrap_or(week[0]);
                let n = thursday.iso_week().week().to_string();
                ops.push(label(RectF::new(pad, y, cell, cell), n, style.muted, f * 0.85, Align::Center));
            }
            for (c, day) in week.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let rect = RectF::new(x0 + c as f32 * cell, y, cell, cell);
                let in_month = day.month() == self.month;
                if *day == self.today && in_month {
                    let mark = rect.inset(2.0, 2.0);
                    ops.push(Op::Fill { rect: mark, radius: mark.width / 2.0, color: highlight });
                    ops.push(Op::Label {
                        rect,
                        text: day.day().to_string(),
                        color: style.accent,
                        size: f,
                        bold: true,
                        icon: false,
                        align: Align::Center,
                    });
                } else {
                    let color = if in_month { style.foreground } else { style.muted.with_alpha(style.muted.a / 2) };
                    ops.push(label(rect, day.day().to_string(), color, f, Align::Center));
                }
            }
        }
        PopupScene { width, height, ops, hits }
    }
}

// ---------------------------------------------------------------------------------------------
// Level slider
// ---------------------------------------------------------------------------------------------

/// The slider popup of a level (volume, microphone, brightness).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slider {
    /// The level.
    pub level: Level,
    /// The current value in percent (`None`: unknown, e.g. no device).
    pub value: Option<u8>,
    /// The level is muted.
    pub muted: bool,
    /// Percentage points per mouse wheel notch (the widget's `step`, see [`Level::step`]).
    pub step: u8,
}

impl Slider {
    /// A slider for `level` showing `reading` (value and muted state), stepping by the widget's
    /// configured `step`.
    #[must_use]
    pub fn new(level: Level, reading: Option<(u8, bool)>, step: Option<u8>) -> Self {
        Self { level, value: reading.map(|r| r.0), muted: reading.is_some_and(|r| r.1), step: level.step(step) }
    }

    /// Shows a new reading of the source; returns whether anything changed.
    pub fn set_reading(&mut self, reading: Option<(u8, bool)>) -> bool {
        let (value, muted) = (reading.map(|r| r.0), reading.is_some_and(|r| r.1));
        let changed = (self.value, self.muted) != (value, muted);
        self.value = value;
        self.muted = muted;
        changed
    }

    /// The value after one wheel notch up or down: the widget's step (like scrolling over the
    /// widget, V2-N12). `None` while the value is unknown, so that the wheel never jumps to 0.
    #[must_use]
    pub fn wheel(&self, up: bool) -> Option<u8> {
        let current = i16::from(self.value?);
        let step = i16::from(self.step.max(1));
        let value = (current + if up { step } else { -step }).clamp(0, 100);
        u8::try_from(value).ok()
    }
    /// The title shown above the track.
    #[must_use]
    pub const fn title(&self) -> &'static str {
        match self.level {
            Level::Volume => "Volume",
            Level::Microphone => "Microphone",
            Level::Brightness => "Brightness",
        }
    }

    /// Whether the level has a mute button.
    #[must_use]
    pub const fn can_mute(&self) -> bool {
        !matches!(self.level, Level::Brightness)
    }

    /// The value at `x` on the track `track` (0–100).
    #[must_use]
    pub fn value_at(track: RectF, x: f32) -> u8 {
        if track.width <= 0.0 || !x.is_finite() {
            return 0;
        }
        let ratio = ((x - track.x) / track.width).clamp(0.0, 1.0);
        // In 0..=100; the cast cannot truncate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let v = (ratio * 100.0).round() as u8;
        v
    }

    /// The scene of the slider.
    #[must_use]
    pub fn scene(&self, style: &PopupStyle) -> PopupScene {
        let f = style.font_size;
        let pad = (f * 0.9).round();
        let title_h = (f * 1.7).round();
        let row = (f * 2.4).round();
        let width = (f * 20.0).round();
        let height = 2.0 * pad + title_h + row;
        let mut ops = frame(width, height, style);
        let mut hits = Vec::new();
        let title = RectF::new(pad, pad, width - 2.0 * pad, title_h);
        ops.push(label(title, self.title(), style.foreground, f, Align::Leading));
        let value = self.value.map_or_else(|| "\u{2013}".to_owned(), |v| format!("{v}%"));
        ops.push(label(title, value, style.muted, f, Align::Trailing));
        let y = pad + title_h;
        let mut x = pad;
        if self.can_mute() {
            let button = RectF::new(pad, y, row, row);
            let icon = if self.level == Level::Microphone {
                if self.muted { icons::MICROPHONE_OFF } else { icons::MICROPHONE }
            } else {
                volume_icon(self.value.unwrap_or(0), self.muted)
            };
            let color = if self.muted { style.muted } else { style.foreground };
            ops.push(Op::Label {
                rect: button,
                text: icon.to_owned(),
                color,
                size: f * 1.2,
                bold: false,
                icon: true,
                align: Align::Center,
            });
            hits.push((button, PopupHit::Mute));
            x = button.right() + pad * 0.5;
        }
        // The track spans the rest of the row; the knob's radius is kept free at both ends.
        let knob = (f * 1.1).round();
        let area = RectF::new(x, y, width - pad - x, row);
        let track = RectF::new(area.x + knob / 2.0, y + row / 2.0 - 2.0, area.width - knob, 4.0);
        let fill = if self.muted { style.muted } else { style.accent };
        ops.push(Op::Fill { rect: track, radius: 2.0, color: style.muted.with_alpha(style.muted.a / 2) });
        if let Some(v) = self.value {
            let w = track.width * f32::from(v) / 100.0;
            ops.push(Op::Fill { rect: RectF::new(track.x, track.y, w, track.height), radius: 2.0, color: fill });
            let knob_rect = RectF::new(track.x + w - knob / 2.0, y + (row - knob) / 2.0, knob, knob);
            ops.push(Op::Fill { rect: knob_rect, radius: knob / 2.0, color: fill });
        }
        // The whole row is grabbable; values are measured on the track.
        hits.push((RectF::new(area.x, y, area.width, row), PopupHit::Track));
        PopupScene { width, height, ops, hits }
    }

    /// The track of a scene (to convert x coordinates with [`Slider::value_at`]).
    #[must_use]
    pub fn track(scene: &PopupScene) -> Option<RectF> {
        let (area, _) = scene.hits.iter().find(|(_, h)| *h == PopupHit::Track)?;
        let knob = (area.height / 2.4 * 1.1).round();
        Some(RectF::new(area.x + knob / 2.0, area.y, area.width - knob, area.height))
    }
}

/// Where a popup of `width × height` physical pixels goes: centred under (top bar, `below`) or
/// above (bottom bar) the widget `anchor`, `gap` pixels away from the bar `bar`, and moved
/// inside `monitor` when it would stick out.
#[must_use]
pub fn place(anchor: Rect, (width, height): (i32, i32), bar: Rect, monitor: Rect, below: bool, gap: i32) -> Rect {
    let width = width.clamp(1, monitor.width.max(1));
    let height = height.clamp(1, monitor.height.max(1));
    let x = anchor.x + anchor.width / 2 - width / 2;
    let x = x.clamp(monitor.x, (monitor.right() - width).max(monitor.x));
    let y = if below { bar.bottom() + gap } else { bar.y - gap - height };
    let y = y.clamp(monitor.y, (monitor.bottom() - height).max(monitor.y));
    Rect::new(x, y, width, height)
}

/// The popup of a widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Popup {
    /// A clock's calendar.
    Calendar(Calendar),
    /// A level slider.
    Slider(Slider),
}

impl Popup {
    /// The scene.
    #[must_use]
    pub fn scene(&self, style: &PopupStyle) -> PopupScene {
        match self {
            Self::Calendar(c) => c.scene(style),
            Self::Slider(s) => s.scene(style),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> PopupStyle {
        PopupStyle::from_bar(&tessera_config::BarConfig::default())
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn month_grids() {
        // October 2026 starts on a Thursday and has 31 days.
        let weeks = month_weeks(2026, 10, WeekStart::Monday);
        assert_eq!(weeks.len(), 5);
        assert_eq!(weeks[0][0], date(2026, 9, 28));
        assert_eq!(weeks[0][3], date(2026, 10, 1));
        assert_eq!(weeks[4][6], date(2026, 11, 1));
        let sunday = month_weeks(2026, 10, WeekStart::Sunday);
        assert_eq!(sunday[0][0], date(2026, 9, 27));
        assert_eq!(sunday[0][4], date(2026, 10, 1));
        // February 2021 starts on a Monday and fills exactly four weeks.
        assert_eq!(month_weeks(2021, 2, WeekStart::Monday).len(), 4);
        // August 2026 needs six weeks with Monday starts (starts on a Saturday, 31 days).
        assert_eq!(month_weeks(2026, 8, WeekStart::Monday).len(), 6);
        assert!(month_weeks(2026, 13, WeekStart::Monday).is_empty());
        assert_eq!(weekday_names(WeekStart::Sunday)[0], "Su");
        assert_eq!(weekday_names(WeekStart::Saturday)[1], "Su");
    }

    #[test]
    fn calendar_navigation() {
        let mut c = Calendar::new(date(2026, 1, 15), WeekStart::Monday, false);
        assert!(c.click(PopupHit::PreviousMonth));
        assert_eq!(c.month(), (2025, 12));
        c.shift(13);
        assert_eq!(c.month(), (2027, 1));
        assert!(c.click(PopupHit::Today));
        assert_eq!(c.month(), (2026, 1));
        assert!(!c.click(PopupHit::Today), "already there");
        assert!(c.set_today(date(2026, 1, 16)));
        assert!(!c.set_today(date(2026, 1, 16)));
    }

    #[test]
    fn calendar_scene() {
        let c = Calendar::new(date(2026, 10, 14), WeekStart::Monday, true);
        let s = c.scene(&style());
        assert!(s.width > 0.0 && s.height > 0.0);
        let texts: Vec<&str> = s
            .ops
            .iter()
            .filter_map(|o| match o {
                Op::Label { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"October 2026"));
        assert!(texts.contains(&"Wk") && texts.contains(&"41"), "ISO week 41: {texts:?}");
        // Today is bold and in the accent colour.
        assert!(s.ops.iter().any(
            |o| matches!(o, Op::Label { text, bold: true, color, .. } if text == "14" && *color == style().accent)
        ));
        // The header arrows are clickable.
        let (prev, _) = s.hits[0];
        assert_eq!(s.hit(prev.x + 1.0, prev.y + 1.0).map(|h| h.1), Some(PopupHit::PreviousMonth));
        assert_eq!(s.hit(-1.0, 0.0), None);
        // Every operation lies inside the popup.
        for op in &s.ops {
            let r = match op {
                Op::Fill { rect, .. }
                | Op::Stroke { rect, .. }
                | Op::Label { rect, .. }
                | Op::Text { rect, .. }
                | Op::Image { rect, .. } => rect,
            };
            assert!(r.x >= 0.0 && r.right() <= s.width + 0.01 && r.bottom() <= s.height + 0.01, "{op:?}");
        }
    }

    #[test]
    fn popups_are_placed_next_to_their_widget_inside_the_monitor() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        let bar = Rect::new(0, 0, 1920, 32);
        let widget = Rect::new(900, 0, 120, 32);
        assert_eq!(place(widget, (300, 200), bar, monitor, true, 6), Rect::new(810, 38, 300, 200));
        // At the right edge the popup is moved left; at the bottom it opens upwards.
        let right = Rect::new(1880, 1048, 40, 32);
        let bottom = Rect::new(0, 1048, 1920, 32);
        assert_eq!(place(right, (300, 200), bottom, monitor, false, 6), Rect::new(1620, 842, 300, 200));
        // Larger than the monitor: clamped.
        assert_eq!(place(widget, (5000, 5000), bar, monitor, true, 6), Rect::new(0, 0, 1920, 1080));
    }

    #[test]
    fn slider_scene_and_values() {
        let slider = Slider::new(Level::Volume, Some((40, false)), None);
        let s = slider.scene(&style());
        let track = Slider::track(&s).unwrap();
        assert_eq!(Slider::value_at(track, track.x), 0);
        assert_eq!(Slider::value_at(track, track.right()), 100);
        assert_eq!(Slider::value_at(track, track.x + track.width * 0.4), 40);
        assert_eq!(Slider::value_at(track, -1000.0), 0);
        assert_eq!(Slider::value_at(track, f32::NAN), 0);
        let (mute, hit) = s.hits[0];
        assert_eq!(hit, PopupHit::Mute);
        assert_eq!(s.hit(mute.x + 1.0, mute.y + 1.0).map(|h| h.1), Some(PopupHit::Mute));
        assert!(s.ops.iter().any(|o| matches!(o, Op::Label { text, .. } if text == "40%")));
        // Brightness has no mute button; an unknown value draws no knob.
        let b = Slider::new(Level::Brightness, None, None).scene(&style());
        assert!(b.hits.iter().all(|(_, h)| *h == PopupHit::Track));
        assert!(b.ops.iter().any(|o| matches!(o, Op::Label { text, .. } if text == "\u{2013}")));
    }

    /// V2-N12: the wheel over the slider steps by the widget's `step` and does nothing while
    /// the value is unknown.
    #[test]
    fn slider_wheel_uses_the_step() {
        let mut s = Slider::new(Level::Volume, Some((40, false)), Some(5));
        assert_eq!((s.wheel(true), s.wheel(false)), (Some(45), Some(35)));
        assert_eq!(Slider::new(Level::Volume, Some((40, false)), None).wheel(true), Some(42), "default step 2");
        assert_eq!(Slider::new(Level::Brightness, Some((98, false)), None).wheel(true), Some(100), "clamped");
        assert_eq!(Slider::new(Level::Brightness, Some((3, false)), Some(0)).wheel(false), Some(2), "step at least 1");
        assert_eq!(Slider::new(Level::Volume, None, Some(5)).wheel(true), None);
        assert!(s.set_reading(Some((50, true))));
        assert!(!s.set_reading(Some((50, true))), "unchanged");
        assert_eq!((s.value, s.muted, s.step), (Some(50), true, 5), "the step is kept");
    }
}
