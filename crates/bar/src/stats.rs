//! Self-measurement of the bar's resource use (`tessera-bar --stats <seconds>`).
//!
//! The Windows layer samples the process counters (working set, private bytes, CPU time,
//! handles, GDI and USER objects) at the requested interval; this module turns two samples into
//! the logged line and keeps the summary that is logged when the bar exits, so that the targets
//! of `docs/bar.md` (below 40 MB and 0.5 % CPU while idle) can be verified on a real system.

use std::fmt::Write as _;
use std::time::Duration;

/// One sample of the process counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sample {
    /// Time since the bar started.
    pub uptime: Duration,
    /// User plus kernel CPU time of the process.
    pub cpu: Duration,
    /// Working set in bytes.
    pub working_set: u64,
    /// Peak working set in bytes.
    pub peak_working_set: u64,
    /// Private (committed) bytes.
    pub private_bytes: u64,
    /// Open kernel handles.
    pub handles: u32,
    /// GDI objects.
    pub gdi_objects: u32,
    /// USER objects.
    pub user_objects: u32,
}

/// CPU use between two samples in percent of the whole machine (all `cpus` logical processors,
/// as Task Manager shows it). `None` if no time passed.
#[must_use]
pub fn cpu_percent(prev: &Sample, cur: &Sample, cpus: u32) -> Option<f64> {
    let wall = cur.uptime.checked_sub(prev.uptime)?.as_secs_f64();
    if wall <= 0.0 {
        return None;
    }
    let cpu = cur.cpu.saturating_sub(prev.cpu).as_secs_f64();
    Some(cpu / (wall * f64::from(cpus.max(1))) * 100.0)
}

/// Megabytes (2^20 bytes) with one decimal.
fn mb(bytes: u64) -> String {
    // Display only.
    #[allow(clippy::cast_precision_loss)]
    let v = bytes as f64 / (1024.0 * 1024.0);
    format!("{v:.1} MB")
}

/// The logged line for the interval from `prev` to `cur`.
#[must_use]
pub fn line(prev: &Sample, cur: &Sample, cpus: u32) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "working set {}, private {}, peak working set {}",
        mb(cur.working_set),
        mb(cur.private_bytes),
        mb(cur.peak_working_set)
    );
    if let Some(p) = cpu_percent(prev, cur, cpus) {
        let ms = cur.cpu.saturating_sub(prev.cpu).as_millis();
        let secs = cur.uptime.saturating_sub(prev.uptime).as_secs();
        let _ = write!(out, ", CPU {p:.3} % ({ms} ms in {secs} s)");
    }
    let _ = write!(out, ", handles {}, GDI {}, USER {}", cur.handles, cur.gdi_objects, cur.user_objects);
    out
}

/// Running summary of all samples.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    first: Option<Sample>,
    last: Option<Sample>,
    max_working_set: u64,
    max_private: u64,
    max_cpu_percent: f64,
    samples: u32,
}

impl Summary {
    /// Adds a sample; `cpus` is the number of logical processors.
    pub fn add(&mut self, sample: Sample, cpus: u32) {
        if let Some(prev) = self.last
            && let Some(p) = cpu_percent(&prev, &sample, cpus)
        {
            self.max_cpu_percent = self.max_cpu_percent.max(p);
        }
        self.first.get_or_insert(sample);
        self.last = Some(sample);
        self.max_working_set = self.max_working_set.max(sample.working_set);
        self.max_private = self.max_private.max(sample.private_bytes);
        self.samples += 1;
    }

    /// The summary line, `None` without at least two samples.
    #[must_use]
    pub fn line(&self, cpus: u32) -> Option<String> {
        let (first, last) = (self.first?, self.last?);
        if self.samples < 2 {
            return None;
        }
        let avg = cpu_percent(&first, &last, cpus)?;
        Some(format!(
            "{} samples: average CPU {avg:.3} % (highest interval {:.3} %), highest working set {}, highest private {}",
            self.samples,
            self.max_cpu_percent,
            mb(self.max_working_set),
            mb(self.max_private)
        ))
    }
}

/// Shortest accepted `--stats` interval.
pub const MIN_INTERVAL: Duration = Duration::from_secs(10);

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(secs: u64, cpu_ms: u64, ws_mb: u64) -> Sample {
        Sample {
            uptime: Duration::from_secs(secs),
            cpu: Duration::from_millis(cpu_ms),
            working_set: ws_mb << 20,
            peak_working_set: ws_mb << 20,
            private_bytes: (ws_mb / 2) << 20,
            handles: 300,
            gdi_objects: 12,
            user_objects: 20,
        }
    }

    #[test]
    fn cpu_is_relative_to_all_processors() {
        // 600 ms of CPU in 60 s on 4 processors = 0.25 %.
        let p = cpu_percent(&sample(0, 0, 30), &sample(60, 600, 30), 4).unwrap();
        assert!((p - 0.25).abs() < 1e-9, "{p}");
        assert_eq!(cpu_percent(&sample(5, 0, 1), &sample(5, 10, 1), 4), None, "no time passed");
        assert_eq!(cpu_percent(&sample(6, 0, 1), &sample(5, 10, 1), 4), None);
    }

    #[test]
    fn lines_and_summary() {
        let l = line(&sample(0, 0, 30), &sample(60, 600, 31), 4);
        assert_eq!(
            l,
            "working set 31.0 MB, private 15.0 MB, peak working set 31.0 MB, CPU 0.250 % (600 ms in 60 s), \
             handles 300, GDI 12, USER 20"
        );
        let mut s = Summary::default();
        s.add(sample(0, 0, 30), 4);
        assert_eq!(s.line(4), None);
        s.add(sample(60, 2_400, 34), 4);
        s.add(sample(120, 3_000, 32), 4);
        let summary = s.line(4).unwrap();
        assert!(summary.starts_with("3 samples: average CPU 0.625 % (highest interval 1.000 %)"), "{summary}");
        assert!(summary.contains("highest working set 34.0 MB"), "{summary}");
    }
}
