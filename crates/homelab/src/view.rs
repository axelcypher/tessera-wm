//! What a tile shows: its figures turned into lines of a value and a label, with a tone and an
//! optional bar, in German or English.
//!
//! Every tile has the same parts: an icon at the top left (and a short hint at the top right,
//! such as nodes that are not ready), one or two columns of [`Metric`]s, and its name at the
//! bottom. Bars and percent values turn yellow from `warn_at` and red from `critical_at` on;
//! counts of things that are not fine (overdue, down, unhealthy) are yellow or red themselves.

use chrono::{DateTime, Datelike, Duration, Local, Utc};

use crate::data::{Apps, Backups, Cluster, Endpoints, Host, Job, Stacks, Storage, TileData};

/// The language of the labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    /// German.
    De,
    /// English.
    #[default]
    En,
}

/// How a value or bar is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tone {
    /// The normal text colour.
    #[default]
    Normal,
    /// The secondary colour (labels, missing values).
    Muted,
    /// Yellow: above `warn_at`, or something that needs a look.
    Warn,
    /// Red: above `critical_at`, failed, down.
    Critical,
}

/// The icon at the top left of a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// A hexagon with a hub: a cluster.
    Cluster,
    /// Two stacked boxes: a host.
    Server,
    /// A clock: scheduled jobs.
    Clock,
    /// An archive box: backups.
    Archive,
    /// A pulse line: monitoring.
    Pulse,
    /// A branch: GitOps.
    Branch,
    /// A cube: container stacks.
    Stack,
}

/// One line of a tile: a value, its label after it and an optional bar below.
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    /// The value (`23 %`, `41 GiB`, `15:30`).
    pub value: String,
    /// The label (`CPU`, `/data`, a job's name).
    pub label: String,
    /// The colour of the value (and of the bar).
    pub tone: Tone,
    /// The colour of the label.
    pub label_tone: Tone,
    /// A bar below, filled to this fraction (0–1).
    pub bar: Option<f32>,
}

impl Metric {
    fn new(value: impl Into<String>, label: impl Into<String>, tone: Tone) -> Self {
        Self { value: value.into(), label: label.into(), tone, label_tone: Tone::Muted, bar: None }
    }

    fn bar(mut self, fraction: f64) -> Self {
        self.bar = Some((fraction / 100.0).clamp(0.0, 1.0) as f32);
        self
    }

    /// The label in the tone of the value (a job that failed, an endpoint that is down).
    fn same_tone(mut self) -> Self {
        self.label_tone = if self.tone == Tone::Normal { Tone::Muted } else { self.tone };
        self
    }
}

/// What one tile shows.
#[derive(Debug, Clone, PartialEq)]
pub struct TileView {
    /// The icon at the top left.
    pub icon: Icon,
    /// A short hint at the top right.
    pub hint: Option<(String, Tone)>,
    /// One or two columns of lines (two columns share the width equally).
    pub columns: Vec<Vec<Metric>>,
    /// The name at the bottom.
    pub name: String,
}

/// The thresholds of the tones, percent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    /// Yellow from here on.
    pub warn_at: f64,
    /// Red from here on.
    pub critical_at: f64,
}

impl Default for Levels {
    fn default() -> Self {
        Self { warn_at: 85.0, critical_at: 95.0 }
    }
}

impl Levels {
    /// The tone of a load in percent, rounded to whole percent like the tile shows it (84.6 %
    /// reads "85 %" and is yellow from `warn_at = 85` on).
    #[must_use]
    pub fn tone(&self, percent: f64) -> Tone {
        let percent = percent.round();
        if percent >= self.critical_at {
            Tone::Critical
        } else if percent >= self.warn_at {
            Tone::Warn
        } else {
            Tone::Normal
        }
    }
}

/// Labels in both languages.
struct Words {
    free: &'static str,
    on_schedule: &'static str,
    overdue: &'static str,
    last_ok: &'static str,
    fullest: &'static str,
    warnings: &'static str,
    undocumented: &'static str,
    avg: &'static str,
    down: &'static str,
    synced: &'static str,
    healthy: &'static str,
    running: &'static str,
    unhealthy: &'static str,
    stopped: &'static str,
    not_ready: (&'static str, &'static str),
    no_runs: &'static str,
    error: &'static str,
    since: &'static str,
    loading: &'static str,
    weekdays: [&'static str; 7],
    decimal: char,
}

const DE: Words = Words {
    free: "frei",
    on_schedule: "im Plan",
    overdue: "überfällig",
    last_ok: "zuletzt ok",
    fullest: "vollstes Ziel",
    warnings: "Warnungen",
    undocumented: "undokumentiert",
    avg: "Ø Antwort",
    down: "down",
    synced: "synced",
    healthy: "healthy",
    running: "Stacks laufen",
    unhealthy: "gestört",
    stopped: "aus",
    not_ready: ("Node nicht bereit", "Nodes nicht bereit"),
    no_runs: "keine Läufe",
    error: "Fehler",
    since: "seit",
    loading: "lädt",
    weekdays: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    decimal: ',',
};

const EN: Words = Words {
    free: "free",
    on_schedule: "on schedule",
    overdue: "overdue",
    last_ok: "last ok",
    fullest: "fullest target",
    warnings: "warnings",
    undocumented: "undocumented",
    avg: "avg response",
    down: "down",
    synced: "synced",
    healthy: "healthy",
    running: "stacks running",
    unhealthy: "unhealthy",
    stopped: "stopped",
    not_ready: ("node not ready", "nodes not ready"),
    no_runs: "no runs",
    error: "Error",
    since: "since",
    loading: "loading",
    weekdays: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    decimal: '.',
};

impl Lang {
    const fn words(self) -> &'static Words {
        match self {
            Self::De => &DE,
            Self::En => &EN,
        }
    }

    /// `Error` / `Fehler`.
    #[must_use]
    pub const fn error_word(self) -> &'static str {
        self.words().error
    }
}

/// A number with `decimals` places and the language's decimal separator.
fn num(value: f64, decimals: usize, lang: Lang) -> String {
    let text = format!("{value:.decimals$}");
    if lang.words().decimal == ',' { text.replace('.', ",") } else { text }
}

/// A percentage (`23 %`).
#[must_use]
pub fn percent(value: f64, lang: Lang) -> String {
    format!("{} %", num(value.round(), 0, lang))
}

/// Bytes in binary units: one decimal below 10 (`9,8 GiB`), none from 10 on (`41 GiB`).
#[must_use]
pub fn bytes(value: f64, lang: Lang) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = value.max(0.0);
    let mut unit = 0;
    while v >= 1024.0 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    // 9.96 would round to "10,0": show it as "10" right away.
    if v < 9.95 && unit > 0 {
        format!("{} {}", num(v, 1, lang), UNITS[unit])
    } else {
        format!("{} {}", num(v.round(), 0, lang), UNITS[unit])
    }
}

/// A time of day (`15:30`), with the weekday when it is not today (`Mo 03:00`).
#[must_use]
pub fn when(at: DateTime<Utc>, now: DateTime<Utc>, lang: Lang) -> String {
    let at = at.with_timezone(&Local);
    let now = now.with_timezone(&Local);
    let clock = at.format("%H:%M").to_string();
    if at.date_naive() == now.date_naive() {
        clock
    } else {
        let day = lang.words().weekdays[at.weekday().num_days_from_monday() as usize];
        format!("{day} {clock}")
    }
}

/// How long ago, in English, in whole units of the largest unit that fits (`3 hours ago`; seven
/// days are `1 week ago`).
fn ago_en(d: Duration) -> String {
    const UNITS: [(&str, i64); 7] = [
        ("year", 365 * 86_400),
        ("month", 30 * 86_400),
        ("week", 7 * 86_400),
        ("day", 86_400),
        ("hour", 3_600),
        ("minute", 60),
        ("second", 1),
    ];
    let s = d.num_seconds().max(0);
    if s == 0 {
        return "just now".to_owned();
    }
    let (unit, len) = UNITS.iter().find(|(_, len)| s % len == 0).copied().unwrap_or(("second", 1));
    let n = s / len;
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// `x/y`.
fn of(x: u32, y: u32) -> String {
    format!("{x}/{y}")
}

const MISSING: &str = "–";

/// Load lines: CPU and memory with bars.
fn load_lines(cpu: Option<f64>, mem: Option<f64>, free: Option<f64>, levels: Levels, lang: Lang) -> Vec<Metric> {
    let w = lang.words();
    let cpu = match cpu {
        Some(p) => Metric::new(percent(p, lang), "CPU", levels.tone(p)).bar(p),
        None => Metric::new(MISSING, "CPU", Tone::Muted),
    };
    let mem_label = format!("MEM {}", w.free);
    let mem = match (free, mem) {
        (Some(f), Some(p)) => Metric::new(bytes(f, lang), mem_label, levels.tone(p)).bar(p),
        (Some(f), None) => Metric::new(bytes(f, lang), mem_label, Tone::Normal),
        (None, Some(p)) => Metric::new(percent(p, lang), "MEM", levels.tone(p)).bar(p),
        (None, None) => Metric::new(MISSING, mem_label, Tone::Muted),
    };
    vec![cpu, mem]
}

fn space_line(space: Storage, label: impl Into<String>, levels: Levels, lang: Lang) -> Metric {
    let p = space.used_percent();
    Metric::new(bytes(space.free, lang), label, levels.tone(p)).bar(p)
}

fn cluster_view(c: &Cluster, levels: Levels, lang: Lang) -> (Option<(String, Tone)>, Vec<Vec<Metric>>) {
    let w = lang.words();
    let mut columns = vec![load_lines(c.cpu_percent, c.mem_percent, c.mem_free, levels, lang)];
    if let Some(l) = c.longhorn {
        columns.push(vec![space_line(l, "Longhorn", levels, lang)]);
    }
    let missing = c.nodes.saturating_sub(c.nodes_ready);
    let hint = (missing > 0).then(|| {
        let word = if missing == 1 { w.not_ready.0 } else { w.not_ready.1 };
        let tone = if c.nodes_ready == 0 { Tone::Critical } else { Tone::Warn };
        (format!("{missing} {word}"), tone)
    });
    (hint, columns)
}

fn host_view(h: &Host, levels: Levels, lang: Lang) -> Vec<Vec<Metric>> {
    let mut columns = vec![load_lines(h.cpu_percent, h.mem_percent, h.mem_free, levels, lang)];
    if !h.disks.is_empty() {
        columns.push(h.disks.iter().map(|d| space_line(d.space, d.mount.clone(), levels, lang)).collect());
    }
    columns
}

fn jobs_view(jobs: &[Job], now: DateTime<Utc>, lang: Lang) -> Vec<Vec<Metric>> {
    if jobs.is_empty() {
        return vec![vec![Metric::new(MISSING, lang.words().no_runs, Tone::Muted)]];
    }
    let lines = jobs
        .iter()
        .map(|j| {
            let at = j.at.map_or_else(|| MISSING.to_owned(), |t| when(t, now, lang));
            let tone = if j.problem { Tone::Critical } else { Tone::Normal };
            Metric::new(at, j.name.clone(), tone).same_tone()
        })
        .collect();
    vec![lines]
}

fn backups_view(
    b: &Backups,
    now: DateTime<Utc>,
    levels: Levels,
    lang: Lang,
) -> (Option<(String, Tone)>, Vec<Vec<Metric>>) {
    let w = lang.words();
    // Like backup-ui's own summary: red with an overdue job, yellow with a warning or a job
    // without data.
    let tone = if b.overdue > 0 {
        Tone::Critical
    } else if b.warning > 0 || b.nodata > 0 {
        Tone::Warn
    } else {
        Tone::Normal
    };
    let mut left = vec![Metric::new(of(b.on_schedule(), b.total()), w.on_schedule, tone)];
    if b.overdue > 0 {
        left.push(Metric::new(b.overdue.to_string(), w.overdue, Tone::Critical).same_tone());
    } else if let Some(t) = b.last_success {
        left.push(Metric::new(when(t, now, lang), w.last_ok, Tone::Normal));
    } else if let (Some(d), Lang::En) = (b.last_success_ago, lang) {
        left.push(Metric::new(ago_en(d), w.last_ok, Tone::Normal));
    } else if let Some(text) = &b.last_success_text {
        // backup-ui's own words ("vor 3 Stunden"), as precise as it gives them.
        left.push(Metric::new(text.clone(), w.last_ok, Tone::Normal));
    }
    let mut right = Vec::new();
    if let Some(p) = b.fullest_percent {
        let name = b.fullest_name.clone().unwrap_or_else(|| w.fullest.to_owned());
        right.push(Metric::new(percent(p, lang), name, levels.tone(p)).bar(p));
    }
    let warn = if b.warning > 0 { Tone::Warn } else { Tone::Normal };
    right.push(Metric::new(b.warning.to_string(), w.warnings, warn));
    let hint = (b.undocumented > 0).then(|| (format!("{} {}", b.undocumented, w.undocumented), Tone::Warn));
    (hint, vec![left, right])
}

/// The most names of problems a tile lists (Gatus, Argo CD).
const MAX_NAMES: usize = 2;

fn endpoints_view(e: &Endpoints, lang: Lang) -> Vec<Vec<Metric>> {
    let w = lang.words();
    let up_tone = if e.down.is_empty() { Tone::Normal } else { Tone::Critical };
    let mut left = vec![Metric::new(of(e.up, e.total), "up", up_tone)];
    if let Some(ms) = e.mean_ms {
        left.push(Metric::new(format!("{} ms", num(ms.round(), 0, lang)), w.avg, Tone::Normal));
    }
    if e.down.is_empty() {
        return vec![left];
    }
    let mut right: Vec<Metric> =
        e.down.iter().take(MAX_NAMES).map(|n| Metric::new(n.clone(), w.down, Tone::Critical).same_tone()).collect();
    if e.down.len() > MAX_NAMES {
        right.push(Metric::new(format!("+{}", e.down.len() - MAX_NAMES), w.down, Tone::Critical).same_tone());
    }
    vec![left, right]
}

fn apps_view(a: &Apps, lang: Lang) -> Vec<Vec<Metric>> {
    let w = lang.words();
    let tone = |n: u32| if n < a.total { Tone::Warn } else { Tone::Normal };
    let degraded = a.problems.iter().any(|(_, s)| matches!(s.as_str(), "Degraded" | "Missing"));
    let health_tone = if degraded { Tone::Critical } else { tone(a.healthy) };
    let left = vec![
        Metric::new(of(a.synced, a.total), w.synced, tone(a.synced)),
        Metric::new(of(a.healthy, a.total), w.healthy, health_tone),
    ];
    if a.problems.is_empty() {
        return vec![left];
    }
    let mut right: Vec<Metric> = a
        .problems
        .iter()
        .take(MAX_NAMES)
        .map(|(name, status)| {
            let tone = if matches!(status.as_str(), "Degraded" | "Missing") { Tone::Critical } else { Tone::Warn };
            Metric::new(name.clone(), status.clone(), tone).same_tone()
        })
        .collect();
    if a.problems.len() > MAX_NAMES {
        right.push(Metric::new(format!("+{}", a.problems.len() - MAX_NAMES), "", Tone::Muted));
    }
    vec![left, right]
}

fn stacks_view(s: &Stacks, lang: Lang) -> Vec<Vec<Metric>> {
    let w = lang.words();
    let run_tone = if s.running < s.total { Tone::Warn } else { Tone::Normal };
    let left = vec![Metric::new(of(s.running, s.total), w.running, run_tone)];
    let bad = if s.unhealthy > 0 { Tone::Critical } else { Tone::Normal };
    let right = vec![
        Metric::new(s.unhealthy.to_string(), w.unhealthy, bad).same_tone(),
        Metric::new(s.stopped.to_string(), w.stopped, Tone::Normal),
    ];
    vec![left, right]
}

/// The icon of a kind of tile.
#[must_use]
pub const fn icon_of(kind: tessera_config::widget::WidgetKind) -> Icon {
    use tessera_config::widget::WidgetKind as K;
    match kind {
        K::Kubernetes => Icon::Cluster,
        K::Glances | K::AudioTrace | K::Lyrics => Icon::Server,
        K::CrontabUi => Icon::Clock,
        K::BackupUi => Icon::Archive,
        K::Gatus => Icon::Pulse,
        K::ArgoCd => Icon::Branch,
        K::Komodo => Icon::Stack,
    }
}

/// The view of a tile with figures.
#[must_use]
pub fn view(data: &TileData, name: &str, now: DateTime<Utc>, levels: Levels, lang: Lang) -> TileView {
    use tessera_config::widget::WidgetKind as K;
    let (kind, hint, columns) = match data {
        TileData::Cluster(c) => {
            let (hint, columns) = cluster_view(c, levels, lang);
            (K::Kubernetes, hint, columns)
        }
        TileData::Host(h) => (K::Glances, None, host_view(h, levels, lang)),
        TileData::Jobs(j) => (K::CrontabUi, None, jobs_view(j, now, lang)),
        TileData::Backups(b) => {
            let (hint, columns) = backups_view(b, now, levels, lang);
            (K::BackupUi, hint, columns)
        }
        TileData::Endpoints(e) => (K::Gatus, None, endpoints_view(e, lang)),
        TileData::Apps(a) => (K::ArgoCd, None, apps_view(a, lang)),
        TileData::Stacks(s) => (K::Komodo, None, stacks_view(s, lang)),
    };
    TileView { icon: icon_of(kind), hint, columns, name: name.to_owned() }
}

/// The view of a tile whose source failed since `since`: `Error` with a short reason.
#[must_use]
pub fn error_view(
    kind: tessera_config::widget::WidgetKind,
    name: &str,
    reason: &str,
    since: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    lang: Lang,
) -> TileView {
    let w = lang.words();
    TileView {
        icon: icon_of(kind),
        hint: since.map(|t| (format!("{} {}", w.since, when(t, now, lang)), Tone::Muted)),
        columns: vec![vec![Metric::new(w.error, reason, Tone::Critical)]],
        name: name.to_owned(),
    }
}

/// The view of a tile before its first answer.
#[must_use]
pub fn loading_view(kind: tessera_config::widget::WidgetKind, name: &str, lang: Lang) -> TileView {
    TileView {
        icon: icon_of(kind),
        hint: None,
        columns: vec![vec![Metric::new("…", lang.words().loading, Tone::Muted)]],
        name: name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Disk, GIB};

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-28T12:00:00Z").unwrap().with_timezone(&Utc)
    }

    #[test]
    fn numbers_in_both_languages() {
        assert_eq!(bytes(9.8 * GIB, Lang::De), "9,8 GiB");
        assert_eq!(bytes(41.4 * GIB, Lang::De), "41 GiB");
        assert_eq!(bytes(1.8 * 1024.0 * GIB, Lang::En), "1.8 TiB");
        assert_eq!(bytes(9.97 * GIB, Lang::En), "10 GiB");
        assert_eq!(bytes(512.0, Lang::En), "512 B");
        assert_eq!(percent(97.4, Lang::De), "97 %");
    }

    #[test]
    fn the_last_backup_is_named_as_backup_ui_names_it() {
        let b = crate::data::backups("{\"ok\":3,\"lastSuccess\":\"vor 2 Tagen\"}".as_bytes()).unwrap();
        let now = Utc::now();
        let shown = |lang| {
            let (_, columns) = backups_view(&b, now, Levels::default(), lang);
            columns[0][1].value.clone()
        };
        assert_eq!(shown(Lang::De), "vor 2 Tagen", "no clock time made up from it");
        assert_eq!(shown(Lang::En), "2 days ago");
        assert_eq!(ago_en(Duration::hours(1)), "1 hour ago");
        assert_eq!(ago_en(Duration::minutes(90)), "90 minutes ago");
        assert_eq!(ago_en(Duration::zero()), "just now");
    }

    #[test]
    fn levels_colour_bars() {
        let l = Levels::default();
        assert_eq!((l.tone(84.4), l.tone(85.0), l.tone(95.0)), (Tone::Normal, Tone::Warn, Tone::Critical));
        // As shown: 84.6 % reads "85 %" and is yellow, 94.5 % reads "95 %" and is red.
        assert_eq!((percent(84.6, Lang::De).as_str(), l.tone(84.6)), ("85 %", Tone::Warn));
        assert_eq!((percent(94.5, Lang::De).as_str(), l.tone(94.5)), ("95 %", Tone::Critical));
        let h = Host {
            cpu_percent: Some(97.0),
            mem_percent: Some(86.0),
            mem_free: Some(2.3 * GIB),
            disks: vec![Disk { mount: "/".into(), space: Storage { total: 100.0 * GIB, free: 41.0 * GIB } }],
        };
        let v = view(&TileData::Host(h), "vm-docker-02", now(), l, Lang::De);
        assert_eq!(v.icon, Icon::Server);
        let [left, right] = v.columns.as_slice() else { panic!("two columns") };
        assert_eq!((left[0].value.as_str(), left[0].tone, left[0].bar), ("97 %", Tone::Critical, Some(0.97)));
        assert_eq!((left[1].value.as_str(), left[1].label.as_str(), left[1].tone), ("2,3 GiB", "MEM frei", Tone::Warn));
        assert_eq!((right[0].value.as_str(), right[0].label.as_str(), right[0].tone), ("41 GiB", "/", Tone::Normal));
        assert_eq!(v.name, "vm-docker-02");
    }

    #[test]
    fn hints_and_problems() {
        let c = Cluster {
            cpu_percent: Some(23.0),
            mem_percent: None,
            mem_free: None,
            nodes: 3,
            nodes_ready: 2,
            longhorn: Some(Storage { total: 100.0, free: 38.0 }),
        };
        let v = view(&TileData::Cluster(c), "k3s", now(), Levels::default(), Lang::De);
        assert_eq!(v.hint, Some(("1 Node nicht bereit".to_owned(), Tone::Warn)));
        assert_eq!(v.columns[1][0].label, "Longhorn");
        assert_eq!(v.columns[0][1].value, "–");
        let e = Endpoints { up: 39, total: 42, down: vec!["a".into(), "b".into(), "c".into()], mean_ms: Some(84.4) };
        let v = view(&TileData::Endpoints(e), "Gatus", now(), Levels::default(), Lang::En);
        let names: Vec<_> = v.columns[1].iter().map(|m| m.value.as_str()).collect();
        assert_eq!(names, ["a", "b", "+1"]);
        assert_eq!((v.columns[0][0].tone, v.columns[0][1].value.as_str()), (Tone::Critical, "84 ms"));
        let e = Endpoints { up: 42, total: 42, down: vec![], mean_ms: None };
        assert_eq!(view(&TileData::Endpoints(e), "Gatus", now(), Levels::default(), Lang::En).columns.len(), 1);
        let s = Stacks { total: 26, running: 24, unhealthy: 1, stopped: 1 };
        let v = view(&TileData::Stacks(s), "Komodo", now(), Levels::default(), Lang::De);
        assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].tone), ("24/26", Tone::Warn));
        assert_eq!((v.columns[1][0].label.as_str(), v.columns[1][0].tone), ("gestört", Tone::Critical));
    }

    #[test]
    fn jobs_show_the_weekday_when_not_today() {
        let today = now();
        let later = today + chrono::Duration::days(2);
        let jobs = vec![
            Job { at: Some(today), name: "a".into(), problem: false },
            Job { at: Some(later), name: "b".into(), problem: true },
        ];
        let v = view(&TileData::Jobs(jobs), "Crontab", today, Levels::default(), Lang::En);
        let lines = &v.columns[0];
        assert_eq!(lines[0].value.len(), 5, "only the time today: {}", lines[0].value);
        assert!(
            lines[1].value.contains(' ') && lines[1].tone == Tone::Critical && lines[1].label_tone == Tone::Critical
        );
        let v =
            error_view(tessera_config::widget::WidgetKind::Gatus, "Gatus", "no answer", Some(today), today, Lang::De);
        assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].label.as_str()), ("Fehler", "no answer"));
        assert!(v.hint.unwrap().0.starts_with("seit "));
    }
}
