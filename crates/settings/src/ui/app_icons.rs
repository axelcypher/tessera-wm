//! The icons of the apps on the *App rules* page, read on a background thread (the files may be
//! on a slow drive) and kept as textures. Every app of the list (and every app of a group) asks
//! for its icon, whether it runs or not: the executable is looked for in the rule's own `path`,
//! the running processes, the registry and the Start menu (`crate::platform::app_icons`). An app
//! whose icon is not
//! found gets a letter tile (drawn by the page) and is asked for again later: when it starts or
//! its rule names another path, else after a wait that doubles with every attempt.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui;
use tessera_common::app_icon::IconImage;
use toml::{Table, Value};

use crate::app_rules::{self, App};
use crate::platform::IconQuery;
use crate::rules::{self, MatchOp, OpenWindow};

/// The size the icons are read at (they are drawn at 22 px; twice that for high DPI).
const ICON_SIZE: i32 = 48;

/// The wait before a missing icon is looked for again the first time; it doubles with every
/// further attempt, up to [`RETRY_MAX`].
const RETRY_FIRST: Duration = Duration::from_secs(30);
/// The longest wait between two attempts.
const RETRY_MAX: Duration = Duration::from_secs(16 * 60);
/// Attempts after which only a change looks again (the app starts, its rules name a new path):
/// an icon that is not to be found does not cost a full search every [`RETRY_MAX`] forever.
const TIMED_ATTEMPTS: u32 = 6;

/// An app of the page whose icon is wanted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct IconRequest {
    /// The executable's file name in lower case (the key of the icon).
    pub exe: String,
    /// Full paths of the executable named by the app's rules.
    pub paths: Vec<String>,
    /// Whether a window of the app is open.
    pub running: bool,
}

/// What was known when an icon was last looked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Attempt {
    /// The attempts that found nothing so far.
    failed: u32,
    /// The paths of the request.
    paths: Vec<String>,
    /// Whether the app ran.
    running: bool,
}

enum Slot {
    Pending(Attempt),
    Missing(Attempt, Instant),
    Ready(egui::TextureHandle),
}

type Batch = Vec<(String, Option<IconImage>)>;

/// The icons read so far, by lower-case executable name.
#[derive(Default)]
pub(crate) struct AppIcons {
    icons: HashMap<String, Slot>,
    loading: Option<Receiver<Batch>>,
}

impl std::fmt::Debug for AppIcons {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ready = self.icons.values().filter(|s| matches!(s, Slot::Ready(_))).count();
        f.debug_struct("AppIcons").field("known", &self.icons.len()).field("ready", &ready).finish()
    }
}

impl AppIcons {
    /// The texture of the executable `exe`, if it was read.
    pub(crate) fn get(&self, exe: &str) -> Option<&egui::TextureHandle> {
        match self.icons.get(&exe.to_lowercase()) {
            Some(Slot::Ready(t)) => Some(t),
            _ => None,
        }
    }

    /// The texture of the app `app` (whose entries are in `own`), if it was read.
    pub(crate) fn of_app(&self, own: &[Value], app: &App) -> Option<&egui::TextureHandle> {
        icon_key(own, app).and_then(|k| self.get(&k))
    }

    /// The texture of the app `m` of a group, if it was read.
    pub(crate) fn of_member(&self, m: &Value) -> Option<&egui::TextureHandle> {
        member_icon_key(m).and_then(|k| self.get(&k))
    }

    /// Takes the icons the background thread has read, and starts reading the icons of `wanted`
    /// that are not known yet or are due for another attempt (one batch at a time).
    pub(crate) fn update(&mut self, ctx: &egui::Context, wanted: &[IconRequest]) {
        self.update_at(ctx, wanted, Instant::now());
    }

    fn update_at(&mut self, ctx: &egui::Context, wanted: &[IconRequest], now: Instant) {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(batch) => {
                    for (name, icon) in batch {
                        let slot = match (icon, self.icons.remove(&name)) {
                            (Some(i), _) => Slot::Ready(texture(ctx, &name, &i)),
                            (None, Some(Slot::Pending(a))) => Slot::Missing(Attempt { failed: a.failed + 1, ..a }, now),
                            (None, _) => Slot::Missing(Attempt { failed: 1, ..Attempt::default() }, now),
                        };
                        self.icons.insert(name, slot);
                    }
                    self.loading = None;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    for slot in self.icons.values_mut() {
                        if let Slot::Pending(a) = slot {
                            *slot = Slot::Missing(Attempt { failed: a.failed + 1, ..std::mem::take(a) }, now);
                        }
                    }
                }
            }
        }
        let mut due: Vec<&IconRequest> = Vec::new();
        let mut next: Option<Duration> = None;
        for request in wanted {
            if request.exe.is_empty() || due.iter().any(|d| d.exe == request.exe) {
                continue;
            }
            match self.icons.get(&request.exe) {
                None => due.push(request),
                Some(Slot::Missing(last, at)) => {
                    let waited = now.saturating_duration_since(*at);
                    if retry_due(last, waited, request) {
                        due.push(request);
                    } else if let Some(left) = timed_retry_in(last, waited) {
                        next = Some(next.map_or(left, |n| n.min(left)));
                    }
                }
                Some(_) => {}
            }
        }
        if due.is_empty() {
            if let Some(left) = next {
                ctx.request_repaint_after(left);
            }
            return;
        }
        let queries: Vec<IconQuery> =
            due.iter().map(|r| IconQuery { exe: r.exe.clone(), paths: r.paths.clone() }).collect();
        for r in &due {
            let failed = match self.icons.get(&r.exe) {
                Some(Slot::Missing(a, _)) => a.failed,
                _ => 0,
            };
            let attempt = Attempt { failed, paths: r.paths.clone(), running: r.running };
            self.icons.insert(r.exe.clone(), Slot::Pending(attempt));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("app-icons".into()).spawn(move || {
            let _ = tx.send(crate::platform::app_icons(&queries, ICON_SIZE));
        });
        match spawned {
            Ok(_) => {
                self.loading = Some(rx);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(e) => {
                tracing::warn!("cannot read the application icons: {e}");
                for slot in self.icons.values_mut() {
                    if let Slot::Pending(a) = slot {
                        *slot = Slot::Missing(Attempt { failed: a.failed + 1, ..std::mem::take(a) }, now);
                    }
                }
            }
        }
    }
}

/// The wait after `failed` attempts that found nothing: [`RETRY_FIRST`], doubling with every
/// further attempt up to [`RETRY_MAX`].
fn backoff(failed: u32) -> Duration {
    let doublings = failed.saturating_sub(1).min(10);
    RETRY_FIRST.saturating_mul(1 << doublings).min(RETRY_MAX)
}

/// When the next timed attempt for an icon that `last` did not find is due, `waited` after it;
/// `None` after the [`TIMED_ATTEMPTS`] (P15v4-M1: no repaint is scheduled for it then, only a
/// change brings it back).
fn timed_retry_in(last: &Attempt, waited: Duration) -> Option<Duration> {
    (last.failed < TIMED_ATTEMPTS).then(|| backoff(last.failed).saturating_sub(waited))
}

/// Whether an icon that `last` did not find is looked for again after `waited`: when the app
/// has started since, when its rules name a path that was not tried, or after the back-off (for
/// the first [`TIMED_ATTEMPTS`] attempts only).
fn retry_due(last: &Attempt, waited: Duration, now: &IconRequest) -> bool {
    (now.running && !last.running)
        || now.paths.iter().any(|p| !last.paths.contains(p))
        || (last.failed < TIMED_ATTEMPTS && waited >= backoff(last.failed))
}

/// The icons the apps `apps` (whose entries are in `own`) ask for, for a group those of each of
/// its apps; `windows` are the open windows (empty while the daemon does not run).
pub(crate) fn requests(own: &[Value], apps: &[App], windows: &[OpenWindow]) -> Vec<IconRequest> {
    let mut out: Vec<IconRequest> = Vec::new();
    let mut add = |exe: String, paths: Vec<String>| {
        let paths: Vec<String> = paths.into_iter().filter(|p| file_name_is(p, &exe)).collect();
        let running = windows.iter().any(|w| w.exe.eq_ignore_ascii_case(&exe));
        match out.iter_mut().find(|r| r.exe == exe) {
            Some(r) => {
                r.running |= running;
                for p in paths {
                    if !r.paths.contains(&p) {
                        r.paths.push(p);
                    }
                }
            }
            None => out.push(IconRequest { exe, paths, running }),
        }
    };
    for app in apps {
        if app.is_group() {
            let group = app.rules.first().and_then(|i| own.get(*i)).and_then(Value::as_table);
            for m in group.map(app_rules::members).unwrap_or_default() {
                if let Some(exe) = member_icon_key(m) {
                    add(exe, rule_path(&app_rules::member_table(m)).into_iter().collect());
                }
            }
            continue;
        }
        let Some(exe) = icon_key(own, app) else { continue };
        add(exe, app_paths(own, app));
    }
    out
}

/// The key of the icon of `app`: its executable in lower case, else the file name of the full
/// path its rule names (none for a group: its apps have icons of their own).
pub(crate) fn icon_key(own: &[Value], app: &App) -> Option<String> {
    if let Some(exe) = app.exe.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        return Some(exe.to_lowercase());
    }
    if app.other || app.is_group() {
        return None;
    }
    app_paths(own, app).first().map(|p| file_name(p).to_lowercase()).filter(|n| !n.is_empty())
}

/// The key of the icon of the app `m` of a group: its plain executable in lower case, else the
/// file name of the full path it names.
pub(crate) fn member_icon_key(m: &Value) -> Option<String> {
    if let Some(exe) = app_rules::member_exe(m).map(str::trim).filter(|e| !e.is_empty()) {
        return Some(exe.to_lowercase());
    }
    rule_path(&app_rules::member_table(m)).map(|p| file_name(&p).to_lowercase()).filter(|n| !n.is_empty())
}

/// The full paths the entries of `app` name exactly, in file order.
fn app_paths(own: &[Value], app: &App) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for i in &app.rules {
        if let Some(p) = own.get(*i).and_then(Value::as_table).and_then(rule_path)
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// The full path the `path` condition of the rule `t` names exactly: a plain string or a single
/// `equals`, not negated, that is a full path (`C:\…` or `\\server\…`).
pub(crate) fn rule_path(t: &Table) -> Option<String> {
    let m = rules::simple_matcher(t.get("path")?)?;
    if m.op != MatchOp::Equals || m.negate {
        return None;
    }
    let p = m.text.trim();
    let b = p.as_bytes();
    let drive = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    let unc = p.starts_with(r"\\") && p.len() > 2;
    ((drive || unc) && !file_name(p).is_empty()).then(|| p.to_owned())
}

/// The file name of a path (`\` or `/` separated).
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or_default()
}

fn file_name_is(path: &str, exe: &str) -> bool {
    file_name(path).eq_ignore_ascii_case(exe) || app_rules::exe_stem(file_name(path)).eq_ignore_ascii_case(exe)
}

/// A texture of premultiplied BGRA pixels.
fn texture(ctx: &egui::Context, name: &str, icon: &IconImage) -> egui::TextureHandle {
    let rgba: Vec<u8> = icon.pixels.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let size = usize::try_from(icon.size).unwrap_or(0);
    let image = if rgba.len() == size * size * 4 {
        egui::ColorImage::from_rgba_premultiplied([size, size], &rgba)
    } else {
        egui::ColorImage::new([1, 1], vec![egui::Color32::TRANSPARENT])
    };
    ctx.load_texture(format!("app-icon-{name}"), image, egui::TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn rules_of(text: &str) -> Vec<Value> {
        let t: Table = toml::from_str(text).unwrap();
        t.get("rules").and_then(Value::as_array).cloned().unwrap_or_default()
    }

    fn request(exe: &str) -> IconRequest {
        IconRequest { exe: exe.into(), ..IconRequest::default() }
    }

    #[test]
    fn icons_become_textures() {
        let ctx = egui::Context::default();
        let mut icons = AppIcons::default();
        let (tx, rx) = std::sync::mpsc::channel();
        icons.loading = Some(rx);
        icons.icons.insert("a.exe".into(), Slot::Pending(Attempt::default()));
        icons.icons.insert("b.exe".into(), Slot::Pending(Attempt { failed: 2, ..Attempt::default() }));
        let pixel = IconImage { size: 1, pixels: vec![10, 20, 30, 255] };
        tx.send(vec![("a.exe".into(), Some(pixel)), ("b.exe".into(), None)]).unwrap();
        let now = Instant::now();
        icons.update_at(&ctx, &[], now);
        assert!(icons.get("A.EXE").is_some(), "ignoring case");
        assert!(icons.get("b.exe").is_none());
        assert!(matches!(icons.icons.get("b.exe"), Some(Slot::Missing(a, _)) if a.failed == 3), "one more failure");
        assert!(icons.loading.is_none());
        // Nothing due: no thread.
        icons.update_at(&ctx, &[request("a.exe"), request("b.exe")], now + Duration::from_secs(1));
        assert!(icons.loading.is_none());
        assert!(matches!(icons.icons.get("b.exe"), Some(Slot::Missing(..))));
    }

    /// P15v4-M1, P15v5-N1: an icon whose timed attempts are used up schedules no repaint (a
    /// zero wait would redraw the page for ever); one with a timed attempt left schedules one for
    /// when it is due.
    #[test]
    fn a_given_up_icon_schedules_no_repaint() {
        let repaint_after = |failed: u32, waited: Duration| {
            let ctx = egui::Context::default();
            let mut icons = AppIcons::default();
            let at = Instant::now();
            icons.icons.insert("b.exe".into(), Slot::Missing(Attempt { failed, ..Attempt::default() }, at));
            // egui repaints its first passes by itself: settle it first (an empty pass then
            // requests nothing).
            let delay = |out: &egui::FullOutput| {
                out.viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay)
            };
            for _ in 0..5 {
                if delay(&ctx.run(egui::RawInput::default(), |_| {})) == Duration::MAX {
                    break;
                }
            }
            assert_eq!(delay(&ctx.run(egui::RawInput::default(), |_| {})), Duration::MAX, "settled");
            let out = ctx.run(egui::RawInput::default(), |c| icons.update_at(c, &[request("b.exe")], at + waited));
            assert!(icons.loading.is_none(), "nothing due");
            delay(&out)
        };
        assert_eq!(repaint_after(TIMED_ATTEMPTS, Duration::from_secs(3600)), Duration::MAX, "no repaint");
        let delay = repaint_after(2, Duration::from_secs(10));
        assert!(delay > Duration::from_secs(40) && delay <= backoff(2), "{delay:?}");
    }

    #[test]
    fn missing_icons_are_asked_for_again_when_due() {
        let ctx = egui::Context::default();
        let mut icons = AppIcons::default();
        let at = Instant::now();
        icons.icons.insert("b.exe".into(), Slot::Missing(Attempt { failed: 1, ..Attempt::default() }, at));
        icons.update_at(&ctx, &[request("b.exe")], at + Duration::from_secs(5));
        assert!(icons.loading.is_none(), "too early");
        icons.update_at(&ctx, &[request("b.exe")], at + RETRY_FIRST);
        assert!(icons.loading.is_some(), "after the back-off");
        assert!(matches!(icons.icons.get("b.exe"), Some(Slot::Pending(a)) if a.failed == 1));
    }

    #[test]
    fn the_wait_doubles_up_to_a_limit() {
        assert_eq!(backoff(0), RETRY_FIRST);
        assert_eq!(backoff(1), RETRY_FIRST);
        assert_eq!(backoff(2), RETRY_FIRST * 2);
        assert_eq!(backoff(3), RETRY_FIRST * 4);
        assert_eq!(backoff(6), RETRY_MAX);
        assert_eq!(backoff(u32::MAX), RETRY_MAX);
    }

    #[test]
    fn a_started_app_or_a_new_path_is_retried_at_once() {
        let last = Attempt { failed: 4, paths: vec![r"C:\a\b.exe".into()], running: false };
        let same = IconRequest { exe: "b.exe".into(), paths: vec![r"C:\a\b.exe".into()], running: false };
        assert!(!retry_due(&last, Duration::from_secs(1), &same));
        assert!(retry_due(&last, backoff(4), &same));
        assert!(retry_due(&last, Duration::ZERO, &IconRequest { running: true, ..same.clone() }), "started");
        let moved = IconRequest { paths: vec![r"D:\b.exe".into()], ..same.clone() };
        assert!(retry_due(&last, Duration::ZERO, &moved), "another path");
        let still_running = Attempt { running: true, ..last.clone() };
        assert!(!retry_due(&still_running, Duration::ZERO, &IconRequest { running: true, ..same.clone() }));
        // P15v3-N2: after the timed attempts only a change looks again.
        let given_up = Attempt { failed: TIMED_ATTEMPTS, ..last.clone() };
        assert!(!retry_due(&given_up, Duration::from_secs(24 * 3600), &same));
        // P15v4-M1: and no repaint is scheduled for it (a zero wait would repaint for ever).
        assert_eq!(timed_retry_in(&given_up, Duration::from_secs(3600)), None);
        assert_eq!(timed_retry_in(&last, Duration::from_secs(1)), Some(backoff(4) - Duration::from_secs(1)));
        assert!(retry_due(&given_up, Duration::ZERO, &IconRequest { running: true, ..same.clone() }), "started");
        assert!(retry_due(&given_up, Duration::ZERO, &moved), "another path");
    }

    #[test]
    fn rule_paths_are_plain_full_paths() {
        let path = |v: &str| rule_path(&toml::from_str::<Table>(&format!("path = {v}")).unwrap());
        assert_eq!(path(r"'C:\Apps\x.exe'").as_deref(), Some(r"C:\Apps\x.exe"));
        assert_eq!(path(r"{ equals = 'D:/x.exe' }").as_deref(), Some("D:/x.exe"));
        assert_eq!(path(r"'\\server\share\x.exe'").as_deref(), Some(r"\\server\share\x.exe"));
        assert_eq!(path(r"{ starts_with = 'C:' }"), None, "not exact");
        assert_eq!(path(r"{ equals = 'C:\x.exe', negate = true }"), None, "negated");
        assert_eq!(path("'x.exe'"), None, "not a full path");
        assert_eq!(path(r"'C:\Apps\'"), None, "no file");
        assert_eq!(path(r"['C:\a.exe', 'C:\b.exe']"), None, "a list");
        assert_eq!(rule_path(&Table::new()), None);
    }

    #[test]
    fn every_app_asks_for_its_icon() {
        let own = rules_of(
            r#"
            [[rules]]
            exe = "Discord.exe"
            [[rules]]
            exe = "discord.exe"
            path = 'C:\Apps\Discord.exe'
            [[rules]]
            exe = "chrome.exe"
            path = { starts_with = "C:" }
            [[rules]]
            exe = "obs64.exe"
            path = 'C:\Other\notobs.exe'
            [[rules]]
            path = 'C:\Tools\Tool.exe'
            [[rules]]
            class = "Dialog"
            "#,
        );
        let apps = app_rules::apps(&own);
        let window = OpenWindow {
            id: 1,
            exe: "Chrome.exe".into(),
            class: String::new(),
            title: String::new(),
            location: String::new(),
            monitor: None,
            workspace: None,
            floating: false,
        };
        let mut got = requests(&own, &apps, &[window]);
        got.sort_by(|a, b| a.exe.cmp(&b.exe));
        let want = |exe: &str, paths: &[&str], running| IconRequest {
            exe: exe.into(),
            paths: paths.iter().map(|p| (*p).to_owned()).collect(),
            running,
        };
        assert_eq!(
            got,
            [
                want("chrome.exe", &[], true),
                want("discord.exe", &[r"C:\Apps\Discord.exe"], false),
                want("obs64.exe", &[], false),
                want("tool.exe", &[r"C:\Tools\Tool.exe"], false),
            ],
            "running apps and the others; a path of another file is not used; no icon for window rules"
        );
        let tool = apps.iter().find(|a| a.exe.is_none() && !a.other).unwrap();
        assert_eq!(icon_key(&own, tool).as_deref(), Some("tool.exe"));
        let other = apps.iter().find(|a| a.other).unwrap();
        assert_eq!(icon_key(&own, other), None);
    }
}
