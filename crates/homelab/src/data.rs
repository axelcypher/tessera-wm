//! The figures of a tile and how they are read from the answers of each system.
//!
//! The parsers are lenient: a missing field counts as zero or unknown instead of failing the whole
//! tile, and fields whose shape is not pinned down (backup-ui and crontab-ui are homelab apps
//! without a published schema) accept the plausible forms (a count or a list, a time as RFC 3339
//! text or as Unix seconds or milliseconds). Only an answer that is not JSON, or whose central
//! part is missing (no `items` from Kubernetes, no array from Gatus), is an error.

use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

/// Bytes in a GiB.
pub const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// The figures of one tile.
#[derive(Debug, Clone, PartialEq)]
pub enum TileData {
    /// `kubernetes`.
    Cluster(Cluster),
    /// `glances`.
    Host(Host),
    /// `crontab-ui`: the next jobs, soonest first.
    Jobs(Vec<Job>),
    /// `backup-ui`.
    Backups(Backups),
    /// `gatus`.
    Endpoints(Endpoints),
    /// `argocd`.
    Apps(Apps),
    /// `komodo`.
    Stacks(Stacks),
}

/// A Kubernetes cluster: the sums over its nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct Cluster {
    /// CPU in use, percent of the capacity of all nodes (`None`: no metrics).
    pub cpu_percent: Option<f64>,
    /// Memory in use, percent of the capacity of all nodes (`None`: no metrics).
    pub mem_percent: Option<f64>,
    /// Memory not in use, bytes.
    pub mem_free: Option<f64>,
    /// Nodes.
    pub nodes: u32,
    /// Nodes whose condition `Ready` is `True`.
    pub nodes_ready: u32,
    /// The disks of Longhorn (`None`: not asked or not read).
    pub longhorn: Option<Storage>,
    /// Whether Longhorn was asked (`longhorn` of the widget), so that a missing answer shows.
    pub longhorn_asked: bool,
}

/// Space of a storage system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Storage {
    /// Bytes in all.
    pub total: f64,
    /// Bytes free.
    pub free: f64,
}

impl Storage {
    /// Percent in use (0 for an empty storage).
    #[must_use]
    pub fn used_percent(&self) -> f64 {
        if self.total > 0.0 { ((self.total - self.free) / self.total * 100.0).clamp(0.0, 100.0) } else { 0.0 }
    }
}

/// A host running Glances.
#[derive(Debug, Clone, PartialEq)]
pub struct Host {
    /// CPU in use, percent.
    pub cpu_percent: Option<f64>,
    /// Memory in use, percent.
    pub mem_percent: Option<f64>,
    /// Memory available, bytes.
    pub mem_free: Option<f64>,
    /// The disks shown, in order.
    pub disks: Vec<Disk>,
}

/// A disk of a host.
#[derive(Debug, Clone, PartialEq)]
pub struct Disk {
    /// The mount point as shown (`/rootfs` removed).
    pub mount: String,
    /// The space.
    pub space: Storage,
}

/// A job of crontab-ui.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    /// When it runs next (`None`: unknown).
    pub at: Option<DateTime<Utc>>,
    /// Its name.
    pub name: String,
    /// It failed or was missed last time.
    pub problem: bool,
}

/// The summary of backup-ui.
#[derive(Debug, Clone, PartialEq)]
pub struct Backups {
    /// Jobs that ran as planned.
    pub ok: u32,
    /// Jobs with a warning.
    pub warning: u32,
    /// Jobs whose run is overdue.
    pub overdue: u32,
    /// Jobs without data.
    pub nodata: u32,
    /// The last successful backup, when the answer gives its time.
    pub last_success: Option<DateTime<Utc>>,
    /// How long before the answer the last success was, read from backup-ui's relative text
    /// ("vor 3 Stunden": 3 hours), in the unit of the text.
    pub last_success_ago: Option<Duration>,
    /// The last successful backup as backup-ui words it ("vor 3 Stunden"), when the answer gives
    /// no time; shown as it is in German.
    pub last_success_text: Option<String>,
    /// How full the fullest target is, percent.
    pub fullest_percent: Option<f64>,
    /// The name of the fullest target.
    pub fullest_name: Option<String>,
    /// Backups that are not documented.
    pub undocumented: u32,
}

impl Backups {
    /// Jobs on schedule: those that ran as planned (backup-ui's "im Plan" counts only these).
    #[must_use]
    pub const fn on_schedule(&self) -> u32 {
        self.ok
    }

    /// All jobs.
    #[must_use]
    pub const fn total(&self) -> u32 {
        self.ok + self.warning + self.overdue + self.nodata
    }
}

/// The endpoints of Gatus by their last result.
#[derive(Debug, Clone, PartialEq)]
pub struct Endpoints {
    /// Endpoints whose last check succeeded.
    pub up: u32,
    /// Endpoints with a result.
    pub total: u32,
    /// The names of those whose last check failed, sorted.
    pub down: Vec<String>,
    /// The mean response time of the last checks, milliseconds.
    pub mean_ms: Option<f64>,
}

/// The applications of Argo CD.
#[derive(Debug, Clone, PartialEq)]
pub struct Apps {
    /// Applications.
    pub total: u32,
    /// Applications whose sync status is `Synced`.
    pub synced: u32,
    /// Applications whose health is `Healthy`.
    pub healthy: u32,
    /// Applications with a problem, by name, with the status that is not fine (`Degraded`,
    /// `OutOfSync`, …), sorted by name. Degraded and missing applications come first.
    pub problems: Vec<(String, String)>,
}

/// The stacks of Komodo.
#[derive(Debug, Clone, PartialEq)]
pub struct Stacks {
    /// Stacks.
    pub total: u32,
    /// Running stacks.
    pub running: u32,
    /// Unhealthy stacks.
    pub unhealthy: u32,
    /// Stacks that are down (they should run but do not).
    pub down: u32,
    /// Stacks that are stopped on purpose.
    pub stopped: u32,
}

/// Why an answer could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn json(body: &[u8]) -> Result<Value, ParseError> {
    serde_json::from_slice(body).map_err(|e| ParseError(format!("the answer is not JSON ({e})")))
}

fn items(v: &Value, what: &str) -> Result<Vec<Value>, ParseError> {
    match v.get("items") {
        Some(Value::Array(items)) => Ok(items.clone()),
        // Argo CD writes `null` for an empty list.
        Some(Value::Null) => Ok(Vec::new()),
        _ => Err(ParseError(format!("{what}: the answer has no list of items"))),
    }
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(v, |v, key| v.get(key))?.as_str()
}

/// A count: a number, or the length of a list.
fn count(v: Option<&Value>) -> u32 {
    match v {
        Some(Value::Number(n)) => n.as_f64().filter(|n| n.is_finite() && *n > 0.0).map_or(0, |n| n.round() as u32),
        Some(Value::Array(a)) => u32::try_from(a.len()).unwrap_or(u32::MAX),
        Some(Value::Object(o)) => u32::try_from(o.len()).unwrap_or(u32::MAX),
        _ => 0,
    }
}

fn number(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

/// A time: RFC 3339 text, or Unix seconds or milliseconds (numbers above 10^11 are taken as
/// milliseconds), or an object with one of these under `at`, `time`, `timestamp` or `date`.
#[must_use]
pub fn time(v: Option<&Value>) -> Option<DateTime<Utc>> {
    match v? {
        Value::String(s) => {
            let s = s.trim();
            DateTime::parse_from_rfc3339(s)
                .map(|t| t.with_timezone(&Utc))
                .ok()
                .or_else(|| s.parse::<f64>().ok().and_then(unix))
        }
        Value::Number(n) => unix(n.as_f64()?),
        Value::Object(o) => ["at", "time", "timestamp", "date", "finishedAt", "finished"]
            .iter()
            .find_map(|k| o.get(*k).and_then(|v| time(Some(v)))),
        _ => None,
    }
}

fn unix(n: f64) -> Option<DateTime<Utc>> {
    if !n.is_finite() || n <= 0.0 {
        return None;
    }
    let ms = if n > 1e11 { n } else { n * 1000.0 };
    DateTime::from_timestamp_millis(ms as i64)
}

/// A Kubernetes quantity (`"250m"`, `"1234567n"`, `"32819652Ki"`, `"8"`, `"1e3"`).
#[must_use]
pub fn quantity(text: &str) -> Option<f64> {
    let t = text.trim();
    let split = t.find(|c: char| c.is_ascii_alphabetic() && c != 'e' && c != 'E').unwrap_or(t.len());
    let (num, suffix) = t.split_at(split);
    let base: f64 = num.parse().ok()?;
    let factor = match suffix {
        "" => 1.0,
        "n" => 1e-9,
        "u" => 1e-6,
        "m" => 1e-3,
        "k" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "P" => 1e15,
        "E" => 1e18,
        "Ki" => 1024.0,
        "Mi" => 1024.0_f64.powi(2),
        "Gi" => 1024.0_f64.powi(3),
        "Ti" => 1024.0_f64.powi(4),
        "Pi" => 1024.0_f64.powi(5),
        "Ei" => 1024.0_f64.powi(6),
        _ => return None,
    };
    let v = base * factor;
    v.is_finite().then_some(v)
}

fn quantity_at(v: &Value, path: &[&str]) -> Option<f64> {
    let q = path.iter().try_fold(v, |v, key| v.get(key))?;
    match q {
        Value::String(s) => quantity(s),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

/// The cluster from `/api/v1/nodes`, `/apis/metrics.k8s.io/v1beta1/nodes` (`None`: not
/// available) and the Longhorn nodes (`None`: not asked or not available).
///
/// # Errors
///
/// The node list is not JSON or has no items.
pub fn cluster(nodes: &[u8], metrics: Option<&[u8]>, longhorn: Option<&[u8]>) -> Result<Cluster, ParseError> {
    let nodes = items(&json(nodes)?, "nodes")?;
    let (mut cpu_cap, mut mem_cap, mut ready) = (0.0, 0.0, 0u32);
    for n in &nodes {
        cpu_cap += quantity_at(n, &["status", "capacity", "cpu"]).unwrap_or(0.0);
        mem_cap += quantity_at(n, &["status", "capacity", "memory"]).unwrap_or(0.0);
        let is_ready = n.pointer("/status/conditions").and_then(Value::as_array).is_some_and(|c| {
            c.iter().any(|c| str_at(c, &["type"]) == Some("Ready") && str_at(c, &["status"]) == Some("True"))
        });
        ready += u32::from(is_ready);
    }
    let usage = metrics.and_then(|m| json(m).ok()).and_then(|m| items(&m, "metrics").ok()).map(|items| {
        items.iter().fold((0.0, 0.0), |(cpu, mem), m| {
            (
                cpu + quantity_at(m, &["usage", "cpu"]).unwrap_or(0.0),
                mem + quantity_at(m, &["usage", "memory"]).unwrap_or(0.0),
            )
        })
    });
    let pct = |used: f64, cap: f64| (cap > 0.0).then(|| (used / cap * 100.0).clamp(0.0, 100.0));
    Ok(Cluster {
        cpu_percent: usage.and_then(|(cpu, _)| pct(cpu, cpu_cap)),
        mem_percent: usage.and_then(|(_, mem)| pct(mem, mem_cap)),
        mem_free: usage.filter(|_| mem_cap > 0.0).map(|(_, mem)| (mem_cap - mem).max(0.0)),
        nodes: u32::try_from(nodes.len()).unwrap_or(u32::MAX),
        nodes_ready: ready,
        longhorn: longhorn.and_then(|l| longhorn_storage(l).ok()),
        longhorn_asked: longhorn.is_some(),
    })
}

/// The disks of the Longhorn nodes (`nodes.longhorn.io`, `status.diskStatus`).
///
/// # Errors
///
/// Not JSON, or no items.
pub fn longhorn_storage(body: &[u8]) -> Result<Storage, ParseError> {
    let nodes = items(&json(body)?, "Longhorn nodes")?;
    let mut s = Storage { total: 0.0, free: 0.0 };
    for n in &nodes {
        let Some(Value::Object(disks)) = n.pointer("/status/diskStatus") else { continue };
        for d in disks.values() {
            s.total += number(d.get("storageMaximum")).unwrap_or(0.0).max(0.0);
            s.free += number(d.get("storageAvailable")).unwrap_or(0.0).max(0.0);
        }
    }
    Ok(s)
}

/// File system types that are no disk.
const PSEUDO_FS: &[&str] = &[
    "autofs",
    "bpf",
    "cgroup",
    "cgroup2",
    "configfs",
    "debugfs",
    "devpts",
    "devtmpfs",
    "efivarfs",
    "fusectl",
    "hugetlbfs",
    "mqueue",
    "nsfs",
    "overlay",
    "proc",
    "pstore",
    "ramfs",
    "securityfs",
    "squashfs",
    "sysfs",
    "tmpfs",
    "tracefs",
    "fuse.lxcfs",
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "fuse.sshfs",
];

/// The mount point as shown: without the `/rootfs` prefix of a containerized Glances.
#[must_use]
pub fn shown_mount(mount: &str) -> String {
    match mount.strip_prefix("/rootfs") {
        Some("") => "/".to_owned(),
        Some(rest) if rest.starts_with('/') => rest.to_owned(),
        _ => mount.to_owned(),
    }
}

/// The most disks a Glances tile shows without `mounts`.
pub const MAX_DISKS: usize = 4;

/// A host from Glances `/api/4/cpu`, `/api/4/mem` and `/api/4/fs`. `mounts` chooses the disks
/// (empty: every real disk of at least 1 GiB, one per device, at most [`MAX_DISKS`]).
///
/// # Errors
///
/// An answer is not JSON.
pub fn host(cpu: &[u8], mem: &[u8], fs: &[u8], mounts: &[String]) -> Result<Host, ParseError> {
    let cpu = json(cpu)?;
    let mem = json(mem)?;
    let fs = json(fs)?;
    let total = number(mem.get("total"));
    let free = number(mem.get("available"))
        .or_else(|| number(mem.get("free")))
        .or_else(|| Some(total? - number(mem.get("used"))?));
    let mem_percent =
        number(mem.get("percent")).or_else(|| total.filter(|t| *t > 0.0).zip(free).map(|(t, f)| (t - f) / t * 100.0));
    let all: Vec<(String, Option<String>, Option<String>, Storage)> = fs
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|f| {
                    let mount = f.get("mnt_point")?.as_str()?.to_owned();
                    let size = number(f.get("size"))?;
                    let free = number(f.get("free")).or_else(|| Some(size - number(f.get("used"))?))?;
                    let device = f.get("device_name").and_then(Value::as_str).map(str::to_owned);
                    let fs_type = f.get("fs_type").and_then(Value::as_str).map(str::to_owned);
                    Some((
                        mount,
                        device,
                        fs_type,
                        Storage { total: size.max(0.0), free: free.clamp(0.0, size.max(0.0)) },
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let disks = if mounts.is_empty() {
        let mut candidates: Vec<_> = all
            .into_iter()
            .filter(|(m, _, t, s)| {
                !m.is_empty() && !t.as_deref().is_some_and(|t| PSEUDO_FS.contains(&t)) && s.total >= GIB
            })
            .collect();
        // The shortest mount point of a device stays ("/" rather than "/etc/hosts").
        candidates.sort_by(|a, b| shown_mount(&a.0).len().cmp(&shown_mount(&b.0).len()).then_with(|| a.0.cmp(&b.0)));
        let mut out: Vec<(String, Option<String>, Storage)> = Vec::new();
        for (m, device, _, s) in candidates {
            let shown = shown_mount(&m);
            let seen = out.iter().any(|(o, d, _)| {
                *o == shown || device.as_deref().is_some_and(|dev| !dev.is_empty() && d.as_deref() == Some(dev))
            });
            if !seen {
                out.push((shown, device, s));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out.truncate(MAX_DISKS);
        out.into_iter().map(|(mount, _, space)| Disk { mount, space }).collect()
    } else {
        mounts
            .iter()
            .filter_map(|want| {
                let want = want.trim();
                all.iter()
                    .find(|(m, ..)| m == want || shown_mount(m) == want)
                    .map(|(m, _, _, s)| Disk { mount: shown_mount(m), space: *s })
            })
            .collect()
    };
    Ok(Host { cpu_percent: number(cpu.get("total")), mem_percent, mem_free: free, disks })
}

/// The jobs a crontab-ui tile lists from `/api/upcoming` (`{"jobs": [...]}` or the list itself),
/// at most `max`, the soonest first: every job that failed or was missed (`health` `failed` or
/// `missed`) comes before the others, so that it shows red even when other jobs run sooner;
/// the remaining places go to the next jobs.
///
/// # Errors
///
/// Not JSON, or no list of jobs.
pub fn jobs(body: &[u8], max: usize) -> Result<Vec<Job>, ParseError> {
    let v = json(body)?;
    let list = match &v {
        Value::Array(a) => a,
        _ => match v.get("jobs").or_else(|| v.get("upcoming")) {
            Some(Value::Array(a)) => a,
            _ => return Err(ParseError("crontab-ui: the answer has no list of jobs".to_owned())),
        },
    };
    let mut jobs: Vec<Job> = list
        .iter()
        .map(|j| {
            let health = j.get("health").or_else(|| j.get("status")).and_then(Value::as_str).unwrap_or_default();
            let h = health.to_lowercase();
            Job {
                at: time(j.get("at").or_else(|| j.get("next")).or_else(|| j.get("nextRun"))),
                name: j.get("name").and_then(Value::as_str).unwrap_or("?").trim().to_owned(),
                problem: ["fail", "miss", "fehlgeschlagen", "ausgeblieben", "error"].iter().any(|p| h.contains(p)),
            }
        })
        .collect();
    // Keep the order of the answer among jobs without a time.
    let soonest = |j: &Job| j.at.map_or(i64::MAX, |t| t.timestamp_millis());
    jobs.sort_by_key(soonest);
    // Jobs with a problem first (stable: by time among them), then the next ones; shown by time.
    jobs.sort_by_key(|j| !j.problem);
    jobs.truncate(max);
    jobs.sort_by_key(soonest);
    Ok(jobs)
}

/// A text that stands for nothing (backup-ui writes `–` for "never" and "unknown").
fn is_blank(text: &str) -> bool {
    matches!(text.trim(), "" | "–" | "—" | "-")
}

/// How long ago a German relative time of `Intl.RelativeTimeFormat` lies ("vor 12 Minuten",
/// "vor 1 Stunde", "vor 2 Tagen", "gestern", "jetzt").
#[must_use]
pub fn ago(text: &str) -> Option<Duration> {
    let t = text.trim().to_lowercase();
    let fixed = match t.as_str() {
        "jetzt" | "gerade eben" => Some(0),
        "gestern" => Some(86_400),
        "vorgestern" => Some(2 * 86_400),
        "letzte woche" => Some(7 * 86_400),
        "letzten monat" => Some(30 * 86_400),
        "letztes jahr" => Some(365 * 86_400),
        _ => None,
    };
    if let Some(seconds) = fixed {
        return Some(Duration::seconds(seconds));
    }
    let mut words = t.strip_prefix("vor ")?.split_whitespace();
    let n: i64 = words.next()?.parse().ok()?;
    let unit = words.next()?;
    let seconds = [
        ("sek", 1),
        ("min", 60),
        ("std", 3_600),
        ("stunde", 3_600),
        ("tag", 86_400),
        ("woche", 7 * 86_400),
        ("monat", 30 * 86_400),
        ("jahr", 365 * 86_400),
    ]
    .iter()
    .find(|(prefix, _)| unit.starts_with(prefix))?
    .1;
    (words.next().is_none() && (0..=100_000).contains(&n)).then(|| Duration::seconds(n * seconds))
}

/// The fullest target of backup-ui: its percent and name, from `"NAS ds218j 93 %"` (the name,
/// then the percent before `%`), a number (a fraction or percent) or an object with the
/// percent under a usual key and the name under `name` or `target`.
fn fullest(v: Option<&Value>) -> (Option<f64>, Option<String>) {
    let (percent, name) = match v {
        Some(Value::Object(o)) => (
            ["percent", "pct", "usedPercent", "used_percent", "usage", "used", "value"]
                .iter()
                .find_map(|k| number(o.get(*k))),
            ["name", "target"].iter().find_map(|k| o.get(*k).and_then(Value::as_str)).map(str::to_owned),
        ),
        Some(Value::String(s)) if s.contains('%') => {
            let before = s[..s.find('%').unwrap_or(s.len())].trim_end();
            let digits =
                before.len() - before.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ',').len();
            let (name, figure) = before.split_at(before.len() - digits);
            (figure.replace(',', ".").parse::<f64>().ok(), Some(name.trim().to_owned()))
        }
        other => (number(other), None),
    };
    // A fraction (0.81) or percent (81); a percent sign always means percent.
    let fraction = !matches!(v, Some(Value::String(s)) if s.contains('%'));
    let percent =
        percent.filter(|p| p.is_finite()).map(|p| if fraction && p <= 1.0 { p * 100.0 } else { p }.clamp(0.0, 100.0));
    (percent, name.filter(|n| !is_blank(n)))
}

/// The summary of backup-ui `/api/summary`. `lastSuccess` is a German relative time
/// ("vor 3 Stunden"), kept as text and as a duration in its own unit (no clock time is made up
/// from it); a time it gives directly is taken as such.
///
/// # Errors
///
/// Not JSON, or not an object.
pub fn backups(body: &[u8]) -> Result<Backups, ParseError> {
    let v = json(body)?;
    if !v.is_object() {
        return Err(ParseError("backup-ui: the answer is not an object".to_owned()));
    }
    let last = v.get("lastSuccess");
    let last_success = time(last);
    let last_text = last.and_then(Value::as_str).filter(|t| !is_blank(t) && last_success.is_none());
    let (fullest_percent, fullest_name) = fullest(v.get("storageFullest"));
    Ok(Backups {
        ok: count(v.get("ok")),
        warning: count(v.get("warning").or_else(|| v.get("warnings"))),
        overdue: count(v.get("overdue")),
        nodata: count(v.get("nodata").or_else(|| v.get("noData"))),
        last_success,
        last_success_ago: last_text.and_then(ago),
        last_success_text: last_text.map(|t| t.trim().to_owned()),
        fullest_percent,
        fullest_name,
        undocumented: count(v.get("undocumented")),
    })
}

/// Gatus `/api/v1/endpoints/statuses`: the last result of every endpoint.
///
/// # Errors
///
/// Not JSON, or not a list.
pub fn endpoints(body: &[u8]) -> Result<Endpoints, ParseError> {
    let v = json(body)?;
    let list = v.as_array().ok_or_else(|| ParseError("gatus: the answer is not a list".to_owned()))?;
    let (mut up, mut total, mut down, mut sum, mut timed) = (0u32, 0u32, Vec::new(), 0.0, 0u32);
    for e in list {
        let Some(last) = e.get("results").and_then(Value::as_array).and_then(|r| r.last()) else { continue };
        total += 1;
        if last.get("success").and_then(Value::as_bool).unwrap_or(false) {
            up += 1;
        } else {
            let name = e.get("name").and_then(Value::as_str).unwrap_or("?");
            down.push(name.to_owned());
        }
        // Nanoseconds.
        if let Some(d) = number(last.get("duration")).filter(|d| *d >= 0.0) {
            sum += d / 1e6;
            timed += 1;
        }
    }
    down.sort_by_key(|n| n.to_lowercase());
    Ok(Endpoints { up, total, down, mean_ms: (timed > 0).then(|| sum / f64::from(timed)) })
}

/// Argo CD `/api/v1/applications`.
///
/// # Errors
///
/// Not JSON, or no items.
pub fn apps(body: &[u8]) -> Result<Apps, ParseError> {
    let list = items(&json(body)?, "argocd")?;
    let (mut synced, mut healthy, mut problems) = (0u32, 0u32, Vec::new());
    for a in &list {
        let name = str_at(a, &["metadata", "name"]).unwrap_or("?").to_owned();
        let sync = str_at(a, &["status", "sync", "status"]).unwrap_or("Unknown");
        let health = str_at(a, &["status", "health", "status"]).unwrap_or("Unknown");
        synced += u32::from(sync == "Synced");
        healthy += u32::from(health == "Healthy");
        if health != "Healthy" {
            problems.push((name, health.to_owned()));
        } else if sync != "Synced" {
            problems.push((name, sync.to_owned()));
        }
    }
    let rank = |status: &str| u8::from(!matches!(status, "Degraded" | "Missing"));
    problems.sort_by(|a, b| rank(&a.1).cmp(&rank(&b.1)).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    Ok(Apps { total: u32::try_from(list.len()).unwrap_or(u32::MAX), synced, healthy, problems })
}

/// Komodo `GetStacksSummary`.
///
/// # Errors
///
/// Not JSON, or not an object.
pub fn stacks(body: &[u8]) -> Result<Stacks, ParseError> {
    let v = json(body)?;
    if !v.is_object() {
        return Err(ParseError("komodo: the answer is not an object".to_owned()));
    }
    Ok(Stacks {
        total: count(v.get("total")),
        running: count(v.get("running")),
        unhealthy: count(v.get("unhealthy")),
        down: count(v.get("down")),
        stopped: count(v.get("stopped")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities() {
        assert_eq!(quantity("250m"), Some(0.25));
        assert_eq!(quantity("8"), Some(8.0));
        assert_eq!(quantity("1500000000n"), Some(1.5));
        assert_eq!(quantity("2Ki"), Some(2048.0));
        assert_eq!(quantity("1e3"), Some(1000.0));
        assert_eq!(quantity("3G"), Some(3e9));
        assert_eq!(quantity("x"), None);
        assert_eq!(quantity("1Zi"), None);
    }

    #[test]
    fn a_cluster_sums_its_nodes() {
        let nodes = br#"{"items":[
            {"metadata":{"name":"a"},"status":{"capacity":{"cpu":"4","memory":"8Gi"},"conditions":[{"type":"Ready","status":"True"}]}},
            {"metadata":{"name":"b"},"status":{"capacity":{"cpu":"4","memory":"8Gi"},"conditions":[{"type":"Ready","status":"False"}]}}]}"#;
        let metrics = br#"{"items":[{"usage":{"cpu":"1000m","memory":"4Gi"}},{"usage":{"cpu":"1","memory":"2Gi"}}]}"#;
        let longhorn = br#"{"items":[{"status":{"diskStatus":{"d1":{"storageMaximum":1000,"storageAvailable":250},
            "d2":{"storageMaximum":"1000","storageAvailable":750}}}},{"status":{}}]}"#;
        let c = cluster(nodes, Some(metrics), Some(longhorn)).unwrap();
        assert_eq!((c.cpu_percent, c.mem_percent), (Some(25.0), Some(37.5)));
        assert_eq!(c.mem_free, Some(10.0 * GIB));
        assert_eq!((c.nodes, c.nodes_ready), (2, 1));
        assert_eq!(c.longhorn, Some(Storage { total: 2000.0, free: 1000.0 }));
        assert_eq!(c.longhorn.unwrap().used_percent(), 50.0);
        // Without metrics the node count still shows.
        let c = cluster(nodes, None, None).unwrap();
        assert_eq!((c.cpu_percent, c.mem_free, c.nodes, c.longhorn), (None, None, 2, None));
        assert!(cluster(b"{}", None, None).is_err());
        assert!(cluster(b"<html>", None, None).is_err());
    }

    #[test]
    fn a_host_shows_its_real_disks() {
        let cpu = br#"{"total": 12.5}"#;
        let mem = br#"{"total": 16000000000, "available": 9000000000, "used": 7000000000, "percent": 43.7}"#;
        let fs = br#"[
            {"device_name":"/dev/sda1","fs_type":"ext4","mnt_point":"/rootfs","size":50000000000,"used":20000000000,"free":30000000000},
            {"device_name":"/dev/sda1","fs_type":"ext4","mnt_point":"/rootfs/etc/hosts","size":50000000000,"used":20000000000},
            {"device_name":"/dev/sdb1","fs_type":"xfs","mnt_point":"/rootfs/data","size":500000000000,"used":440000000000},
            {"device_name":"shm","fs_type":"tmpfs","mnt_point":"/dev/shm","size":64000000,"used":0},
            {"device_name":"/dev/sdc1","fs_type":"ext4","mnt_point":"/boot","size":500000000,"used":100000000}]"#;
        let h = host(cpu, mem, fs, &[]).unwrap();
        assert_eq!((h.cpu_percent, h.mem_percent, h.mem_free), (Some(12.5), Some(43.7), Some(9e9)));
        let mounts: Vec<_> = h.disks.iter().map(|d| d.mount.as_str()).collect();
        assert_eq!(mounts, ["/", "/data"], "bind mounts, pseudo file systems and small disks are left out");
        assert_eq!(h.disks[1].space, Storage { total: 5e11, free: 6e10 });
        // Chosen mounts, in their order, also small ones.
        let h = host(cpu, mem, fs, &["/boot".into(), "/data".into(), "/nope".into()]).unwrap();
        let mounts: Vec<_> = h.disks.iter().map(|d| d.mount.as_str()).collect();
        assert_eq!(mounts, ["/boot", "/data"]);
        // Memory without `percent` or `available`.
        let h = host(b"{}", br#"{"total": 100, "used": 25}"#, b"[]", &[]).unwrap();
        assert_eq!((h.cpu_percent, h.mem_percent, h.mem_free), (None, Some(25.0), Some(75.0)));
    }

    #[test]
    fn jobs_are_sorted_and_problems_found() {
        let body = br#"{"jobs":[
            {"at":"2026-11-28T18:00:00+01:00","name":"renovate","runnerLabel":"k3s","health":"ok"},
            {"at":1796000000,"name":"cert-check","health":"failed"},
            {"at":"2026-11-28T15:30:00Z","name":"mirror","health":"Missed"},
            {"name":"no-time"}]}"#;
        let j = jobs(body, 3).unwrap();
        let names: Vec<_> = j.iter().map(|j| (j.name.as_str(), j.problem)).collect();
        assert_eq!(names, [("mirror", true), ("renovate", false), ("cert-check", true)]);
        assert_eq!(j[0].at.unwrap().to_rfc3339(), "2026-11-28T15:30:00+00:00");
        assert_eq!(jobs(br#"[{"name":"x","at":1796000000000}]"#, 3).unwrap()[0].at.unwrap().timestamp(), 1_796_000_000);
        assert!(jobs(br#"{"x":1}"#, 3).is_err());
        // A failed nightly job after three hourly ones still shows, in its place by time.
        let body = br#"{"jobs":[
            {"name":"hourly-a","at":"2026-11-28T16:00:00Z","health":"ok"},
            {"name":"hourly-b","at":"2026-11-28T16:05:00Z","health":"ok"},
            {"name":"hourly-c","at":"2026-11-28T16:10:00Z","health":"running"},
            {"name":"nightly-backup","at":"2026-11-29T03:00:00Z","health":"failed"},
            {"name":"weekly","at":"2026-11-30T03:00:00Z","health":"missed"}]}"#;
        let names: Vec<_> = jobs(body, 3).unwrap().into_iter().map(|j| (j.name, j.problem)).collect();
        assert_eq!(
            names,
            [("hourly-a".into(), false), ("nightly-backup".into(), true), ("weekly".into(), true)],
            "problems first, then the next job; shown by time"
        );
    }

    #[test]
    fn backups_take_counts_or_lists() {
        // The answer of backup-ui as it is (Homelab, 28.11.2026).
        let b = backups(
            "{\"generatedAt\":\"2026-11-28T15:30:00.000Z\",\"status\":\"1 System braucht Aufmerksamkeit\",\"ok\":50,\
             \"warning\":2,\"overdue\":2,\"nodata\":25,\"undocumented\":3,\"lastSuccess\":\"vor 1 Stunde\",\
             \"storageFullest\":\"NAS ds218j 93 %\",\"url\":\"https://backup-ui.example.internal/\"}"
                .as_bytes(),
        )
        .unwrap();
        assert_eq!((b.on_schedule(), b.total(), b.undocumented), (50, 79, 3), "im Plan 50/79");
        // The relative text stays what it is: no clock time is made up from generatedAt.
        assert_eq!(b.last_success, None);
        assert_eq!(
            (b.last_success_ago, b.last_success_text.as_deref()),
            (Some(Duration::hours(1)), Some("vor 1 Stunde"))
        );
        assert_eq!((b.fullest_percent, b.fullest_name.as_deref()), (Some(93.0), Some("NAS ds218j")));
        // Never, and no time to count from.
        let b = backups("{\"lastSuccess\":\"–\",\"storageFullest\":\"–\"}".as_bytes()).unwrap();
        assert_eq!((b.last_success, b.last_success_text, b.fullest_percent, b.fullest_name), (None, None, None, None));
        assert_eq!(b.last_success_ago, None);
        let b = backups("{\"lastSuccess\":\"irgendwann\"}".as_bytes()).unwrap();
        assert_eq!((b.last_success_ago, b.last_success_text.as_deref()), (None, Some("irgendwann")));
        // Other shapes.
        let b = backups(
            br#"{"ok":12,"warning":["a","b"],"overdue":1,"nodata":0,"lastSuccess":"2026-11-28T03:12:00Z",
                 "storageFullest":{"target":"nas","percent":81.4},"undocumented":[{"name":"x"}]}"#,
        )
        .unwrap();
        assert_eq!((b.ok, b.warning, b.overdue, b.nodata, b.undocumented), (12, 2, 1, 0, 1));
        assert_eq!((b.on_schedule(), b.total()), (12, 15));
        assert_eq!(b.fullest_percent, Some(81.4));
        assert!(b.last_success.is_some());
        let b = backups(br#"{"storageFullest":0.5,"lastSuccess":{"job":"x","at":1796000000}}"#).unwrap();
        assert_eq!((b.fullest_percent, b.total()), (Some(50.0), 0));
        assert!(b.last_success.is_some());
        assert!(backups(b"[]").is_err());
    }

    #[test]
    fn german_relative_times_are_read() {
        let h = |n: i64| Some(Duration::hours(n));
        assert_eq!(ago("vor 1 Stunde"), h(1));
        assert_eq!(ago(" Vor 3 Stunden "), h(3));
        assert_eq!(ago("vor 12 Minuten"), Some(Duration::minutes(12)));
        assert_eq!(ago("vor 2 Tagen"), h(48));
        assert_eq!(ago("gestern"), h(24));
        assert_eq!(ago("jetzt"), h(0));
        for text in ["–", "in 3 Stunden", "vor drei Stunden", "vor 3 Stunden und mehr", "3 hours ago", ""] {
            assert_eq!(ago(text), None, "{text}");
        }
    }

    #[test]
    fn endpoints_by_their_last_result() {
        let body = br#"[
            {"name":"jellyfin","results":[{"success":true,"duration":1000000},{"success":false,"duration":3000000}]},
            {"name":"argo","results":[{"success":true,"duration":5000000}]},
            {"name":"Alpha","results":[{"success":false}]},
            {"name":"new","results":[]}]"#;
        let e = endpoints(body).unwrap();
        assert_eq!((e.up, e.total), (1, 3));
        assert_eq!(e.down, ["Alpha", "jellyfin"]);
        assert_eq!(e.mean_ms, Some(4.0));
        assert!(endpoints(b"{}").is_err());
    }

    #[test]
    fn apps_and_stacks() {
        let a = apps(
            br#"{"items":[
            {"metadata":{"name":"b"},"status":{"sync":{"status":"OutOfSync"},"health":{"status":"Healthy"}}},
            {"metadata":{"name":"a"},"status":{"sync":{"status":"Synced"},"health":{"status":"Healthy"}}},
            {"metadata":{"name":"z"},"status":{"sync":{"status":"Synced"},"health":{"status":"Degraded"}}}]}"#,
        )
        .unwrap();
        assert_eq!((a.total, a.synced, a.healthy), (3, 2, 2));
        assert_eq!(a.problems, [("z".to_owned(), "Degraded".to_owned()), ("b".to_owned(), "OutOfSync".to_owned())]);
        assert_eq!(apps(br#"{"items":null}"#).unwrap().total, 0);
        let s = stacks(br#"{"total":26,"running":24,"stopped":1,"down":1,"unhealthy":0,"unknown":0}"#).unwrap();
        assert_eq!(s, Stacks { total: 26, running: 24, unhealthy: 0, down: 1, stopped: 1 });
    }
}
