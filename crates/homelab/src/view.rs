//! What a tile shows, row by row like the info bar of the homepage: an icon on the left, one or
//! two columns of rows and the name below, in German or English.
//!
//! A row is a value on the left, a grey tag or a small icon on the right and a thin bar below
//! (rows without a bar keep its room, so that all rows are equally high). Bars and percent values
//! turn yellow from `warn_at` and red from `critical_at` on; values of things that are not fine
//! (overdue, down, unhealthy, failed) are yellow or red themselves. Crontab shows a list instead:
//! the time, then the job's name.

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
    /// Like a tag (a value that is missing).
    Muted,
    /// Yellow: above `warn_at`, or something that needs a look.
    Warn,
    /// Red: above `critical_at`, failed, down.
    Critical,
}

/// The icons of the tiles (those of the homepage's info bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// The Kubernetes wheel: a cluster.
    Cluster,
    /// The Docker whale: a host.
    Docker,
    /// A clock: scheduled jobs.
    Clock,
    /// A clock with an arrow turning back: backups.
    Backup,
    /// A pulse line: monitoring.
    Pulse,
    /// Two nodes joined both ways: GitOps.
    Argo,
    /// Three layers: container stacks.
    Stack,
    /// A chip (small, next to the CPU load).
    Cpu,
    /// A memory module (small, next to the free memory).
    Mem,
}

/// One row of a tile: a value, a grey tag or a small icon on the right and an optional bar below.
/// In a list (Crontab) the tag is the time in front of the value.
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    /// The value (`23 %`, `41 GiB`, `50/79`, a job's name).
    pub value: String,
    /// The grey tag on the right (`/data`, `im Plan`), or the time of a job in a list.
    pub tag: String,
    /// A small icon on the right instead of the tag.
    pub mini: Option<Icon>,
    /// The colour of the value and of the bar.
    pub tone: Tone,
    /// A bar below, filled to this fraction (0–1).
    pub bar: Option<f32>,
    /// The value may be cut off (a list of names); other values are shown whole.
    pub long: bool,
}

impl Metric {
    fn new(value: impl Into<String>, tag: impl Into<String>, tone: Tone) -> Self {
        Self { value: value.into(), tag: tag.into(), mini: None, tone, bar: None, long: false }
    }

    fn icon(value: impl Into<String>, mini: Icon, tone: Tone) -> Self {
        Self { mini: Some(mini), ..Self::new(value, "", tone) }
    }

    /// With a bar filled to `percent`.
    fn bar(mut self, percent: f64) -> Self {
        self.bar = Some((percent / 100.0).clamp(0.0, 1.0) as f32);
        self
    }

    /// With a bar filled to `x` of `of` (empty without any).
    fn share(self, x: u32, of: u32) -> Self {
        self.bar(if of == 0 { 0.0 } else { f64::from(x) / f64::from(of) * 100.0 })
    }

    fn long(mut self) -> Self {
        self.long = true;
        self
    }
}

/// What one tile shows.
#[derive(Debug, Clone, PartialEq)]
pub struct TileView {
    /// The icon on the left.
    pub icon: Icon,
    /// One or two columns of rows.
    pub columns: Vec<Vec<Metric>>,
    /// The columns are lists of jobs (time and name, no bars), wider than others.
    pub list: bool,
    /// The name below.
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
    on_schedule: &'static str,
    overdue: &'static str,
    last: &'static str,
    warning: (&'static str, &'static str),
    no_warning: &'static str,
    undocumented: &'static str,
    all_ok: &'static str,
    stacks: &'static str,
    unhealthy: &'static str,
    stopped: &'static str,
    nodes: (&'static str, &'static str),
    not_ready: &'static str,
    no_data: &'static str,
    no_jobs: &'static str,
    error: &'static str,
    since: &'static str,
    weekdays: [&'static str; 7],
    decimal: char,
}

const DE: Words = Words {
    on_schedule: "im Plan",
    overdue: "überfällig",
    last: "zuletzt",
    warning: ("Warnung", "Warnungen"),
    no_warning: "keine Warnung",
    undocumented: "o. Doku",
    all_ok: "alles ok",
    stacks: "Stacks",
    unhealthy: "gestört",
    stopped: "aus",
    nodes: ("Node", "Nodes"),
    not_ready: "nicht bereit",
    no_data: "keine Daten",
    no_jobs: "keine Jobs geplant",
    error: "Fehler",
    since: "seit",
    weekdays: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    decimal: ',',
};

const EN: Words = Words {
    on_schedule: "on schedule",
    overdue: "overdue",
    last: "last",
    warning: ("warning", "warnings"),
    no_warning: "no warnings",
    undocumented: "undocumented",
    all_ok: "all ok",
    stacks: "stacks",
    unhealthy: "unhealthy",
    stopped: "stopped",
    nodes: ("node", "nodes"),
    not_ready: "not ready",
    no_data: "no data",
    no_jobs: "no jobs planned",
    error: "Error",
    since: "since",
    // Two letters like the German ones, so that a time with its day fits the time column.
    weekdays: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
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

/// `n` and the singular or plural word (`1 Node`, `2 Nodes`).
fn count(n: u32, words: (&str, &str)) -> String {
    format!("{n} {}", if n == 1 { words.0 } else { words.1 })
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

/// CPU and memory: the load with a chip, the free memory with a module, both with bars.
fn load_rows(cpu: Option<f64>, mem: Option<f64>, free: Option<f64>, levels: Levels, lang: Lang) -> Vec<Metric> {
    let cpu = match cpu {
        Some(p) => Metric::icon(percent(p, lang), Icon::Cpu, levels.tone(p)).bar(p),
        None => Metric::icon(MISSING, Icon::Cpu, Tone::Muted),
    };
    let mem = match (free, mem) {
        (Some(f), Some(p)) => Metric::icon(bytes(f, lang), Icon::Mem, levels.tone(p)).bar(p),
        (Some(f), None) => Metric::icon(bytes(f, lang), Icon::Mem, Tone::Normal),
        (None, Some(p)) => Metric::icon(percent(p, lang), Icon::Mem, levels.tone(p)).bar(p),
        (None, None) => Metric::icon(MISSING, Icon::Mem, Tone::Muted),
    };
    vec![cpu, mem]
}

/// Free space with its name and a bar of the used part.
fn space_row(space: Storage, name: impl Into<String>, levels: Levels, lang: Lang) -> Metric {
    let p = space.used_percent();
    Metric::new(bytes(space.free, lang), name, levels.tone(p)).bar(p)
}

fn cluster_view(c: &Cluster, levels: Levels, lang: Lang) -> Vec<Vec<Metric>> {
    let w = lang.words();
    let mut right: Vec<Metric> = match c.longhorn {
        Some(l) => vec![space_row(l, "Longhorn", levels, lang)],
        // Like the info bar: asked but not read is said, in yellow.
        None if c.longhorn_asked => vec![Metric::new("Longhorn", w.no_data, Tone::Warn)],
        None => Vec::new(),
    };
    let missing = c.nodes.saturating_sub(c.nodes_ready);
    if missing > 0 {
        right.push(Metric::new(count(missing, w.nodes), w.not_ready, Tone::Critical));
    }
    let mut columns = vec![load_rows(c.cpu_percent, c.mem_percent, c.mem_free, levels, lang)];
    if !right.is_empty() {
        columns.push(right);
    }
    columns
}

fn host_view(h: &Host, levels: Levels, lang: Lang) -> Vec<Vec<Metric>> {
    let disks = if h.disks.is_empty() {
        vec![Metric::new("Disks", lang.words().no_data, Tone::Warn)]
    } else {
        h.disks.iter().map(|d| space_row(d.space, d.mount.clone(), levels, lang)).collect()
    };
    vec![load_rows(h.cpu_percent, h.mem_percent, h.mem_free, levels, lang), disks]
}

fn jobs_view(jobs: &[Job], now: DateTime<Utc>, lang: Lang) -> Vec<Vec<Metric>> {
    if jobs.is_empty() {
        return vec![vec![Metric::new(lang.words().no_jobs, "", Tone::Normal).long()]];
    }
    let lines = jobs
        .iter()
        .map(|j| {
            let at = j.at.map_or_else(|| MISSING.to_owned(), |t| when(t, now, lang));
            let tone = if j.problem { Tone::Critical } else { Tone::Normal };
            Metric::new(j.name.clone(), at, tone).long()
        })
        .collect();
    vec![lines]
}

fn backups_view(b: &Backups, now: DateTime<Utc>, levels: Levels, lang: Lang) -> Vec<Vec<Metric>> {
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
    let last = if let Some(t) = b.last_success {
        when(t, now, lang)
    } else if let (Some(d), Lang::En) = (b.last_success_ago, lang) {
        ago_en(d)
    } else {
        // backup-ui's own words ("vor 3 Stunden"), as precise as it gives them.
        b.last_success_text.clone().unwrap_or_else(|| MISSING.to_owned())
    };
    let left = vec![
        Metric::new(of(b.on_schedule(), b.total()), w.on_schedule, tone).share(b.on_schedule(), b.total()),
        if b.overdue > 0 {
            Metric::new(format!("{} {}", b.overdue, w.overdue), last, Tone::Critical)
        } else {
            Metric::new(last, w.last, Tone::Normal)
        },
    ];
    let fullest = match b.fullest_percent {
        Some(p) => Metric::new(percent(p, lang), b.fullest_name.clone().unwrap_or_default(), levels.tone(p)).bar(p),
        None => Metric::new(MISSING, "", Tone::Muted),
    };
    let warnings = if b.warning > 0 {
        Metric::new(count(b.warning, w.warning), "", Tone::Warn)
    } else {
        let tag = if b.undocumented > 0 { format!("{} {}", b.undocumented, w.undocumented) } else { String::new() };
        Metric::new(w.no_warning, tag, Tone::Normal)
    };
    vec![left, vec![fullest, warnings]]
}

fn endpoints_view(e: &Endpoints, lang: Lang) -> Vec<Vec<Metric>> {
    let w = lang.words();
    let up = Metric::new(of(e.up, e.total), "up", if e.down.is_empty() { Tone::Normal } else { Tone::Critical })
        .share(e.up, e.total);
    let second = if e.down.is_empty() {
        let avg = e.mean_ms.map(|ms| format!("Ø {} ms", num(ms.round(), 0, lang))).unwrap_or_default();
        Metric::new(w.all_ok, avg, Tone::Normal)
    } else {
        Metric::new(e.down.join(", "), "", Tone::Critical).long()
    };
    vec![vec![up, second]]
}

fn apps_view(a: &Apps) -> Vec<Vec<Metric>> {
    let tone = |n: u32| if n < a.total { Tone::Warn } else { Tone::Normal };
    let degraded = a.problems.iter().any(|(_, s)| matches!(s.as_str(), "Degraded" | "Missing"));
    let health = if degraded { Tone::Critical } else { tone(a.healthy) };
    vec![vec![
        Metric::new(of(a.synced, a.total), "synced", tone(a.synced)).share(a.synced, a.total),
        Metric::new(of(a.healthy, a.total), "healthy", health).share(a.healthy, a.total),
    ]]
}

fn stacks_view(s: &Stacks, lang: Lang) -> Vec<Vec<Metric>> {
    let w = lang.words();
    let problems = s.down + s.unhealthy;
    let tone = if problems > 0 { Tone::Critical } else { Tone::Normal };
    let stopped = if s.stopped > 0 { format!("{} {}", s.stopped, w.stopped) } else { String::new() };
    let state = if problems > 0 { format!("{problems} {}", w.unhealthy) } else { w.all_ok.to_owned() };
    vec![vec![
        Metric::new(of(s.running, s.total), w.stacks, tone).share(s.running, s.total),
        Metric::new(state, stopped, tone),
    ]]
}

/// The icon of a kind of tile.
#[must_use]
pub const fn icon_of(kind: tessera_config::widget::WidgetKind) -> Icon {
    use tessera_config::widget::WidgetKind as K;
    match kind {
        K::Kubernetes => Icon::Cluster,
        K::Glances | K::AudioTrace | K::Lyrics => Icon::Docker,
        K::CrontabUi => Icon::Clock,
        K::BackupUi => Icon::Backup,
        K::Gatus => Icon::Pulse,
        K::ArgoCd => Icon::Argo,
        K::Komodo => Icon::Stack,
    }
}

/// The view of a tile with figures.
#[must_use]
pub fn view(data: &TileData, name: &str, now: DateTime<Utc>, levels: Levels, lang: Lang) -> TileView {
    use tessera_config::widget::WidgetKind as K;
    let (kind, columns) = match data {
        TileData::Cluster(c) => (K::Kubernetes, cluster_view(c, levels, lang)),
        TileData::Host(h) => (K::Glances, host_view(h, levels, lang)),
        TileData::Jobs(j) => (K::CrontabUi, jobs_view(j, now, lang)),
        TileData::Backups(b) => (K::BackupUi, backups_view(b, now, levels, lang)),
        TileData::Endpoints(e) => (K::Gatus, endpoints_view(e, lang)),
        TileData::Apps(a) => (K::ArgoCd, apps_view(a)),
        TileData::Stacks(s) => (K::Komodo, stacks_view(s, lang)),
    };
    TileView { icon: icon_of(kind), columns, list: kind == K::CrontabUi, name: name.to_owned() }
}

/// The view of a tile whose source failed since `since`: `–` and `Error` in red, below the
/// reason and since when.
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
    let since = since.map(|t| format!("{} {}", w.since, when(t, now, lang))).unwrap_or_default();
    TileView {
        icon: icon_of(kind),
        columns: vec![vec![
            Metric::new(MISSING, w.error, Tone::Critical),
            Metric::new(reason, since, Tone::Normal).long(),
        ]],
        list: false,
        name: name.to_owned(),
    }
}

/// The view of a tile before its first answer: `…`.
#[must_use]
pub fn loading_view(kind: tessera_config::widget::WidgetKind, name: &str) -> TileView {
    TileView {
        icon: icon_of(kind),
        columns: vec![vec![Metric::new("…", "", Tone::Normal), Metric::new("", "", Tone::Normal)]],
        list: false,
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
        let shown = |lang| backups_view(&b, now, Levels::default(), lang)[0][1].value.clone();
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
        assert_eq!(v.icon, Icon::Docker);
        let [left, right] = v.columns.as_slice() else { panic!("two columns") };
        assert_eq!((left[0].value.as_str(), left[0].tone, left[0].bar), ("97 %", Tone::Critical, Some(0.97)));
        assert_eq!((left[0].mini, left[1].mini), (Some(Icon::Cpu), Some(Icon::Mem)), "small icons, no tags");
        assert_eq!((left[1].value.as_str(), left[1].tone), ("2,3 GiB", Tone::Warn));
        assert_eq!((right[0].value.as_str(), right[0].tag.as_str(), right[0].tone), ("41 GiB", "/", Tone::Normal));
        assert_eq!(v.name, "vm-docker-02");
        let h = Host { cpu_percent: None, mem_percent: None, mem_free: None, disks: Vec::new() };
        let v = view(&TileData::Host(h), "h", now(), l, Lang::De);
        assert_eq!((v.columns[0][0].value.as_str(), v.columns[0][0].bar), ("–", None));
        assert_eq!((v.columns[1][0].tag.as_str(), v.columns[1][0].tone), ("keine Daten", Tone::Warn));
    }

    #[test]
    fn problems_are_rows_like_on_the_homepage() {
        let c = Cluster {
            cpu_percent: Some(23.0),
            mem_percent: None,
            mem_free: None,
            nodes: 3,
            nodes_ready: 2,
            longhorn: Some(Storage { total: 100.0, free: 38.0 }),
            longhorn_asked: true,
        };
        let v = view(&TileData::Cluster(c.clone()), "k3s", now(), Levels::default(), Lang::De);
        let right = &v.columns[1];
        assert_eq!((right[0].tag.as_str(), right[0].bar), ("Longhorn", Some(0.62)));
        assert_eq!(
            (right[1].value.as_str(), right[1].tag.as_str(), right[1].tone),
            ("1 Node", "nicht bereit", Tone::Critical)
        );
        assert_eq!(v.columns[0][1].value, "–");
        let v = view(
            &TileData::Cluster(Cluster { longhorn: None, nodes_ready: 3, ..c.clone() }),
            "k3s",
            now(),
            Levels::default(),
            Lang::De,
        );
        let right = &v.columns[1];
        assert_eq!(
            (right[0].value.as_str(), right[0].tag.as_str(), right[0].tone),
            ("Longhorn", "keine Daten", Tone::Warn),
            "asked but not read, like the info bar"
        );
        let v = view(
            &TileData::Cluster(Cluster { longhorn: None, longhorn_asked: false, nodes_ready: 3, ..c }),
            "k3s",
            now(),
            Levels::default(),
            Lang::De,
        );
        assert_eq!(v.columns.len(), 1, "Longhorn not asked, all nodes ready: one column");
        // Gatus: the names of the endpoints that are down, in red, or all ok with the mean time.
        let e = Endpoints { up: 39, total: 42, down: vec!["a".into(), "b".into(), "c".into()], mean_ms: Some(84.4) };
        let v = view(&TileData::Endpoints(e), "Gatus", now(), Levels::default(), Lang::En);
        let rows = &v.columns[0];
        assert_eq!((rows[0].value.as_str(), rows[0].tag.as_str(), rows[0].tone), ("39/42", "up", Tone::Critical));
        assert_eq!((rows[1].value.as_str(), rows[1].tone, rows[1].long), ("a, b, c", Tone::Critical, true));
        let e = Endpoints { up: 42, total: 42, down: vec![], mean_ms: Some(84.4) };
        let v = view(&TileData::Endpoints(e), "Gatus", now(), Levels::default(), Lang::De);
        assert_eq!((v.columns[0][1].value.as_str(), v.columns[0][1].tag.as_str()), ("alles ok", "Ø 84 ms"));
        // Komodo: down and unhealthy stacks are problems, stopped ones are only named.
        let s = Stacks { total: 26, running: 23, unhealthy: 1, down: 1, stopped: 1 };
        let v = view(&TileData::Stacks(s), "Komodo", now(), Levels::default(), Lang::De);
        let rows = &v.columns[0];
        assert_eq!((rows[0].value.as_str(), rows[0].tag.as_str(), rows[0].tone), ("23/26", "Stacks", Tone::Critical));
        assert_eq!((rows[1].value.as_str(), rows[1].tag.as_str()), ("2 gestört", "1 aus"));
        let s = Stacks { total: 26, running: 25, unhealthy: 0, down: 0, stopped: 1 };
        let v = view(&TileData::Stacks(s), "Komodo", now(), Levels::default(), Lang::En);
        assert_eq!((v.columns[0][0].tone, v.columns[0][1].value.as_str()), (Tone::Normal, "all ok"));
        // Argo CD: synced and healthy with bars; degraded is red.
        let a = Apps { total: 31, synced: 29, healthy: 31, problems: vec![("x".into(), "OutOfSync".into())] };
        let v = view(&TileData::Apps(a), "Argo CD", now(), Levels::default(), Lang::En);
        assert_eq!((v.columns[0][0].tone, v.columns[0][1].tone), (Tone::Warn, Tone::Normal));
        // Backups: overdue jobs in red with the last success as the tag, warnings in yellow.
        let b = crate::data::backups(
            br#"{"ok":50,"warning":2,"overdue":2,"nodata":25,"lastSuccess":"vor 1 Stunde","storageFullest":"NAS 39 %"}"#,
        )
        .unwrap();
        let v = view(&TileData::Backups(b), "Backups", now(), Levels::default(), Lang::De);
        let [left, right] = v.columns.as_slice() else { panic!("two columns") };
        assert_eq!((left[0].value.as_str(), left[0].tag.as_str(), left[0].tone), ("50/79", "im Plan", Tone::Critical));
        assert_eq!((left[1].value.as_str(), left[1].tag.as_str()), ("2 überfällig", "vor 1 Stunde"));
        assert_eq!((right[0].value.as_str(), right[0].tag.as_str()), ("39 %", "NAS"));
        assert_eq!((right[1].value.as_str(), right[1].tone), ("2 Warnungen", Tone::Warn));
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
        assert!(v.list);
        let lines = &v.columns[0];
        assert_eq!(lines[0].tag.len(), 5, "only the time today: {}", lines[0].tag);
        assert!(lines[1].tag.contains(' ') && lines[1].value == "b" && lines[1].tone == Tone::Critical);
        assert_eq!(lines[1].tag.chars().count(), 8, "two letters for the day, so that it fits: {}", lines[1].tag);
        let v =
            error_view(tessera_config::widget::WidgetKind::Gatus, "Gatus", "no answer", Some(today), today, Lang::De);
        let rows = &v.columns[0];
        assert_eq!((rows[0].value.as_str(), rows[0].tag.as_str(), rows[0].tone), ("–", "Fehler", Tone::Critical));
        assert_eq!(rows[1].value, "no answer");
        assert!(rows[1].tag.starts_with("seit "));
    }
}
