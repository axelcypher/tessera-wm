//! Choosing the window that hosts the wallpaper windows (the "WorkerW technique").
//!
//! Explorer draws the desktop in three layers: the static wallpaper, the icons
//! (`SHELLDLL_DefView`) and everything else. A live wallpaper must sit between the first two.
//! Sending the undocumented message `0x052C` to `Progman` makes Explorer split the desktop:
//!
//! * **Before Windows 11 24H2** the icons move into a new top-level `WorkerW`, and the
//!   wallpaper is drawn by the `WorkerW` that follows it in z-order. Wallpaper windows become
//!   children of that second `WorkerW`.
//! * **Windows 11 24H2 and later** ("raised desktop") keep `SHELLDLL_DefView` and a `WorkerW`
//!   as children of `Progman`. Wallpaper windows become children of `Progman`, ordered directly
//!   below `SHELLDLL_DefView` (and so above the `WorkerW` with the static wallpaper).
//!
//! The decision is a pure function of a [`ShellLayout`] snapshot so it can be tested without
//! Windows; the Windows layer gathers the snapshot after sending `0x052C`.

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
pub struct ShellLayout {
    /// `SHELLDLL_DefView` is a direct child of `Progman` (24H2+, or a legacy shell that did not
    /// split the desktop).
    pub defview_in_progman: bool,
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
}

/// Picks the host. See the module documentation.
#[must_use]
pub fn choose_host(layout: &ShellLayout) -> HostChoice {
    if layout.defview_in_progman {
        return HostChoice::Progman;
    }
    let Some(icons) = layout.top_level.iter().position(|w| w.has_defview) else {
        return HostChoice::ProgmanFallback;
    };
    match layout.top_level.iter().skip(icons + 1).position(|w| w.is_worker) {
        Some(offset) => HostChoice::Worker(icons + 1 + offset),
        None => HostChoice::ProgmanFallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER: TopLevel = TopLevel { is_worker: false, has_defview: false };
    const WORKER: TopLevel = TopLevel { is_worker: true, has_defview: false };
    const ICONS: TopLevel = TopLevel { is_worker: true, has_defview: true };

    #[test]
    fn classic_layout_uses_the_worker_after_the_icons() {
        // An unrelated WorkerW above the icons must not be picked.
        let layout =
            ShellLayout { defview_in_progman: false, top_level: vec![OTHER, WORKER, ICONS, OTHER, WORKER, OTHER] };
        assert_eq!(choose_host(&layout), HostChoice::Worker(4));
        let adjacent = ShellLayout { defview_in_progman: false, top_level: vec![ICONS, WORKER] };
        assert_eq!(choose_host(&adjacent), HostChoice::Worker(1));
    }

    #[test]
    fn raised_desktop_uses_progman() {
        let layout = ShellLayout { defview_in_progman: true, top_level: vec![OTHER, WORKER] };
        assert_eq!(choose_host(&layout), HostChoice::Progman);
    }

    #[test]
    fn missing_split_falls_back_to_progman() {
        assert_eq!(choose_host(&ShellLayout::default()), HostChoice::ProgmanFallback);
        let no_worker_after = ShellLayout { defview_in_progman: false, top_level: vec![WORKER, ICONS, OTHER] };
        assert_eq!(choose_host(&no_worker_after), HostChoice::ProgmanFallback);
    }

    #[test]
    fn names() {
        assert_eq!(HostChoice::Worker(3).as_str(), "workerw");
        assert!(HostChoice::Progman.as_str().contains("raised"));
    }
}
