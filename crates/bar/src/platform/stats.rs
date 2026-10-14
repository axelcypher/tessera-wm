//! Sampling of the process counters for `--stats` (see [`crate::stats`]).

use std::time::Instant;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GR_GDIOBJECTS, GR_USEROBJECTS, GetActiveProcessorCount, GetCurrentProcess, GetGuiResources,
    GetProcessHandleCount, GetProcessTimes,
};

use crate::stats::{Sample, Summary};

fn filetime_100ns(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

/// The number of logical processors of the machine (all processor groups).
fn processors() -> u32 {
    // SAFETY: no preconditions.
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1)
}

/// Samples the counters of this process.
fn sample(started: Instant) -> Sample {
    // SAFETY: the pseudo handle of the current process is always valid and needs no closing.
    let process = unsafe { GetCurrentProcess() };
    let mut sample = Sample { uptime: started.elapsed(), ..Sample::default() };
    let (mut created, mut exited, mut kernel, mut user) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: valid process handle and out pointers to initialised FILETIMEs.
    if unsafe { GetProcessTimes(process, &raw mut created, &raw mut exited, &raw mut kernel, &raw mut user) }.is_ok() {
        let ticks = filetime_100ns(kernel).saturating_add(filetime_100ns(user));
        sample.cpu = std::time::Duration::from_nanos(ticks.saturating_mul(100));
    }
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        // The structure is about 80 bytes; the cast cannot truncate.
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: `counters` is a PROCESS_MEMORY_COUNTERS_EX whose size is passed in `cb`; the
    // function accepts the extended structure through the base pointer type.
    let ok =
        unsafe { K32GetProcessMemoryInfo(process, (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(), counters.cb) };
    if ok.as_bool() {
        sample.working_set = counters.WorkingSetSize as u64;
        sample.peak_working_set = counters.PeakWorkingSetSize as u64;
        sample.private_bytes = counters.PrivateUsage as u64;
    }
    let mut handles = 0u32;
    // SAFETY: valid process handle and out pointer.
    if unsafe { GetProcessHandleCount(process, &raw mut handles) }.is_ok() {
        sample.handles = handles;
    }
    // SAFETY: valid process handle; plain queries.
    unsafe {
        sample.gdi_objects = GetGuiResources(process, GR_GDIOBJECTS);
        sample.user_objects = GetGuiResources(process, GR_USEROBJECTS);
    }
    sample
}

/// The periodic resource log of `--stats`.
#[derive(Debug)]
pub(crate) struct Stats {
    started: Instant,
    cpus: u32,
    last: Sample,
    summary: Summary,
}

impl Stats {
    /// Starts measuring (the first sample is the baseline).
    pub(crate) fn new() -> Self {
        let started = Instant::now();
        let cpus = processors();
        let last = sample(started);
        let mut summary = Summary::default();
        summary.add(last, cpus);
        Self { started, cpus, last, summary }
    }

    /// Takes a sample and logs the interval since the previous one.
    pub(crate) fn log(&mut self) {
        let cur = sample(self.started);
        tracing::info!(target: "tessera_bar::stats", "{}", crate::stats::line(&self.last, &cur, self.cpus));
        self.summary.add(cur, self.cpus);
        self.last = cur;
    }

    /// Logs the summary of the whole run.
    pub(crate) fn finish(&mut self) {
        let cur = sample(self.started);
        self.summary.add(cur, self.cpus);
        if let Some(line) = self.summary.line(self.cpus) {
            tracing::info!(target: "tessera_bar::stats", "summary: {line}");
        }
    }
}
