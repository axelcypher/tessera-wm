//! The sampler thread: runs every polling source at its interval and ticks the clock.
//!
//! The schedule (deadlines, plan changes, clock alignment, pausing, de-duplication) is the
//! platform independent [`Scheduler`](crate::schedule::Scheduler); this module only takes the
//! readings. The thread blocks on its control channel until the next deadline
//! (`recv_deadline`), so it never busy-waits and costs nothing between samples; while the
//! session is locked or the display is off it is paused and waits for messages only. Sources
//! that can block for a long time (disk space of a network drive, custom commands) run on
//! short-lived worker threads with at most one run in flight per source, so they can never
//! delay the clock or the other sources.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use windows::Win32::Foundation::{FILETIME, HWND, NO_ERROR};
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
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GUITHREADINFO, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
};
use windows::core::{PCWSTR, w};

use super::command;
use super::mailbox::Mailbox;
use super::util::{from_wide, wide};
use crate::metrics::{self, CpuTimes, DiskInfo, InterfaceCounters, KeyboardInfo, MemoryInfo, NetRateMeter};
use crate::schedule::{Job, Scheduler};
use crate::sources::{PollKind, SourcePlan, SourceUpdate};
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
    /// Pause (nobody can see the bar) or resume (and sample everything at once).
    Pause(bool),
}

/// Handle of the sampler thread; dropping it stops the thread.
#[derive(Debug)]
pub(crate) struct Sampler {
    tx: Sender<SamplerMsg>,
}

impl Sampler {
    /// Starts the thread, paused if `paused` (nobody can see the bar).
    pub(crate) fn spawn(mailbox: Arc<Mailbox>, plan: SourcePlan, paused: bool) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        super::spawn_worker("tessera-bar-sampler", Arc::clone(&mailbox), move || run(&mailbox, &rx, &plan, paused))?;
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

    /// Pauses or resumes sampling.
    pub(crate) fn pause(&self, paused: bool) {
        let _ = self.tx.send(SamplerMsg::Pause(paused));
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

impl State {
    fn for_kind(kind: &PollKind) -> Self {
        match kind {
            PollKind::Cpu => Self::Cpu(None),
            PollKind::Network(_) => Self::Network { meter: NetRateMeter::new(), last: None },
            PollKind::Disk(_) | PollKind::Custom { .. } => Self::Worker(Arc::new(AtomicBool::new(false))),
            _ => Self::Stateless,
        }
    }
}

/// Runs a job: takes the reading (or starts the worker that takes it), posts it if it changed
/// and schedules the next run.
fn run_job(job: &mut Job<State>, mailbox: &Arc<Mailbox>, now: Instant) {
    let mut next = job.interval;
    let mut update = None;
    match (&job.kind, &mut job.state) {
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
    if let Some(update) = update
        && job.is_new(&update)
    {
        mailbox.post_source(update);
    }
    job.run_after(now, next);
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

fn wall_clock() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<SamplerMsg>, plan: &SourcePlan, paused: bool) {
    let mut schedule: Scheduler<State> =
        Scheduler::started(&plan.polls, plan.clock_seconds, paused, Instant::now(), State::for_kind);
    loop {
        let now = Instant::now();
        for job in schedule.due(now) {
            run_job(job, mailbox, now);
        }
        if schedule.clock_due(now, wall_clock()) {
            mailbox.post_source(SourceUpdate::ClockTick);
        }
        let msg = match schedule.deadline() {
            Some(d) => rx.recv_deadline(d),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match msg {
            Ok(SamplerMsg::Plan(plan)) => {
                schedule.set_plan(&plan.polls, plan.clock_seconds, Instant::now(), State::for_kind);
            }
            Ok(SamplerMsg::Refresh) => schedule.refresh(Instant::now()),
            Ok(SamplerMsg::Pause(paused)) => {
                if schedule.set_paused(paused, Instant::now()) {
                    tracing::debug!(paused, "sampling paused or resumed");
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

/// The class name of a window.
fn class_name(hwnd: HWND) -> String {
    let mut class = [0u16; 64];
    // SAFETY: `class` is a writable buffer of the given length.
    let len = unsafe { GetClassNameW(hwnd, &mut class) };
    from_wide(&class[..usize::try_from(len).unwrap_or(0).min(class.len())])
}

/// The thread whose keyboard layout is the input language the user types with (P4-N13): the
/// thread of the window with the keyboard focus (for a UWP app the focus is in its
/// `CoreWindow`, which runs in another process than the `ApplicationFrameWindow` frame that is
/// the foreground window), else the `CoreWindow` child of a frame, else the thread of the
/// foreground window (for classic console windows: the console host, which receives the
/// keyboard input and switches its layout).
fn layout_thread() -> u32 {
    // SAFETY: no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return 0;
    }
    // SAFETY: plain query on a window handle (a stale handle yields 0).
    let fg_thread = unsafe { GetWindowThreadProcessId(fg, None) };
    let mut info = GUITHREADINFO {
        // The structure is a few dozen bytes; the cast cannot truncate.
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a GUITHREADINFO with a correct cbSize.
    if fg_thread != 0 && unsafe { GetGUIThreadInfo(fg_thread, &raw mut info) }.is_ok() && !info.hwndFocus.is_invalid() {
        // SAFETY: plain query on a window handle.
        let focus_thread = unsafe { GetWindowThreadProcessId(info.hwndFocus, None) };
        if focus_thread != 0 {
            return focus_thread;
        }
    }
    if class_name(fg).eq_ignore_ascii_case("ApplicationFrameWindow") {
        // SAFETY: plain window search below our foreground window; static class name.
        if let Ok(core) = unsafe { FindWindowExW(Some(fg), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) } {
            // SAFETY: plain query on a window handle.
            let thread = unsafe { GetWindowThreadProcessId(core, None) };
            if thread != 0 {
                return thread;
            }
        }
    }
    fg_thread
}

fn keyboard_layout() -> Option<KeyboardInfo> {
    // SAFETY: plain query; thread 0 yields this thread's layout.
    let hkl = unsafe { GetKeyboardLayout(layout_thread()) };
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
