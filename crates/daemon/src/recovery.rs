//! Crash recovery: what Tessera changed on foreign windows that must be undone if it stops
//! without cleaning up (crash, `taskkill`, power loss of the process).
//!
//! The recovery file lists the windows Tessera currently hides, the windows it made transparent
//! and the windows whose title bar it removed, each with its identity ([`SessionWindow`]: handle, executable, process id and
//! process start time). Window handles are reused, so a later instance only touches a listed
//! window if its identity still matches: after a reboot or once the application restarted, the
//! entry is ignored and a foreign window that happens to get the same handle is left alone.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tessera_core::WindowId;
use tessera_core::snapshot::SessionWindow;

/// Contents of the recovery file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryState {
    /// Format version, see [`RecoveryState::VERSION`].
    pub version: u32,
    /// Windows hidden by Tessera.
    #[serde(default)]
    pub hidden: Vec<SessionWindow>,
    /// Windows Tessera made layered/transparent. A window stays listed until it is destroyed:
    /// resetting the opacity of a window that is opaque already does nothing.
    #[serde(default)]
    pub transparent: Vec<SessionWindow>,
    /// Windows whose title bar Tessera removed.
    #[serde(default)]
    pub captionless: Vec<SessionWindow>,
}

impl RecoveryState {
    /// Current format version; files with another version are ignored.
    pub const VERSION: u32 = 1;
}

/// The windows Tessera changed, with their identities.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tracked {
    /// Windows hidden by Tessera.
    pub hidden: BTreeMap<WindowId, SessionWindow>,
    /// Windows made transparent by Tessera.
    pub transparent: BTreeMap<WindowId, SessionWindow>,
    /// Windows whose title bar Tessera removed.
    pub captionless: BTreeMap<WindowId, SessionWindow>,
}

impl Tracked {
    /// The file contents for this state.
    #[must_use]
    pub fn to_state(&self) -> RecoveryState {
        RecoveryState {
            version: RecoveryState::VERSION,
            hidden: self.hidden.values().cloned().collect(),
            transparent: self.transparent.values().cloned().collect(),
            captionless: self.captionless.values().cloned().collect(),
        }
    }

    /// Adds the entries of a recovery file (entries already tracked keep their identity).
    pub fn merge(&mut self, state: RecoveryState) {
        if state.version != RecoveryState::VERSION {
            tracing::warn!(version = state.version, "ignoring recovery file with unsupported version");
            return;
        }
        for w in state.hidden {
            self.hidden.entry(w.id).or_insert(w);
        }
        for w in state.transparent {
            self.transparent.entry(w.id).or_insert(w);
        }
        for w in state.captionless {
            self.captionless.entry(w.id).or_insert(w);
        }
    }

    /// Drops everything recorded about a window.
    pub fn forget(&mut self, window: WindowId) -> bool {
        let a = self.hidden.remove(&window).is_some();
        let b = self.transparent.remove(&window).is_some();
        let c = self.captionless.remove(&window).is_some();
        a || b || c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ident(id: u64, exe: &str) -> SessionWindow {
        SessionWindow { id: WindowId(id), exe: exe.into(), pid: 1, process_started: 2 }
    }

    #[test]
    fn roundtrip_and_merge() {
        let mut t = Tracked::default();
        t.hidden.insert(WindowId(1), ident(1, "a.exe"));
        t.transparent.insert(WindowId(2), ident(2, "b.exe"));
        let state = t.to_state();
        let json = serde_json::to_string(&state).unwrap();
        let back: RecoveryState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);

        let mut fresh = Tracked::default();
        fresh.hidden.insert(WindowId(1), ident(1, "new.exe"));
        fresh.merge(back);
        assert_eq!(fresh.hidden[&WindowId(1)].exe, "new.exe", "the live identity wins");
        assert!(fresh.transparent.contains_key(&WindowId(2)));
        assert!(fresh.forget(WindowId(2)));
        assert!(!fresh.forget(WindowId(2)));
    }

    #[test]
    fn other_versions_are_ignored() {
        let mut t = Tracked::default();
        t.merge(RecoveryState { version: 99, hidden: vec![ident(1, "a.exe")], ..RecoveryState::default() });
        assert!(t.hidden.is_empty());
    }
}
