//! Choosing the window that hosts the wallpaper windows (the "WorkerW technique").
//!
//! Explorer draws the desktop in three layers: the static wallpaper, the icons
//! (`SHELLDLL_DefView`) and everything else. A live wallpaper must sit between the first two.
//! Sending the undocumented message `0x052C` to `Progman` makes Explorer split the desktop:
//!
//! * **Before Windows 11 24H2** the icons move into a new top-level `WorkerW`, and the
//!   wallpaper is drawn by the `WorkerW` that follows it in z-order. Wallpaper windows become
//!   children of that second `WorkerW`.
//! * **Windows 11 24H2 and later** ("raised desktop") keep `SHELLDLL_DefView` and create a
//!   `WorkerW` as children of `Progman`, which has the extended style
//!   `WS_EX_NOREDIRECTIONBITMAP`. Wallpaper windows become children of `Progman`, ordered
//!   directly below `SHELLDLL_DefView` (and so above the `WorkerW` with the static wallpaper).
//!
//! The 24H2 layout is recognised by the `WorkerW` child of `Progman`, or by `Progman`'s
//! `WS_EX_NOREDIRECTIONBITMAP` style while that child does not exist yet. `SHELLDLL_DefView`
//! inside `Progman` alone proves nothing: before 24H2 it is there too until Explorer handled
//! `0x052C`, which a busy Explorer (right after logon) may do only seconds later.
//!
//! The decision is a pure function of a [`ShellLayout`] snapshot so it can be tested without
//! Windows; the Windows layer gathers the snapshot after sending `0x052C`. A decision that is
//! not [`HostDecision::settled`] (Explorer did not answer in time, the split is not visible
//! yet, or only the fallback is available) is re-evaluated after [`recheck_delay`], and the
//! windows move when the result differs; a changed desktop wallpaper triggers a re-evaluation
//! as well.

use std::time::Duration;

/// One top-level window, in z-order (topmost first).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopLevel {
    /// The class name is `WorkerW`.
    pub is_worker: bool,
    /// The window has a `SHELLDLL_DefView` child.
    pub has_defview: bool,
}

/// What the shell looks like after `0x052C`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct ShellLayout {
    /// Explorer answered `0x052C` (within the timeout).
    pub answered: bool,
    /// `SHELLDLL_DefView` is a direct child of `Progman`.
    pub defview_in_progman: bool,
    /// A `WorkerW` is a direct child of `Progman` (24H2 after the split).
    pub worker_in_progman: bool,
    /// `Progman` has `WS_EX_NOREDIRECTIONBITMAP` (24H2).
    pub progman_no_redirection: bool,
    /// Top-level windows in z-order, topmost first.
    pub top_level: Vec<TopLevel>,
}

/// Where wallpaper windows go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostChoice {
    /// Child of `Progman`, ordered directly below `SHELLDLL_DefView` (Windows 11 24H2+).
    Progman,
    /// Child of the top-level window at this index of [`ShellLayout::top_level`]: the `WorkerW`
    /// following the one that contains the icons (classic layout).
    Worker(usize),
    /// Child of `Progman` at the bottom of its children: the split did not happen (Explorer
    /// still starting, or a shell replacement); better than nothing.
    ProgmanFallback,
}

impl HostChoice {
    /// Name for logs and the status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Progman => "progman (raised desktop)",
            Self::Worker(_) => "workerw",
            Self::ProgmanFallback => "progman (fallback)",
        }
    }

    /// Whether the host is the raised desktop of Windows 11 24H2 (wallpaper windows that use a
    /// bitblt swap chain must be layered there, because `Progman` has no redirection surface).
    #[must_use]
    pub const fn raised(self) -> bool {
        matches!(self, Self::Progman)
    }
}

/// The result of [`choose_host`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostDecision {
    /// Where the windows go now.
    pub choice: HostChoice,
    /// Whether the layout is final. Otherwise the choice is re-evaluated after
    /// [`recheck_delay`].
    pub settled: bool,
}

/// Picks the host. See the module documentation.
#[must_use]
pub fn choose_host(layout: &ShellLayout) -> HostDecision {
    // 24H2: the split is visible as a WorkerW inside Progman; Progman without a redirection
    // bitmap is 24H2 before (or without) the split.
    if layout.worker_in_progman || (layout.progman_no_redirection && layout.defview_in_progman) {
        return HostDecision { choice: HostChoice::Progman, settled: layout.answered && layout.worker_in_progman };
    }
    let worker = layout
        .top_level
        .iter()
        .position(|w| w.has_defview)
        .and_then(|icons| layout.top_level.iter().skip(icons + 1).position(|w| w.is_worker).map(|o| icons + 1 + o));
    match worker {
        Some(i) => HostDecision { choice: HostChoice::Worker(i), settled: layout.answered },
        None => HostDecision { choice: HostChoice::ProgmanFallback, settled: false },
    }
}

/// How many times an unsettled decision is re-evaluated.
pub const RECHECKS: u32 = 6;

/// When to re-evaluate an unsettled host decision for the `attempt`-th time (0-based): 1, 2,
/// 4, 8, 16 and 32 seconds after the previous evaluation (about a minute in total, enough for
/// a busy Explorer after logon), then never.
#[must_use]
pub fn recheck_delay(attempt: u32) -> Option<Duration> {
    (attempt < RECHECKS).then(|| Duration::from_secs(1 << attempt))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER: TopLevel = TopLevel { is_worker: false, has_defview: false };
    const WORKER: TopLevel = TopLevel { is_worker: true, has_defview: false };
    const ICONS: TopLevel = TopLevel { is_worker: true, has_defview: true };

    fn classic(top_level: Vec<TopLevel>) -> ShellLayout {
        ShellLayout { answered: true, top_level, ..ShellLayout::default() }
    }

    #[test]
    fn classic_layout_uses_the_worker_after_the_icons() {
        // An unrelated WorkerW above the icons must not be picked.
        let layout = classic(vec![OTHER, WORKER, ICONS, OTHER, WORKER, OTHER]);
        assert_eq!(choose_host(&layout), HostDecision { choice: HostChoice::Worker(4), settled: true });
        let adjacent = classic(vec![ICONS, WORKER]);
        assert_eq!(choose_host(&adjacent).choice, HostChoice::Worker(1));
    }

    #[test]
    fn raised_desktop_uses_progman() {
        let layout = ShellLayout {
            answered: true,
            defview_in_progman: true,
            worker_in_progman: true,
            progman_no_redirection: true,
            top_level: vec![OTHER, WORKER],
        };
        assert_eq!(choose_host(&layout), HostDecision { choice: HostChoice::Progman, settled: true });
        assert!(HostChoice::Progman.raised() && !HostChoice::Worker(1).raised());
        // 24H2 before the split (no WorkerW child yet): Progman, but checked again.
        let early = ShellLayout { worker_in_progman: false, answered: false, ..layout };
        assert_eq!(choose_host(&early), HostDecision { choice: HostChoice::Progman, settled: false });
    }

    #[test]
    fn defview_in_progman_alone_is_not_the_raised_desktop() {
        // Windows 10 / 11 before 24H2 when Explorer did not answer 0x052C in time (busy right
        // after logon): the icons are still in Progman. The old logic took this for 24H2 and
        // never looked again; the windows then ended up behind the WorkerW layers.
        let busy =
            ShellLayout { answered: false, defview_in_progman: true, top_level: vec![OTHER], ..ShellLayout::default() };
        assert_eq!(choose_host(&busy), HostDecision { choice: HostChoice::ProgmanFallback, settled: false });
        // A moment later Explorer has split the desktop: the next check finds the WorkerW.
        let later = ShellLayout { answered: true, defview_in_progman: false, ..classic(vec![OTHER, ICONS, WORKER]) };
        assert_eq!(choose_host(&later), HostDecision { choice: HostChoice::Worker(2), settled: true });
    }

    #[test]
    fn missing_split_falls_back_to_progman_and_is_rechecked() {
        assert_eq!(
            choose_host(&ShellLayout::default()),
            HostDecision { choice: HostChoice::ProgmanFallback, settled: false }
        );
        let no_worker_after = classic(vec![WORKER, ICONS, OTHER]);
        assert_eq!(choose_host(&no_worker_after).choice, HostChoice::ProgmanFallback);
        // Explorer did not answer, but the classic split exists (an earlier 0x052C): use it and
        // check again in case the layout is still changing.
        let unanswered = ShellLayout { answered: false, ..classic(vec![ICONS, WORKER]) };
        assert_eq!(choose_host(&unanswered), HostDecision { choice: HostChoice::Worker(1), settled: false });
    }

    #[test]
    fn rechecks_back_off_and_stop() {
        let delays: Vec<u64> = (0..10).filter_map(recheck_delay).map(|d| d.as_secs()).collect();
        assert_eq!(delays, [1, 2, 4, 8, 16, 32]);
        assert_eq!(recheck_delay(RECHECKS), None);
    }

    #[test]
    fn names() {
        assert_eq!(HostChoice::Worker(3).as_str(), "workerw");
        assert!(HostChoice::Progman.as_str().contains("raised"));
    }
}
