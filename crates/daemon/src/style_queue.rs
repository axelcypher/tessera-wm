//! The queueing policy of the style worker (`win::worker`).
//!
//! Changing a window's style makes Windows *send* messages to the window's thread; an
//! application that does not respond would block the worker and with it the changes of every
//! other window, also the ones that give windows back their title bars and opacity when Tessera
//! stops. So the worker first checks whether the window responds. A command for a window that
//! does not waits here, in order with the later commands for the same window, and is retried
//! later; the commands for other windows go ahead.
//!
//! Portable, so that the desktop simulation of the manager tests runs exactly this logic.

use std::collections::{BTreeMap, VecDeque};

/// Commands waiting for windows that do not respond. `K` identifies a window, `C` is a command.
#[derive(Debug)]
pub struct StyleQueue<K, C> {
    waiting: BTreeMap<K, VecDeque<C>>,
}

impl<K, C> Default for StyleQueue<K, C> {
    fn default() -> Self {
        Self { waiting: BTreeMap::new() }
    }
}

impl<K: Copy + Ord, C> StyleQueue<K, C> {
    /// Executes a command for `window`, unless earlier commands for the window are still
    /// waiting. `exec` returns `false` if the window did not respond (nothing was changed); the
    /// command then waits.
    pub fn submit(&mut self, window: K, cmd: C, exec: impl FnOnce(&C) -> bool) {
        if let Some(queue) = self.waiting.get_mut(&window) {
            queue.push_back(cmd);
        } else if !exec(&cmd) {
            self.waiting.entry(window).or_default().push_back(cmd);
        }
    }

    /// Like [`Self::submit`], but if commands for `window` wait and the last of them `replaces`
    /// matches, `cmd` takes its place instead of queueing behind it: of a series of commands that
    /// supersede each other (the looks of the desktop icons during a fade) only the latest waits.
    pub fn submit_latest(&mut self, window: K, cmd: C, replaces: impl Fn(&C) -> bool, exec: impl FnOnce(&C) -> bool) {
        if let Some(queue) = self.waiting.get_mut(&window) {
            match queue.back_mut() {
                Some(last) if replaces(last) => *last = cmd,
                _ => queue.push_back(cmd),
            }
        } else if !exec(&cmd) {
            self.waiting.entry(window).or_default().push_back(cmd);
        }
    }

    /// Retries the waiting commands, in order per window, as long as `more` allows. A window
    /// that still does not respond is tried once per call.
    pub fn retry(&mut self, mut exec: impl FnMut(K, &C) -> bool, mut more: impl FnMut() -> bool) {
        let windows: Vec<K> = self.waiting.keys().copied().collect();
        for window in windows {
            if !more() {
                return;
            }
            let Some(queue) = self.waiting.get_mut(&window) else { continue };
            while let Some(cmd) = queue.front() {
                if !exec(window, cmd) {
                    break;
                }
                queue.pop_front();
            }
            if queue.is_empty() {
                self.waiting.remove(&window);
            }
        }
    }

    /// The window is gone: its waiting commands are dropped.
    pub fn forget(&mut self, window: K) {
        self.waiting.remove(&window);
    }

    /// Windows with waiting commands.
    pub fn waiting(&self) -> impl Iterator<Item = K> + '_ {
        self.waiting.keys().copied()
    }

    /// Whether no command waits.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn a_window_that_does_not_respond_holds_up_only_its_own_commands() {
        let hung = RefCell::new(BTreeSet::from([1u8]));
        let done = RefCell::new(Vec::new());
        let exec = |w: u8, c: &&str| {
            if hung.borrow().contains(&w) {
                return false;
            }
            done.borrow_mut().push(format!("{w}:{c}"));
            true
        };
        let mut q = StyleQueue::default();
        q.submit(1, "alpha", |c| exec(1, c));
        q.submit(2, "caption", |c| exec(2, c));
        q.submit(1, "opaque", |c| exec(1, c));
        assert_eq!(*done.borrow(), ["2:caption"]);
        assert_eq!(q.waiting().collect::<Vec<_>>(), [1]);
        q.retry(exec, || true);
        assert_eq!(q.waiting().collect::<Vec<_>>(), [1], "still hung");
        hung.borrow_mut().clear();
        q.retry(exec, || true);
        assert!(q.is_empty());
        assert_eq!(*done.borrow(), ["2:caption", "1:alpha", "1:opaque"], "in order per window");
        q.submit(3, "x", |_| false);
        q.forget(3);
        assert!(q.is_empty());
    }

    #[test]
    fn only_the_latest_of_superseding_commands_waits() {
        let mut q: StyleQueue<u8, (char, u8)> = StyleQueue::default();
        let look = |c: &(char, u8)| c.0 == 'l';
        q.submit_latest(1, ('r', 0), look, |_| false);
        for alpha in 1..=10 {
            q.submit_latest(1, ('l', alpha), look, |_| panic!("waits behind the reset"));
        }
        let mut done = Vec::new();
        q.retry(
            |_, c| {
                done.push(*c);
                true
            },
            || true,
        );
        assert_eq!(done, [('r', 0), ('l', 10)], "the reset, then only the last look");
        q.submit_latest(2, ('l', 1), look, |_| false);
        q.submit_latest(2, ('l', 2), look, |_| unreachable!());
        assert_eq!(q.waiting.get(&2).map(VecDeque::len), Some(1), "a waiting look is replaced too");
    }
}
