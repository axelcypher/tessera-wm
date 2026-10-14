//! The GPU source: the performance counters `\GPU Engine(*)\Utilization Percentage` and
//! `\GPU Adapter Memory(*)\Dedicated Usage` (the counters Task Manager shows), read with one
//! persistent PDH query.
//!
//! The utilisation is a rate counter: the first collection only primes it, so the first value
//! appears one short delay after the start. The engine instances (one per process and engine)
//! are expanded again at every collection; collecting them costs noticeably more than the other
//! sources, which is why the default interval is 5 seconds.

use std::time::Duration;

use windows::Win32::System::Performance::{
    PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::{PCWSTR, w};

use super::poller::{Probe, Reading};
use crate::metrics::{self, GpuInfo};
use crate::sources::SourceUpdate;

/// Delay of the second collection after the query was opened.
const PRIME_DELAY: Duration = Duration::from_millis(500);
/// Retry interval while the counters are not available.
const REOPEN: Duration = Duration::from_secs(60);
/// `PDH_CSTATUS_VALID_DATA` and `PDH_CSTATUS_NEW_DATA`: the item holds a value.
const VALID: [u32; 2] = [0, 1];
/// `PDH_FMT_NOCAP100`: utilisation values above 100 are not clamped by PDH (they are clamped
/// after summing, like Task Manager does).
const NOCAP100: u32 = 0x0000_8000;

/// A PDH query with its two counters, closed when dropped.
struct Query {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: Option<PDH_HCOUNTER>,
}

impl Query {
    fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: valid out pointer; the query is owned (and closed) by `Query`.
        let rc = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) };
        if rc != 0 {
            tracing::debug!("PdhOpenQueryW failed: {rc:#x}");
            return None;
        }
        let mut this = Self { query, engines: PDH_HCOUNTER::default(), memory: None };
        let mut engines = PDH_HCOUNTER::default();
        // SAFETY: open query, static counter path, valid out pointer.
        let rc = unsafe {
            PdhAddEnglishCounterW(this.query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &raw mut engines)
        };
        if rc != 0 {
            // PDH_CSTATUS_NO_OBJECT: no GPU (or a driver without these counters).
            tracing::debug!("the GPU engine counters are not available: {rc:#x}");
            return None;
        }
        this.engines = engines;
        let mut memory = PDH_HCOUNTER::default();
        // SAFETY: as above.
        let rc = unsafe {
            PdhAddEnglishCounterW(this.query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &raw mut memory)
        };
        this.memory = (rc == 0).then_some(memory);
        // SAFETY: open query. The first collection primes the rate counter.
        unsafe { PdhCollectQueryData(this.query) };
        Some(this)
    }

    /// The formatted values of every instance of a (wildcard) counter.
    fn values<T>(
        &self,
        counter: PDH_HCOUNTER,
        format: PDH_FMT,
        value: impl Fn(&PDH_FMT_COUNTERVALUE_ITEM_W) -> T,
    ) -> Option<Vec<(String, T)>> {
        let (mut size, mut count) = (0u32, 0u32);
        // SAFETY: a size query (no buffer) on a counter of this open query.
        let rc = unsafe { PdhGetFormattedCounterArrayW(counter, format, &raw mut size, &raw mut count, None) };
        if rc != PDH_MORE_DATA || size == 0 {
            // PDH_INVALID_DATA right after opening: the rate counter is not primed yet.
            return None;
        }
        // The buffer holds the item array followed by the instance name strings; allocated as
        // items so that it is suitably aligned.
        let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); usize::try_from(size).ok()?.div_ceil(item_size)];
        // SAFETY: the buffer has at least `size` bytes, as PDH asked for.
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(counter, format, &raw mut size, &raw mut count, Some(buffer.as_mut_ptr()))
        };
        if rc != 0 {
            return None;
        }
        let count = usize::try_from(count).unwrap_or(0).min(buffer.len());
        let items = buffer[..count]
            .iter()
            .filter(|item| VALID.contains(&item.FmtValue.CStatus))
            .map(|item| {
                // SAFETY: PDH set `szName` to a NUL-terminated string inside `buffer`, which is
                // alive here.
                let name = unsafe { item.szName.to_string() }.unwrap_or_default();
                (name, value(item))
            })
            .collect();
        Some(items)
    }

    fn read(&self) -> Option<GpuInfo> {
        // SAFETY: open query.
        let rc = unsafe { PdhCollectQueryData(self.query) };
        if rc != 0 {
            tracing::debug!("PdhCollectQueryData failed: {rc:#x}");
            return None;
        }
        let engines = self.values(self.engines, PDH_FMT(PDH_FMT_DOUBLE.0 | NOCAP100), |item| {
            // SAFETY: the value was formatted as a double (PDH_FMT_DOUBLE).
            unsafe { item.FmtValue.Anonymous.doubleValue }
        })?;
        let percent = metrics::gpu_usage(engines.iter().map(|(n, v)| (n.as_str(), *v)))?;
        let memory = self.memory.and_then(|counter| {
            let adapters = self.values(counter, PDH_FMT_LARGE, |item| {
                // SAFETY: the value was formatted as a 64-bit integer (PDH_FMT_LARGE).
                unsafe { item.FmtValue.Anonymous.largeValue }
            })?;
            // The adapter with the most dedicated memory in use (the discrete GPU next to an
            // integrated one).
            adapters.iter().map(|(_, v)| u64::try_from(*v).unwrap_or(0)).max()
        });
        Some(GpuInfo { percent, memory })
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: the query was opened by PdhOpenQueryW and is closed exactly once (with its
        // counters).
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Reads the GPU usage.
pub(crate) struct GpuProbe {
    query: Option<Query>,
    /// The query was just opened: the next reading only completes the priming.
    priming: bool,
}

impl GpuProbe {
    pub(crate) fn new() -> Self {
        let query = Query::open();
        Self { priming: query.is_some(), query }
    }
}

impl Probe for GpuProbe {
    fn read(&mut self, interval: Duration) -> Reading {
        if self.query.is_none() {
            self.query = Query::open();
            self.priming = self.query.is_some();
        }
        let Some(query) = &self.query else {
            return Reading::new(Some(SourceUpdate::Gpu(None)), interval.max(REOPEN));
        };
        if std::mem::take(&mut self.priming) {
            // The first collection happened in `open`; the first value needs a second one a
            // moment later.
            return Reading::new(None, PRIME_DELAY);
        }
        Reading::new(Some(SourceUpdate::Gpu(query.read())), interval)
    }
}
