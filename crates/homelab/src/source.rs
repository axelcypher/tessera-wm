//! The homelab source: one thread that fetches every planned [`TileQuery`] at its `refresh`
//! interval and posts the results to a [`TileSink`].
//!
//! Every fetch runs on a short-lived worker thread, so a slow system delays only its own tile;
//! a query has at most one fetch in flight, and the next one is due `refresh` after the last one
//! finished. While the source is paused (nobody can see the tiles: fullscreen, lock screen,
//! battery, `tesserac fx pause`) nothing is fetched; on resume the tiles whose fetch fell due in
//! the meantime are fetched at once. A new plan fetches new queries at once. A query that leaves
//! the plan *rests* for [`REST`]: it is not fetched, but its state stays (when it is due, since
//! when it fails, a fetch in flight, whose result is still posted). Planned again within that
//! time, it goes on where it was: due at its usual turn (at once if that has passed), never a
//! second fetch beside one in flight, and the same `failing_since`. So a tile that is hidden and
//! shown again shortly after (another page of a Stream Deck, a monitor that was covered) does not
//! ask its system again ahead of time. After [`REST`] the query is forgotten.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use crate::data::TileData;
use crate::fetch::{Fetch, Secrets, TileError, TileQuery, fetch_tile};

/// The result of a fetch.
#[derive(Debug, Clone, PartialEq)]
pub struct TileResult {
    /// The figures, or why there are none.
    pub data: Result<TileData, TileError>,
    /// When the fetch finished.
    pub at: DateTime<Utc>,
    /// Since when the fetches of this query fail (`None` while they succeed).
    pub failing_since: Option<DateTime<Utc>>,
}

/// Where the source delivers its results; called on its thread.
pub trait TileSink: Send + Sync + 'static {
    /// The latest result of `query`.
    fn post(&self, query: TileQuery, result: TileResult);

    /// A thread of the source (`name`) panicked and ended.
    fn panicked(&self, name: &str) {
        let _ = name;
    }
}

#[derive(Debug)]
enum Command {
    Plan(Vec<TileQuery>),
    Pause(bool),
    Refresh(Box<TileQuery>),
    Done(Box<(TileQuery, Result<TileData, TileError>)>),
    Stop,
}

/// Handle of the source thread; dropping it stops the thread.
#[derive(Debug)]
pub struct TileThread {
    tx: Sender<Command>,
}

/// How long a query that left the plan keeps its state.
pub const REST: Duration = Duration::from_secs(600);

#[derive(Debug)]
struct Planned {
    due: Instant,
    in_flight: bool,
    failing_since: Option<DateTime<Utc>>,
    /// Since when the query is out of the plan (`None` while planned).
    resting: Option<Instant>,
}

impl Planned {
    /// Planned and due, without a fetch in flight.
    fn ready(&self, now: Instant) -> bool {
        self.resting.is_none() && !self.in_flight && self.due <= now
    }
}

struct Context {
    fetch: Arc<dyn Fetch>,
    secrets: Arc<dyn Secrets>,
    sink: Arc<dyn TileSink>,
    tx: Sender<Command>,
    prefix: String,
}

fn spawn_named(name: String, sink: Arc<dyn TileSink>, work: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    let thread_name = name.clone();
    std::thread::Builder::new().name(name).spawn(move || {
        if catch_unwind(AssertUnwindSafe(work)).is_err() {
            sink.panicked(&thread_name);
        }
    })?;
    Ok(())
}

impl TileThread {
    /// Starts the source with `queries`, paused if `paused`; threads are named
    /// `<prefix>-homelab` and `<prefix>-homelab-fetch`.
    ///
    /// # Errors
    ///
    /// The thread cannot be started.
    pub fn spawn(
        prefix: &str,
        fetch: Arc<dyn Fetch>,
        secrets: Arc<dyn Secrets>,
        sink: Arc<dyn TileSink>,
        queries: Vec<TileQuery>,
        paused: bool,
    ) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let context = Context { fetch, secrets, sink: Arc::clone(&sink), tx: tx.clone(), prefix: prefix.to_owned() };
        spawn_named(format!("{prefix}-homelab"), sink, move || run(&context, &rx, queries, paused))?;
        Ok(Self { tx })
    }

    /// Fetches these queries from now on.
    pub fn plan(&self, queries: Vec<TileQuery>) {
        let _ = self.tx.send(Command::Plan(queries));
    }

    /// Pauses (nobody can see the tiles) or resumes.
    pub fn pause(&self, paused: bool) {
        let _ = self.tx.send(Command::Pause(paused));
    }

    /// Fetches `query` now instead of at its next turn (a planned query without a fetch in
    /// flight; while paused, at once on resume). Asks the system no more often than a click
    /// can.
    pub fn refresh(&self, query: TileQuery) {
        let _ = self.tx.send(Command::Refresh(Box::new(query)));
    }
}

impl Drop for TileThread {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Stop);
    }
}

fn set_plan(planned: &mut HashMap<TileQuery, Planned>, queries: Vec<TileQuery>, now: Instant) {
    // First forget what rested long enough, so that it comes back fresh, however long nothing
    // else happened in the meantime.
    forget_rested(planned, now);
    for (q, p) in planned.iter_mut() {
        if queries.contains(q) {
            p.resting = None;
        } else if p.resting.is_none() {
            p.resting = Some(now);
        }
    }
    for q in queries {
        planned.entry(q).or_insert(Planned { due: now, in_flight: false, failing_since: None, resting: None });
    }
}

/// Forgets the queries that rested for [`REST`] (unless a fetch is in flight: its result comes
/// first).
fn forget_rested(planned: &mut HashMap<TileQuery, Planned>, now: Instant) {
    planned.retain(|_, p| p.in_flight || p.resting.is_none_or(|since| now.saturating_duration_since(since) < REST));
}

fn run(ctx: &Context, rx: &Receiver<Command>, queries: Vec<TileQuery>, mut paused: bool) {
    let mut planned = HashMap::new();
    set_plan(&mut planned, queries, Instant::now());
    loop {
        let now = Instant::now();
        if !paused {
            for (q, p) in planned.iter_mut().filter(|(_, p)| p.ready(now)) {
                p.in_flight = true;
                let (q, fetch, secrets, tx) =
                    (q.clone(), Arc::clone(&ctx.fetch), Arc::clone(&ctx.secrets), ctx.tx.clone());
                let started = spawn_named(format!("{}-homelab-fetch", ctx.prefix), Arc::clone(&ctx.sink), move || {
                    let result = fetch_tile(&q, fetch.as_ref(), secrets.as_ref());
                    let _ = tx.send(Command::Done(Box::new((q, result))));
                });
                if let Err(e) = started {
                    tracing::warn!("cannot start a homelab fetch: {e}");
                    p.in_flight = false;
                    p.due = now + Duration::from_secs(5);
                }
            }
        }
        let next = (!paused)
            .then(|| planned.values().filter(|p| p.resting.is_none() && !p.in_flight).map(|p| p.due).min())
            .flatten();
        let command = match next {
            Some(due) => match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(c) => c,
                Err(_) => return,
            },
        };
        match command {
            Command::Plan(queries) => set_plan(&mut planned, queries, Instant::now()),
            Command::Pause(p) => paused = p,
            Command::Refresh(q) => {
                if let Some(p) = planned.get_mut(&*q).filter(|p| p.resting.is_none() && !p.in_flight) {
                    p.due = Instant::now();
                }
            }
            Command::Done(done) => {
                let (q, data) = *done;
                let Some(p) = planned.get_mut(&q) else { continue };
                let at = Utc::now();
                p.in_flight = false;
                p.due = Instant::now() + Duration::from_millis(q.refresh_ms);
                p.failing_since = match &data {
                    Ok(_) => None,
                    Err(e) => {
                        if p.failing_since.is_none() {
                            tracing::info!(url = %q.url, kind = q.kind.as_str(), "status tile failed: {e}");
                        }
                        Some(p.failing_since.unwrap_or(at))
                    }
                };
                let failing_since = p.failing_since;
                ctx.sink.post(q, TileResult { data, at, failing_since });
                forget_rested(&mut planned, Instant::now());
            }
            Command::Stop => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tessera_config::widget::{WallpaperWidget, WidgetKind};

    use super::*;
    use crate::fetch::tests::{FakeFetch, FakeSecrets};

    #[derive(Default)]
    struct Collect(Mutex<Vec<(TileQuery, TileResult)>>);

    impl TileSink for Collect {
        fn post(&self, query: TileQuery, result: TileResult) {
            self.0.lock().unwrap().push((query, result));
        }
    }

    fn wait_for(sink: &Collect, n: usize) -> Vec<(TileQuery, TileResult)> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            let got = sink.0.lock().unwrap().clone();
            if got.len() >= n {
                return got;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        sink.0.lock().unwrap().clone()
    }

    fn query(url: &str, kind: WidgetKind) -> TileQuery {
        TileQuery::of(&WallpaperWidget { kind, url: url.into(), ..WallpaperWidget::default() }).unwrap()
    }

    #[test]
    fn the_source_fetches_planned_queries_and_marks_failures() {
        let good = query("https://b.example.internal", WidgetKind::BackupUi);
        let bad = query("https://down.example.internal", WidgetKind::BackupUi);
        let fetch = Arc::new(FakeFetch::with(&[("https://b.example.internal/api/summary", 200, r#"{"ok":3}"#)]));
        let sink = Arc::new(Collect::default());
        let thread = TileThread::spawn(
            "test",
            fetch,
            Arc::new(FakeSecrets),
            Arc::clone(&sink) as Arc<dyn TileSink>,
            vec![good.clone(), bad.clone()],
            false,
        )
        .unwrap();
        let got = wait_for(&sink, 2);
        assert_eq!(got.len(), 2);
        for (q, r) in &got {
            if *q == good {
                assert!(r.data.is_ok() && r.failing_since.is_none());
            } else {
                assert!(r.data.is_err() && r.failing_since.is_some());
            }
        }
        drop(thread);
    }

    #[test]
    fn a_paused_source_fetches_nothing_until_resumed() {
        let q = query("https://b.example.internal", WidgetKind::BackupUi);
        let fetch = Arc::new(FakeFetch::with(&[("https://b.example.internal/api/summary", 200, "{}")]));
        let sink = Arc::new(Collect::default());
        let thread = TileThread::spawn(
            "test",
            Arc::clone(&fetch) as Arc<dyn Fetch>,
            Arc::new(FakeSecrets),
            Arc::clone(&sink) as Arc<dyn TileSink>,
            vec![q.clone()],
            true,
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(fetch.seen.lock().unwrap().is_empty(), "paused");
        thread.pause(false);
        assert_eq!(wait_for(&sink, 1).len(), 1);
        // A new plan lets the old query rest and fetches the new one.
        let other = query("https://c.example.internal", WidgetKind::BackupUi);
        thread.plan(vec![other.clone()]);
        let got = wait_for(&sink, 2);
        assert_eq!(got.last().map(|(q, _)| q), Some(&other));
    }

    #[test]
    fn a_refresh_fetches_a_planned_query_before_its_turn() {
        // Refreshed every hour at the latest: only `refresh` can fetch it a second time.
        let mut w = WallpaperWidget {
            kind: WidgetKind::BackupUi,
            url: "https://b.example.internal".into(),
            ..WallpaperWidget::default()
        };
        w.refresh = tessera_config::widget::REFRESH_RANGE.1;
        let q = TileQuery::of(&w).unwrap();
        let fetch = Arc::new(FakeFetch::with(&[("https://b.example.internal/api/summary", 200, "{}")]));
        let sink = Arc::new(Collect::default());
        let thread = TileThread::spawn(
            "test",
            Arc::clone(&fetch) as Arc<dyn Fetch>,
            Arc::new(FakeSecrets),
            Arc::clone(&sink) as Arc<dyn TileSink>,
            vec![q.clone()],
            false,
        )
        .unwrap();
        assert_eq!(wait_for(&sink, 1).len(), 1);
        // A query that is not planned is ignored.
        thread.refresh(query("https://c.example.internal", WidgetKind::BackupUi));
        thread.refresh(q.clone());
        let got = wait_for(&sink, 2);
        assert_eq!(got.len(), 2, "fetched again");
        assert!(got.iter().all(|(seen, _)| *seen == q), "only the planned query");
        assert_eq!(fetch.seen.lock().unwrap().len(), 2);
    }

    /// Answers after a pause and counts the requests that run at the same time.
    struct Slow {
        calls: std::sync::atomic::AtomicUsize,
        running: std::sync::atomic::AtomicUsize,
        most: std::sync::atomic::AtomicUsize,
        ok: bool,
    }

    impl Slow {
        fn new(ok: bool) -> Arc<Self> {
            Arc::new(Self { calls: 0.into(), running: 0.into(), most: 0.into(), ok })
        }
    }

    impl Fetch for Slow {
        fn fetch(&self, _: &crate::fetch::HttpRequest) -> Result<crate::fetch::HttpResponse, crate::fetch::FetchError> {
            use std::sync::atomic::Ordering::SeqCst;
            self.calls.fetch_add(1, SeqCst);
            let now = self.running.fetch_add(1, SeqCst) + 1;
            self.most.fetch_max(now, SeqCst);
            std::thread::sleep(Duration::from_millis(300));
            self.running.fetch_sub(1, SeqCst);
            if self.ok {
                Ok(crate::fetch::HttpResponse { status: 200, body: b"{}".to_vec() })
            } else {
                Err(crate::fetch::FetchError::Unreachable("timeout".into()))
            }
        }
    }

    fn until(cond: impl Fn() -> bool) {
        let start = Instant::now();
        while !cond() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A query that leaves the plan and comes back (a page of the Stream Deck) goes on where it
    /// was: no second request beside the one in flight, whose result is still posted, and no new
    /// request before its turn.
    #[test]
    fn a_query_that_comes_back_goes_on_where_it_was() {
        use std::sync::atomic::Ordering::SeqCst;
        let q = query("https://b.example.internal", WidgetKind::BackupUi);
        let fetch = Slow::new(true);
        let sink = Arc::new(Collect::default());
        let thread = TileThread::spawn(
            "test",
            Arc::clone(&fetch) as Arc<dyn Fetch>,
            Arc::new(FakeSecrets),
            Arc::clone(&sink) as Arc<dyn TileSink>,
            vec![q.clone()],
            false,
        )
        .unwrap();
        until(|| fetch.running.load(SeqCst) == 1);
        thread.plan(vec![]);
        thread.plan(vec![q.clone()]);
        assert_eq!(wait_for(&sink, 1).len(), 1, "the result of the request in flight");
        thread.plan(vec![]);
        thread.plan(vec![q]);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(fetch.most.load(SeqCst), 1, "never two requests of one query");
        assert_eq!(fetch.calls.load(SeqCst), 1, "not asked again before its turn");
    }

    /// Since when a system fails survives a hidden tile.
    #[test]
    fn failing_since_survives_a_rest() {
        let mut w = WallpaperWidget {
            kind: WidgetKind::BackupUi,
            url: "https://down.example.internal".into(),
            ..WallpaperWidget::default()
        };
        w.refresh = tessera_config::widget::REFRESH_RANGE.0;
        let fast = TileQuery::of(&w).unwrap();
        let sink = Arc::new(Collect::default());
        let thread = TileThread::spawn(
            "test",
            Slow::new(false),
            Arc::new(FakeSecrets),
            Arc::clone(&sink) as Arc<dyn TileSink>,
            vec![fast.clone()],
            false,
        )
        .unwrap();
        let first = wait_for(&sink, 1)[0].1.failing_since;
        assert!(first.is_some());
        thread.plan(vec![]);
        thread.plan(vec![fast.clone()]);
        thread.refresh(fast);
        let got = wait_for(&sink, 2);
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].1.failing_since, first, "the same failure");
    }

    /// A query that rested for [`REST`] is forgotten, unless its request is still running.
    #[test]
    fn a_query_is_forgotten_after_its_rest() {
        let now = Instant::now();
        let rested = |since: Instant, in_flight: bool| Planned {
            due: now,
            in_flight,
            failing_since: None,
            resting: Some(since),
        };
        let mut planned = HashMap::new();
        let a = query("https://a.example.internal", WidgetKind::BackupUi);
        let b = query("https://b.example.internal", WidgetKind::BackupUi);
        let c = query("https://c.example.internal", WidgetKind::BackupUi);
        planned.insert(a.clone(), rested(now, false));
        planned.insert(b.clone(), rested(now, true));
        planned.insert(c.clone(), rested(now, false));
        forget_rested(&mut planned, now + REST - Duration::from_secs(1));
        assert_eq!(planned.len(), 3);
        set_plan(&mut planned, vec![c.clone()], now + REST);
        assert!(!planned.contains_key(&a), "rested long enough");
        assert!(planned.contains_key(&b), "its request runs");
        assert_eq!(planned.get(&c).map(|p| p.resting), Some(None), "planned again");
        assert_eq!(planned.get(&c).map(|p| p.due), Some(now + REST), "fresh: due at once");
    }
}
