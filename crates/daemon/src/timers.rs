//! A small keyed timer queue for the manager thread.
//!
//! Every timer has a key; scheduling a key again replaces the previous deadline (this is what
//! debouncing needs). The manager sleeps on its message channel until the next deadline, so it
//! only wakes up when a timer is actually due.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::Hash;

/// Keyed one-shot timers ordered by deadline.
#[derive(Debug)]
pub struct TimerQueue<K> {
    heap: BinaryHeap<Reverse<(u64, u64, K)>>,
    /// Pending keys with the sequence number and deadline of their live entry.
    live: HashMap<K, (u64, u64)>,
    seq: u64,
}

impl<K: Clone + Eq + Hash + Ord> Default for TimerQueue<K> {
    fn default() -> Self {
        Self { heap: BinaryHeap::new(), live: HashMap::new(), seq: 0 }
    }
}

impl<K: Clone + Eq + Hash + Ord> TimerQueue<K> {
    /// Schedules (or reschedules) `key` to fire at `at_ms`.
    pub fn schedule(&mut self, key: K, at_ms: u64) {
        self.seq += 1;
        self.live.insert(key.clone(), (self.seq, at_ms));
        self.heap.push(Reverse((at_ms, self.seq, key)));
        // Replaced entries stay in the heap until they surface; keep it from growing without
        // bound when a key is rescheduled very often (e.g. debounced display changes).
        if self.heap.len() > 64 && self.heap.len() > self.live.len() * 4 {
            self.compact();
        }
    }

    /// Schedules `key` unless it is already pending.
    pub fn schedule_if_idle(&mut self, key: K, at_ms: u64) {
        if !self.live.contains_key(&key) {
            self.schedule(key, at_ms);
        }
    }

    /// Cancels a pending timer.
    pub fn cancel(&mut self, key: &K) {
        self.live.remove(key);
    }

    /// Whether `key` is pending.
    #[must_use]
    pub fn is_pending(&self, key: &K) -> bool {
        self.live.contains_key(key)
    }

    /// The deadline of a pending timer.
    #[must_use]
    pub fn deadline(&self, key: &K) -> Option<u64> {
        self.live.get(key).map(|(_, at)| *at)
    }

    /// The earliest pending deadline.
    pub fn next_deadline(&mut self) -> Option<u64> {
        self.discard_stale();
        self.heap.peek().map(|Reverse((at, _, _))| *at)
    }

    /// Removes and returns the next timer that is due at `now_ms`.
    pub fn pop_due(&mut self, now_ms: u64) -> Option<K> {
        self.discard_stale();
        let Reverse((at, _, _)) = self.heap.peek()?;
        if *at > now_ms {
            return None;
        }
        let Reverse((_, _, key)) = self.heap.pop()?;
        self.live.remove(&key);
        Some(key)
    }

    /// Number of pending timers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.live.len()
    }

    /// Whether no timer is pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    fn discard_stale(&mut self) {
        while let Some(Reverse((_, seq, key))) = self.heap.peek() {
            if self.live.get(key).map(|(s, _)| s) == Some(seq) {
                break;
            }
            self.heap.pop();
        }
    }

    fn compact(&mut self) {
        let live = &self.live;
        self.heap =
            self.heap.drain().filter(|Reverse((_, seq, key))| live.get(key).map(|(s, _)| s) == Some(seq)).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fires_in_order_and_replaces() {
        let mut q = TimerQueue::default();
        q.schedule("b", 20);
        q.schedule("a", 10);
        q.schedule("c", 30);
        q.schedule("b", 5); // rescheduled earlier
        assert_eq!(q.next_deadline(), Some(5));
        assert_eq!(q.pop_due(4), None);
        assert_eq!(q.pop_due(100), Some("b"));
        assert_eq!(q.pop_due(100), Some("a"));
        q.cancel(&"c");
        assert_eq!(q.pop_due(100), None);
        assert!(q.is_empty());
        assert_eq!(q.next_deadline(), None);
    }

    #[test]
    fn schedule_if_idle_keeps_the_first_deadline() {
        let mut q = TimerQueue::default();
        q.schedule_if_idle(1, 10);
        q.schedule_if_idle(1, 50);
        assert_eq!(q.next_deadline(), Some(10));
        assert!(q.is_pending(&1));
        assert_eq!(q.pop_due(10), Some(1));
        assert!(!q.is_pending(&1));
    }

    #[test]
    fn heavy_rescheduling_stays_bounded() {
        let mut q = TimerQueue::default();
        for i in 0..10_000u64 {
            q.schedule("debounced", i);
        }
        assert!(q.heap.len() <= 64 * 4 + 1, "heap grew to {}", q.heap.len());
        assert_eq!(q.len(), 1);
        assert_eq!(q.pop_due(u64::MAX), Some("debounced"));
    }
}
