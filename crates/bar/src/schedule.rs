//! When the polled sources run: deadlines, plan changes, clock ticks, de-duplication of
//! readings, pausing (session locked, display off) and the "sample everything now" refresh.
//!
//! The sampler thread (and every dedicated poller thread) owns a [`Scheduler`]: it runs the
//! jobs that are due, posts their readings when [`Job::is_new`] says they changed, reschedules
//! them, and then blocks on its control channel until [`Scheduler::deadline`]. Without a
//! deadline (nothing to poll, or paused) it blocks until the next control message, so a paused
//! or idle thread costs nothing.

use std::time::{Duration, Instant};

use crate::sources::{self, PollJob, PollKind, SourceUpdate};

/// A polled source with its schedule and per-source state `S` (previous CPU sample, network
/// counters, an in-flight flag, ...).
#[derive(Debug)]
pub struct Job<S> {
    /// What is sampled.
    pub kind: PollKind,
    /// Sampling interval.
    pub interval: Duration,
    /// When the job runs next.
    pub next: Instant,
    /// Per-source state, kept across plan changes.
    pub state: S,
    /// The last reading posted.
    last: Option<SourceUpdate>,
}

impl<S> Job<S> {
    /// Whether `update` differs from the last reading posted, and records it. An unchanged
    /// reading is not posted again, so an unchanged source never wakes the UI thread.
    pub fn is_new(&mut self, update: &SourceUpdate) -> bool {
        if self.last.as_ref() == Some(update) {
            return false;
        }
        self.last = Some(update.clone());
        true
    }

    /// Schedules the next run `delay` after `now`.
    pub fn run_after(&mut self, now: Instant, delay: Duration) {
        self.next = now + delay;
    }
}

/// See the [module documentation](self).
#[derive(Debug)]
pub struct Scheduler<S> {
    jobs: Vec<Job<S>>,
    /// Clock ticks: (every second, next tick).
    clock: Option<(bool, Instant)>,
    paused: bool,
}

impl<S> Default for Scheduler<S> {
    fn default() -> Self {
        Self { jobs: Vec::new(), clock: None, paused: false }
    }
}

impl<S> Scheduler<S> {
    /// A scheduler without jobs.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The scheduler of a thread that starts now with `polls` and the clock, paused from the
    /// start if `paused` (V2-N3): a sampler or poller started while nobody can see the bar (a
    /// configuration change or a new monitor while the session is locked) takes its first
    /// readings when it is resumed, not before it handles its first message.
    #[must_use]
    pub fn started(
        polls: &[PollJob],
        clock_seconds: Option<bool>,
        paused: bool,
        now: Instant,
        make: impl FnMut(&PollKind) -> S,
    ) -> Self {
        let mut scheduler = Self { paused, ..Self::default() };
        scheduler.set_plan(polls, clock_seconds, now, make);
        scheduler
    }

    /// Replaces the jobs and the clock resolution. Jobs that continue keep their state and run
    /// no later than one (new) interval from now; new jobs run at once. A clock that changes
    /// its resolution (or starts) ticks at once and then aligns to the new boundary.
    pub fn set_plan(
        &mut self,
        polls: &[PollJob],
        clock_seconds: Option<bool>,
        now: Instant,
        mut make: impl FnMut(&PollKind) -> S,
    ) {
        let mut old = std::mem::take(&mut self.jobs);
        self.jobs = polls
            .iter()
            .map(|p| match old.iter().position(|j| j.kind == p.kind) {
                Some(i) => {
                    let mut job = old.swap_remove(i);
                    job.next = job.next.min(now + p.interval);
                    job.interval = p.interval;
                    job
                }
                None => Job { kind: p.kind.clone(), interval: p.interval, next: now, state: make(&p.kind), last: None },
            })
            .collect();
        self.clock = match (clock_seconds, self.clock) {
            (None, _) => None,
            (Some(s), Some((old, next))) if old == s => Some((s, next)),
            (Some(s), _) => Some((s, now)),
        };
    }

    /// The jobs.
    #[must_use]
    pub fn jobs(&self) -> &[Job<S>] {
        &self.jobs
    }

    /// The jobs that are due at `now` (none while paused).
    pub fn due(&mut self, now: Instant) -> impl Iterator<Item = &mut Job<S>> {
        let paused = self.paused;
        self.jobs.iter_mut().filter(move |j| !paused && j.next <= now)
    }

    /// Whether the clock must tick at `now`; if so, the next tick is scheduled at the next full
    /// second or minute of the wall clock (`wall`: time since the Unix epoch).
    pub fn clock_due(&mut self, now: Instant, wall: Duration) -> bool {
        if self.paused {
            return false;
        }
        match &mut self.clock {
            Some((seconds, next)) if *next <= now => {
                *next = now + sources::until_next_tick(wall, *seconds);
                true
            }
            _ => false,
        }
    }

    /// The earliest deadline; `None` when there is nothing to do (no jobs, or paused).
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        if self.paused {
            return None;
        }
        self.jobs.iter().map(|j| j.next).chain(self.clock.map(|(_, n)| n)).min()
    }

    /// Makes every job and the clock due now and forgets the last readings, so that the next
    /// readings are posted even if they did not change (after resume from sleep, a clock change
    /// or when the UI thread lost its values).
    pub fn refresh(&mut self, now: Instant) {
        for job in &mut self.jobs {
            job.next = now;
            job.last = None;
        }
        if let Some((_, next)) = &mut self.clock {
            *next = now;
        }
    }

    /// Pauses or resumes. Resuming refreshes everything. Returns whether the state changed.
    pub fn set_paused(&mut self, paused: bool, now: Instant) -> bool {
        if self.paused == paused {
            return false;
        }
        self.paused = paused;
        if !paused {
            self.refresh(now);
        }
        true
    }

    /// Whether the scheduler is paused.
    #[must_use]
    pub const fn paused(&self) -> bool {
        self.paused
    }
}

/// Messages to a dedicated poller thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollerMsg {
    /// Another interval.
    Interval(Duration),
    /// Take a reading now.
    Refresh,
    /// Pause (nobody can see the bar) or resume.
    Pause(bool),
    /// Set the level of the source (brightness) in percent.
    SetLevel(u8),
}

/// The messages a poller handles from a batch it took from its channel (the first message and
/// the ones queued behind it): only the last [`PollerMsg::SetLevel`] is kept, the other
/// messages keep their order (V2-N13). Dragging the brightness slider queues a level per mouse
/// move, and setting one through WMI can take longer than the next move; the display then
/// follows the slider instead of working through every value it passed.
#[must_use]
pub fn coalesce_levels(batch: impl IntoIterator<Item = PollerMsg>) -> Vec<PollerMsg> {
    let batch: Vec<PollerMsg> = batch.into_iter().collect();
    let last_level = batch.iter().rposition(|m| matches!(m, PollerMsg::SetLevel(_)));
    batch
        .into_iter()
        .enumerate()
        .filter(|(i, m)| !matches!(m, PollerMsg::SetLevel(_)) || Some(*i) == last_level)
        .map(|(_, m)| m)
        .collect()
}

/// What changes when the dedicated pollers go from `running` to `wanted`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanDiff {
    /// Pollers to start.
    pub start: Vec<PollJob>,
    /// Pollers to stop.
    pub stop: Vec<PollKind>,
    /// Pollers that keep running with another interval.
    pub retime: Vec<PollJob>,
}

/// Compares the running pollers with the wanted ones.
#[must_use]
pub fn diff(running: &[PollJob], wanted: &[PollJob]) -> PlanDiff {
    let mut out = PlanDiff::default();
    for w in wanted {
        match running.iter().find(|r| r.kind == w.kind) {
            None => out.start.push(w.clone()),
            Some(r) if r.interval != w.interval => out.retime.push(w.clone()),
            Some(_) => {}
        }
    }
    out.stop = running.iter().filter(|r| !wanted.iter().any(|w| w.kind == r.kind)).map(|r| r.kind.clone()).collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(kind: PollKind, ms: u64) -> PollJob {
        PollJob { kind, interval: Duration::from_millis(ms) }
    }

    #[test]
    fn new_jobs_run_at_once_and_continuing_jobs_keep_their_state() {
        let t0 = Instant::now();
        let mut s: Scheduler<u32> = Scheduler::new();
        let mut made = 0;
        s.set_plan(&[job(PollKind::Cpu, 2_000), job(PollKind::Memory, 2_000)], None, t0, |_| {
            made += 1;
            made
        });
        assert_eq!(s.due(t0).count(), 2);
        for j in s.due(t0) {
            j.state += 100;
            j.run_after(t0, j.interval);
        }
        assert_eq!(s.deadline(), Some(t0 + Duration::from_secs(2)));
        // Memory goes away, CPU gets a shorter interval, battery is new.
        let t1 = t0 + Duration::from_millis(100);
        s.set_plan(&[job(PollKind::Cpu, 500), job(PollKind::Battery, 30_000)], None, t1, |_| 7);
        let cpu = &s.jobs()[0];
        assert_eq!((cpu.state, cpu.next), (101, t1 + Duration::from_millis(500)), "state kept, sooner deadline");
        assert_eq!(s.jobs()[1].state, 7);
        assert_eq!(s.due(t1).map(|j| j.kind.clone()).collect::<Vec<_>>(), [PollKind::Battery]);
        assert_eq!(s.deadline(), Some(t1));
    }

    #[test]
    fn readings_are_deduplicated_until_refresh() {
        let t0 = Instant::now();
        let mut s: Scheduler<()> = Scheduler::new();
        s.set_plan(&[job(PollKind::Uptime, 1_000)], None, t0, |_| ());
        let j = s.due(t0).next().unwrap();
        assert!(j.is_new(&SourceUpdate::Uptime(Duration::from_secs(60))));
        assert!(!j.is_new(&SourceUpdate::Uptime(Duration::from_secs(60))), "unchanged");
        assert!(j.is_new(&SourceUpdate::Uptime(Duration::from_secs(120))));
        j.run_after(t0, Duration::from_secs(1));
        let t1 = t0 + Duration::from_millis(10);
        assert_eq!(s.due(t1).count(), 0);
        s.refresh(t1);
        let j = s.due(t1).next().unwrap();
        assert!(j.is_new(&SourceUpdate::Uptime(Duration::from_secs(120))), "posted again after a refresh");
    }

    #[test]
    fn the_clock_aligns_to_wall_clock_boundaries() {
        let t0 = Instant::now();
        let mut s: Scheduler<()> = Scheduler::new();
        s.set_plan(&[], Some(false), t0, |_| ());
        // 20.25 s into the minute.
        let wall = Duration::from_millis(1_700_000_000_250);
        assert!(s.clock_due(t0, wall), "a new clock ticks at once");
        assert_eq!(s.deadline(), Some(t0 + Duration::from_millis(39_755)));
        assert!(!s.clock_due(t0 + Duration::from_secs(1), wall));
        // Switching to seconds ticks at once and then every second.
        s.set_plan(&[], Some(true), t0 + Duration::from_secs(1), |_| ());
        assert!(s.clock_due(t0 + Duration::from_secs(1), wall));
        assert_eq!(s.deadline(), Some(t0 + Duration::from_secs(1) + Duration::from_millis(755)));
        // The same resolution keeps the schedule.
        s.set_plan(&[], Some(true), t0 + Duration::from_secs(1), |_| ());
        assert_eq!(s.deadline(), Some(t0 + Duration::from_secs(1) + Duration::from_millis(755)));
        s.set_plan(&[], None, t0, |_| ());
        assert_eq!(s.deadline(), None, "no clock, no jobs: wait for messages only");
    }

    #[test]
    fn pausing_stops_everything_and_resuming_refreshes() {
        let t0 = Instant::now();
        let mut s: Scheduler<()> = Scheduler::new();
        s.set_plan(&[job(PollKind::Cpu, 1_000)], Some(true), t0, |_| ());
        for j in s.due(t0) {
            assert!(j.is_new(&SourceUpdate::Cpu(1.0)));
            j.run_after(t0, j.interval);
        }
        assert!(s.set_paused(true, t0));
        assert!(!s.set_paused(true, t0), "no change");
        assert_eq!(s.deadline(), None);
        let later = t0 + Duration::from_secs(3600);
        assert_eq!(s.due(later).count(), 0);
        assert!(!s.clock_due(later, Duration::ZERO));
        assert!(s.set_paused(false, later));
        assert_eq!(s.deadline(), Some(later));
        let j = s.due(later).next().unwrap();
        assert!(j.is_new(&SourceUpdate::Cpu(1.0)), "the first reading after a pause is always posted");
        assert!(s.clock_due(later, Duration::ZERO));
    }

    /// V2-N3: a thread started while nobody can see the bar takes no reading until it is
    /// resumed, and then reads at once.
    #[test]
    fn a_scheduler_started_paused_waits_for_the_resume() {
        let t0 = Instant::now();
        let mut s: Scheduler<()> = Scheduler::started(&[job(PollKind::Cpu, 1_000)], Some(false), true, t0, |_| ());
        assert!(s.paused());
        assert_eq!(s.due(t0).count(), 0);
        assert!(!s.clock_due(t0, Duration::ZERO));
        assert_eq!(s.deadline(), None, "waits for messages only");
        let later = t0 + Duration::from_secs(60);
        assert!(s.set_paused(false, later));
        assert_eq!(s.due(later).count(), 1);
        assert!(s.clock_due(later, Duration::ZERO));
        let mut s: Scheduler<()> = Scheduler::started(&[job(PollKind::Cpu, 1_000)], None, false, t0, |_| ());
        assert_eq!(s.due(t0).count(), 1, "not paused: the first reading is due at once");
    }

    /// V2-N13: only the last level of a batch is set; other messages keep their order.
    #[test]
    fn queued_levels_are_coalesced() {
        use PollerMsg::{Pause, Refresh, SetLevel};
        assert_eq!(
            coalesce_levels([SetLevel(10), SetLevel(12), Refresh, SetLevel(15), Pause(true), SetLevel(18)]),
            [Refresh, Pause(true), SetLevel(18)]
        );
        assert_eq!(coalesce_levels([SetLevel(10), Refresh]), [SetLevel(10), Refresh]);
        assert_eq!(coalesce_levels([Refresh, Refresh]), [Refresh, Refresh]);
        assert!(coalesce_levels([]).is_empty());
    }

    #[test]
    fn poller_plans_are_diffed() {
        let (c, d) = (PollKind::Disk("C:\\".into()), PollKind::Disk("D:\\".into()));
        let running = [job(c.clone(), 2_000), job(d.clone(), 10_000)];
        let wanted = [job(d.clone(), 5_000), job(PollKind::Battery, 5_000)];
        let changes = diff(&running, &wanted);
        assert_eq!(changes.start, [job(PollKind::Battery, 5_000)]);
        assert_eq!(changes.stop, [c]);
        assert_eq!(changes.retime, [job(d, 5_000)]);
        assert_eq!(diff(&wanted, &wanted), PlanDiff::default());
    }
}
