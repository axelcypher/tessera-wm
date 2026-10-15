//! Crash recovery: what Tessera changed on foreign windows that must be undone if it stops
//! without cleaning up (crash, `taskkill`, power loss of the process).
//!
//! The recovery file lists the windows Tessera currently hides, the windows it made transparent
//! and the windows whose title bar it removed, each with its identity ([`SessionWindow`]: handle, executable, process id and
//! process start time). Window handles are reused, so a later instance only touches a listed
//! window if its identity still matches: after a reboot or once the application restarted, the
//! entry is ignored and a foreign window that happens to get the same handle is left alone.
//!
//! The file also records what Tessera changed on the desktop icons (made them translucent, hid
//! them): the next start (or `tesserac stop` while Tessera does not run) undoes exactly that. It
//! needs no identity: it only removes the layering Tessera added and shows the view Tessera hid,
//! which is how Explorer creates it, and leaves it hidden if the shell hides the icons on its own
//! (Windows' "Show desktop icons" setting, the `NoDesktop` policy).
//!
//! Each hidden window also records how it was hidden (`SW_HIDE` or minimizing): the next
//! instance may use another hiding behaviour, and a window hidden by minimizing that is invisible
//! by now was hidden by its application since, which must stay so.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use tessera_common::desktop::IconChanges;
use tessera_core::WindowId;
use tessera_core::settings::HidingBehaviour;
use tessera_core::snapshot::SessionWindow;

/// Contents of the recovery file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryState {
    /// Format version, see [`RecoveryState::VERSION`].
    pub version: u32,
    /// Windows hidden by Tessera (also windows it minimized whose application hid them on top,
    /// until the application shows them again: they are restored then).
    #[serde(default)]
    pub hidden: Vec<SessionWindow>,
    /// The windows of `hidden` that Tessera hid by minimizing them (the others with `SW_HIDE`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minimized: Vec<WindowId>,
    /// Windows Tessera made layered/transparent. A window stays listed until it is destroyed:
    /// resetting the opacity of a window that is opaque already does nothing.
    #[serde(default)]
    pub transparent: Vec<SessionWindow>,
    /// Windows whose title bar Tessera removed (until giving it back is confirmed).
    #[serde(default)]
    pub captionless: Vec<SessionWindow>,
    /// What Tessera changed on the desktop icons; listed until a stop gave them their normal look
    /// back. The first format wrote `true` (read as both changes).
    #[serde(default, skip_serializing_if = "IconsRecord::is_empty")]
    pub desktop_icons: IconsRecord,
}

/// What Tessera changed on the desktop icons, as written to the recovery file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "IconsRecordFile")]
pub struct IconsRecord {
    /// Tessera made the icon view layered.
    pub layered: bool,
    /// Tessera hid the icon view.
    pub hidden: bool,
}

impl IconsRecord {
    fn is_empty(&self) -> bool {
        !self.layered && !self.hidden
    }
}

/// The forms the field had: `true` (first format) or the record.
#[derive(Deserialize)]
#[serde(untagged)]
enum IconsRecordFile {
    Changed(bool),
    Record {
        #[serde(default)]
        layered: bool,
        #[serde(default)]
        hidden: bool,
    },
}

impl From<IconsRecordFile> for IconsRecord {
    fn from(file: IconsRecordFile) -> Self {
        match file {
            IconsRecordFile::Changed(any) => Self { layered: any, hidden: any },
            IconsRecordFile::Record { layered, hidden } => Self { layered, hidden },
        }
    }
}

impl From<IconChanges> for IconsRecord {
    fn from(c: IconChanges) -> Self {
        Self { layered: c.layered, hidden: c.hidden }
    }
}

impl From<IconsRecord> for IconChanges {
    fn from(r: IconsRecord) -> Self {
        Self { layered: r.layered, hidden: r.hidden }
    }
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
    /// Windows of `hidden` hidden by minimizing (entries for other windows are meaningless).
    pub minimized: BTreeSet<WindowId>,
    /// Windows made transparent by Tessera.
    pub transparent: BTreeMap<WindowId, SessionWindow>,
    /// Windows whose title bar Tessera removed.
    pub captionless: BTreeMap<WindowId, SessionWindow>,
    /// What Tessera changed on the desktop icons.
    pub desktop_icons: IconChanges,
}

impl Tracked {
    /// The file contents for this state.
    #[must_use]
    pub fn to_state(&self) -> RecoveryState {
        RecoveryState {
            version: RecoveryState::VERSION,
            hidden: self.hidden.values().cloned().collect(),
            minimized: self.minimized.iter().copied().filter(|w| self.hidden.contains_key(w)).collect(),
            transparent: self.transparent.values().cloned().collect(),
            captionless: self.captionless.values().cloned().collect(),
            desktop_icons: self.desktop_icons.into(),
        }
    }

    /// How a hidden window was hidden.
    #[must_use]
    pub fn hiding(&self, window: WindowId) -> HidingBehaviour {
        if self.minimized.contains(&window) { HidingBehaviour::Minimize } else { HidingBehaviour::Hide }
    }

    /// Records a window Tessera hides (with the identity it has now) and how.
    pub fn hide(&mut self, identity: SessionWindow, how: HidingBehaviour) {
        let w = identity.id;
        self.hidden.insert(w, identity);
        if how == HidingBehaviour::Minimize {
            self.minimized.insert(w);
        } else {
            self.minimized.remove(&w);
        }
    }

    /// Drops a window from the hidden windows. Returns whether it was listed.
    pub fn unhide(&mut self, window: WindowId) -> bool {
        self.minimized.remove(&window);
        self.hidden.remove(&window).is_some()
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
        self.minimized.extend(state.minimized);
        for w in state.transparent {
            self.transparent.entry(w.id).or_insert(w);
        }
        for w in state.captionless {
            self.captionless.entry(w.id).or_insert(w);
        }
        self.desktop_icons = self.desktop_icons.union(state.desktop_icons.into());
    }

    /// Drops everything recorded about a window.
    pub fn forget(&mut self, window: WindowId) -> bool {
        let a = self.unhide(window);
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
    fn the_desktop_icons_survive_the_roundtrip() {
        let mut t = Tracked::default();
        let json = serde_json::to_string(&t.to_state()).unwrap();
        assert!(!json.contains("desktop_icons"), "not written while unchanged: {json}");
        t.desktop_icons = IconChanges { layered: false, hidden: true };
        let json = serde_json::to_string(&t.to_state()).unwrap();
        assert!(json.contains(r#""desktop_icons":{"layered":false,"hidden":true}"#), "{json}");
        let back: RecoveryState = serde_json::from_str(&json).unwrap();
        let mut fresh = Tracked { desktop_icons: IconChanges { layered: true, hidden: false }, ..Tracked::default() };
        fresh.merge(back);
        assert_eq!(fresh.desktop_icons, IconChanges::ALL, "merged");
        // A file written before the field existed still reads, and the first format too.
        let old: RecoveryState = serde_json::from_str(r#"{"version":1,"hidden":[],"transparent":[]}"#).unwrap();
        assert!(!IconChanges::from(old.desktop_icons).any());
        let first: RecoveryState = serde_json::from_str(r#"{"version":1,"desktop_icons":true}"#).unwrap();
        assert_eq!(IconChanges::from(first.desktop_icons), IconChanges::ALL);
    }

    #[test]
    fn other_versions_are_ignored() {
        let mut t = Tracked::default();
        t.merge(RecoveryState { version: 99, hidden: vec![ident(1, "a.exe")], ..RecoveryState::default() });
        assert!(t.hidden.is_empty());
    }
}
