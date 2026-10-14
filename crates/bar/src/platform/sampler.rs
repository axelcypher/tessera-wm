//! The sampler thread: runs every polling source at its interval and ticks the clock.
//!
//! The thread computes the earliest deadline of all jobs and blocks on its control channel
//! until then (`recv_deadline`), so it never busy-waits and costs nothing between samples.
//! Sources that can block for a long time (disk space of a network drive, custom commands)
//! run on short-lived worker threads with at most one run in flight per source, so they can
//! never delay the clock or the other sources.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use windows::Win32::Foundation::{FILETIME, NO_ERROR};
use windows::Win32::Globalization::LCIDToLocaleName;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::PCWSTR;

use super::command;
use super::mailbox::Mailbox;
use super::util::{from_wide, wide};
use crate::metrics::{self, CpuTimes, DiskInfo, InterfaceCounters, KeyboardInfo, MemoryInfo, NetRateMeter};
use crate::sources::{self, PollJob, PollKind, SourcePlan, SourceUpdate};
use crate::text;

/// Delay of the second CPU / network sample after a (re)start, so that values appear quickly.
const PRIME_DELAY: Duration = Duration::from_millis(500);
/// Maximum length of a custom command's output line.
const MAX_CUSTOM_OUTPUT: usize = 256;

/// Messages to the sampler thread.
#[derive(Debug)]
pub(crate) enum SamplerMsg {
    /// Replace the set of sources.
    Plan(SourcePlan),
    /// Sample everything now (after resume from sleep or a clock change).
    Refresh,
}

/// Handle of the sampler thread; dropping it stops the thread.
#[derive(Debug)]
pub(crate) struct Sampler {
    tx: Sender<SamplerMsg>,
}

impl Sampler {
    /// Starts the thread.
    pub(crate) fn spawn(mailbox: Arc<Mailbox>, plan: SourcePlan) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        super::spawn_worker("tessera-bar-sampler", Arc::clone(&mailbox), move || run(&mailbox, &rx, plan))?;
        Ok(Self { tx })
    }

    /// Replaces the set of sources.
    pub(crate) fn set_plan(&self, plan: SourcePlan) {
        let _ = self.tx.send(SamplerMsg::Plan(plan));
    }

    /// Samples everything now.
    pub(crate) fn refresh(&self) {
        let _ = self.tx.send(SamplerMsg::Refresh);
    }
}

/// Per-job state carried between runs.
enum State {
    Cpu(Option<CpuTimes>),
    Network {
        meter: NetRateMeter,
        last: Option<Instant>,
    },
    /// Runs on a worker thread; the flag is set while a run is in flight.
    Worker(Arc<AtomicBool>),
    Stateless,
}

struct Job {
    kind: PollKind,
    interval: Duration,
    next: Instant,
    state: State,
    /// The last reading posted; an identical reading is not posted again, so an unchanged
    /// source does not wake the UI thread.
    last: Option<SourceUpdate>,
}

impl Job {
    fn new(job: PollJob, now: Instant) -> Self {
        let state = match job.kind {
            PollKind::Cpu => State::Cpu(None),
            PollKind::Network(_) => State::Network { meter: NetRateMeter::new(), last: None },
            PollKind::Disk(_) | PollKind::Custom { .. } => State::Worker(Arc::new(AtomicBool::new(false))),
            _ => State::Stateless,
        };
        Self { kind: job.kind, interval: job.interval, next: now, state, last: None }
    }

    fn post(&mut self, mailbox: &Mailbox, update: SourceUpdate) {
        if self.last.as_ref() != Some(&update) {
            self.last = Some(update.clone());
            mailbox.post_source(update);
        }
    }

    /// Runs the job and schedules the next run.
    fn run(&mut self, mailbox: &Arc<Mailbox>, now: Instant) {
        let mut next = self.interval;
        let mut update = None;
        match (&self.kind, &mut self.state) {
            (PollKind::Cpu, State::Cpu(prev)) => {
                if let Some(cur) = cpu_times() {
                    match prev.and_then(|p| metrics::cpu_usage(p, cur)) {
                        Some(v) => update = Some(SourceUpdate::Cpu(v)),
                        None => next = next.min(PRIME_DELAY),
                    }
                    *prev = Some(cur);
                }
            }
            (PollKind::Network(filter), State::Network { meter, last }) => {
                let readings = interface_counters(filter.as_deref());
                let elapsed = last.map_or(Duration::ZERO, |l| now.saturating_duration_since(l));
                match meter.update(&readings, elapsed) {
                    Some(rates) => {
                        *last = Some(now);
                        update = Some(SourceUpdate::Network { interface: filter.clone(), rates });
                    }
                    None if last.is_none() => {
                        *last = Some(now);
                        next = next.min(PRIME_DELAY);
                    }
                    None => {}
                }
            }
            (PollKind::Memory, _) => update = memory().map(SourceUpdate::Memory),
            (PollKind::Battery, _) => update = Some(SourceUpdate::Battery(battery())),
            (PollKind::KeyboardLayout, _) => update = Some(SourceUpdate::KeyboardLayout(keyboard_layout())),
            (PollKind::Uptime, _) => {
                // SAFETY: no preconditions.
                let ms = unsafe { GetTickCount64() };
                // Shown with minute resolution: round down so that equal readings are skipped.
                let minutes = ms / 60_000;
                update = Some(SourceUpdate::Uptime(Duration::from_secs(minutes * 60)));
            }
            (PollKind::Disk(path), State::Worker(busy)) => {
                let path = path.clone();
                spawn_once(busy, mailbox, "tessera-bar-disk", move || SourceUpdate::Disk { info: disk(&path), path });
            }
            (PollKind::Custom { widget, command }, State::Worker(busy)) => {
                let (widget, command) = (widget.clone(), command.clone());
                spawn_once(busy, mailbox, "tessera-bar-custom", move || {
                    let output = match command::run(&command, command::TIMEOUT) {
                        Ok(raw) => Some(text::command_output_text(&command::decode_output(&raw), MAX_CUSTOM_OUTPUT)),
                        Err(e) => {
                            tracing::warn!(widget = %widget, "custom command failed: {e}");
                            None
                        }
                    };
                    SourceUpdate::Custom { widget, output }
                });
            }
            _ => {}
        }
        if let Some(update) = update {
            self.post(mailbox, update);
        }
        self.next = now + next;
    }
}

/// Runs `produce` on a worker thread unless a previous run is still in flight.
fn spawn_once(
    busy: &Arc<AtomicBool>,
    mailbox: &Arc<Mailbox>,
    name: &str,
    produce: impl FnOnce() -> SourceUpdate + Send + 'static,
) {
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    /// Clears the in-flight flag even if `produce` panics.
    struct Release(Arc<AtomicBool>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let release = Release(Arc::clone(busy));
    let mailbox = Arc::clone(mailbox);
    let spawned = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
        let _release = release;
        let update = produce();
        mailbox.post_source(update);
    });
    if let Err(e) = spawned {
        // The closure (and with it `release`) was dropped, which cleared the flag.
        tracing::warn!("cannot start a {name} worker: {e}");
    }
}

fn build_jobs(plan: &SourcePlan, old: Vec<Job>, now: Instant) -> Vec<Job> {
    let mut old = old;
    plan.polls
        .iter()
        .map(|p| match old.iter().position(|j| j.kind == p.kind) {
            // Keep the state (previous CPU sample, network counters, in-flight flag).
            Some(i) => {
                let mut job = old.swap_remove(i);
                job.next = job.next.min(now + p.interval);
                job.interval = p.interval;
                job
            }
            None => Job::new(p.clone(), now),
        })
        .collect()
}

fn wall_clock() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<SamplerMsg>, plan: SourcePlan) {
    let now = Instant::now();
    let mut jobs = build_jobs(&plan, Vec::new(), now);
    // (tick every second, next tick)
    let mut clock = plan.clock_seconds.map(|s| (s, now));
    loop {
        let now = Instant::now();
        for job in jobs.iter_mut().filter(|j| j.next <= now) {
            job.run(mailbox, now);
        }
        if let Some((seconds, next)) = &mut clock
            && *next <= now
        {
            mailbox.post_source(SourceUpdate::ClockTick);
            *next = now + sources::until_next_tick(wall_clock(), *seconds);
        }
        let deadline = jobs.iter().map(|j| j.next).chain(clock.map(|(_, n)| n)).min();
        let msg = match deadline {
            Some(d) => rx.recv_deadline(d),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match msg {
            Ok(SamplerMsg::Plan(plan)) => {
                let now = Instant::now();
                jobs = build_jobs(&plan, jobs, now);
                clock = plan.clock_seconds.map(|s| (s, clock.map_or(now, |(_, n)| n.min(now))));
            }
            Ok(SamplerMsg::Refresh) => {
                let now = Instant::now();
                for job in &mut jobs {
                    job.next = now;
                    // Post the next reading even if it equals the last one.
                    job.last = None;
                }
                if let Some((_, next)) = &mut clock {
                    *next = now;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn filetime(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

fn cpu_times() -> Option<CpuTimes> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: valid out pointers.
    unsafe { GetSystemTimes(Some(&raw mut idle), Some(&raw mut kernel), Some(&raw mut user)) }.ok()?;
    Some(CpuTimes { idle: filetime(idle), kernel: filetime(kernel), user: filetime(user) })
}

fn memory() -> Option<MemoryInfo> {
    let mut status = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `status` has the correct dwLength.
    unsafe { GlobalMemoryStatusEx(&raw mut status) }.ok()?;
    Some(MemoryInfo { total: status.ullTotalPhys, available: status.ullAvailPhys })
}

fn disk(path: &str) -> Option<DiskInfo> {
    let wpath = wide(path);
    let (mut total, mut free) = (0u64, 0u64);
    // SAFETY: NUL-terminated path and valid out pointers.
    let result =
        unsafe { GetDiskFreeSpaceExW(PCWSTR(wpath.as_ptr()), None, Some(&raw mut total), Some(&raw mut free)) };
    match result {
        Ok(()) => Some(DiskInfo { total, free }),
        Err(e) => {
            tracing::debug!(path, "GetDiskFreeSpaceExW failed: {e}");
            None
        }
    }
}

fn battery() -> Option<metrics::BatteryInfo> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: valid out pointer.
    unsafe { GetSystemPowerStatus(&raw mut status) }.ok()?;
    metrics::battery_from_power_status(
        status.ACLineStatus,
        status.BatteryFlag,
        status.BatteryLifePercent,
        status.BatteryLifeTime,
    )
}

fn keyboard_layout() -> Option<KeyboardInfo> {
    // SAFETY: plain queries; a null window yields thread 0, i.e. this thread's layout.
    let hkl = unsafe {
        let fg = GetForegroundWindow();
        let thread = if fg.is_invalid() { 0 } else { GetWindowThreadProcessId(fg, None) };
        GetKeyboardLayout(thread)
    };
    let lang = metrics::lang_id_of_hkl(hkl.0 as usize);
    let mut buf = [0u16; 85];
    // SAFETY: writable buffer of LOCALE_NAME_MAX_LENGTH characters.
    let len = unsafe { LCIDToLocaleName(u32::from(lang), Some(&mut buf), 0) };
    (len > 0).then(|| KeyboardInfo::from_locale_name(&from_wide(&buf)))
}

/// `MIB_IF_ROW2.InterfaceAndOperStatusFlags` bits.
const FLAG_HARDWARE_INTERFACE: u8 = 0x01;
const FLAG_FILTER_INTERFACE: u8 = 0x02;

fn row_selected(row: &MIB_IF_ROW2, filter: Option<&str>) -> bool {
    let flags = row.InterfaceAndOperStatusFlags._bitfield;
    if flags & FLAG_FILTER_INTERFACE != 0 {
        // Filter drivers (QoS, WFP, …) repeat the counters of the adapter below them.
        return false;
    }
    match filter {
        Some(name) => {
            from_wide(&row.Alias).eq_ignore_ascii_case(name) || from_wide(&row.Description).eq_ignore_ascii_case(name)
        }
        None => {
            row.OperStatus == IfOperStatusUp
                && row.Type != IF_TYPE_SOFTWARE_LOOPBACK
                && flags & FLAG_HARDWARE_INTERFACE != 0
        }
    }
}

/// A table returned by `GetIfTable2`, freed with `FreeMibTable` when dropped.
struct MibTable(*mut MIB_IF_TABLE2);

impl MibTable {
    /// The rows of the table, borrowed from it.
    fn rows(&self) -> &[MIB_IF_ROW2] {
        // SAFETY: GetIfTable2 returned a table of `NumEntries` rows laid out contiguously after
        // the header. The row pointer is derived from the table pointer without creating a
        // reference to the declared one-element array, so its provenance covers the whole
        // allocation; the slice cannot outlive `self`, which owns the allocation.
        unsafe {
            let count = usize::try_from((*self.0).NumEntries).unwrap_or(0);
            let first = std::ptr::addr_of!((*self.0).Table).cast::<MIB_IF_ROW2>();
            std::slice::from_raw_parts(first, count)
        }
    }
}

impl Drop for MibTable {
    fn drop(&mut self) {
        // SAFETY: the pointer was returned by GetIfTable2 and is freed exactly once.
        unsafe { FreeMibTable(self.0.cast_const().cast()) };
    }
}

/// Byte counters of the selected interfaces: the named one, or all physical interfaces that
/// are up (virtual and filter interfaces would count the same traffic twice).
fn interface_counters(filter: Option<&str>) -> Vec<InterfaceCounters> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: valid out pointer; on success the table is owned (and freed) by `MibTable`.
    let rc = unsafe { GetIfTable2(&raw mut table) };
    if rc != NO_ERROR || table.is_null() {
        tracing::debug!("GetIfTable2 failed: {rc:?}");
        return Vec::new();
    }
    let table = MibTable(table);
    table
        .rows()
        .iter()
        .filter(|r| row_selected(r, filter))
        .map(|r| InterfaceCounters {
            // SAFETY: NET_LUID_LH is a union of a u64 and a bit field of the same size; every
            // bit pattern is a valid u64.
            id: unsafe { r.InterfaceLuid.Value },
            received: r.InOctets,
            sent: r.OutOctets,
        })
        .collect()
}
