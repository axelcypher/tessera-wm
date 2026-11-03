//! Stack groups of window rules (`stack = "chat"`): a tiled window that Tessera places on a
//! workspace joins the stack of another window of its group there.
//!
//! The group belongs to the window: it is part of the rule outcome stored with the managed
//! window (re-evaluated with the rules, e.g. on a reload or title change). Groups apply per
//! workspace and only when Tessera places the window (it is managed, or an `enforce = "always"`
//! rule moves it to another workspace); a window the user moved out of the stack stays where the
//! user put it.

use crate::model::Workspace;
use crate::window::WindowId;

use super::WindowManager;

impl WindowManager {
    /// The stack group of a managed window (`None`: it has none or is not managed).
    pub(super) fn stack_group_of(&self, w: WindowId) -> Option<&str> {
        self.windows.get(&w).and_then(|m| m.rule.stack.as_deref())
    }

    /// The container of `ws` that a window of `group` joins: one holding another window of the
    /// group. With several, the most recently focused one (by the focus history, then the
    /// focused container of the workspace, then the first in layout order). `except` is the
    /// window being placed. None on a workspace without tiling: it draws no stackbars, so the
    /// windows behind the front window of a stack would be out of reach. Group names ignore the
    /// case of ASCII letters, like workspace names.
    pub(super) fn stack_group_container(&self, ws: &Workspace, group: &str, except: WindowId) -> Option<usize> {
        if !ws.tiling {
            return None;
        }
        let of_group =
            |w: &WindowId| *w != except && self.stack_group_of(*w).is_some_and(|g| g.eq_ignore_ascii_case(group));
        let candidates: Vec<usize> = ws
            .containers()
            .iter()
            .enumerate()
            .filter(|(_, c)| c.windows().iter().any(of_group))
            .map(|(i, _)| i)
            .collect();
        if candidates.len() <= 1 {
            return candidates.first().copied();
        }
        let recent =
            self.focus_history.iter().find_map(|w| ws.container_index_of(*w).filter(|ci| candidates.contains(ci)));
        recent
            .or_else(|| Some(ws.focused_index()).filter(|ci| candidates.contains(ci)))
            .or_else(|| candidates.first().copied())
    }
}
