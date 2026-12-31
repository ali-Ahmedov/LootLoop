use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use crate::error::{CoreError, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledEvent {
    pub time: f64,
    pub seq: u64,
    pub id: String,
    pub source_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TimeKey(f64);

impl Eq for TimeKey {}

impl PartialOrd for TimeKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TimeKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0
            .partial_cmp(&other.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    }
}

#[derive(Default, Clone)]
pub struct Scheduler {
    queue: BinaryHeap<Reverse<(TimeKey, u64, String, String)>>,
    cancelled: HashSet<String>,
    next_seq: u64,
}

impl Scheduler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schedule(&mut self, at: f64, id: &str, source_id: &str) -> Result<()> {
        if !at.is_finite() {
            return Err(CoreError::Validation(format!(
                "event {id} time {at} must be finite"
            )));
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.queue.push(Reverse((
            TimeKey(at),
            seq,
            id.to_string(),
            source_id.to_string(),
        )));
        Ok(())
    }

    pub fn cancel(&mut self, id: &str) -> bool {
        self.cancelled.insert(id.to_string())
    }

    pub fn is_cancelled(&self, id: &str) -> bool {
        self.cancelled.contains(id)
    }

    pub fn peek_time(&self) -> Option<f64> {
        let mut queue = self.queue.clone();
        loop {
            let Reverse((time, _, id, _)) = queue.peek()?.clone();
            if self.cancelled.contains(&id) {
                queue.pop();
            } else {
                return Some(time.0);
            }
        }
    }

    pub fn pop_due(&mut self, now: f64) -> Option<ScheduledEvent> {
        loop {
            let Reverse((time, seq, id, source_id)) = self.queue.peek()?.clone();
            if self.cancelled.contains(&id) {
                self.queue.pop();
                continue;
            }
            if time.0 > now {
                return None;
            }
            self.queue.pop();
            return Some(ScheduledEvent {
                time: time.0,
                seq,
                id,
                source_id,
            });
        }
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_events_pop_in_time_then_insertion_order() {
        let mut s = Scheduler::new();
        s.schedule(5.0, "b", "src-b").unwrap();
        s.schedule(1.0, "a", "src-a").unwrap();
        s.schedule(5.0, "c", "src-c").unwrap();
        assert_eq!(s.peek_time(), Some(1.0));
        assert_eq!(s.pop_due(0.5), None);
        let first = s.pop_due(5.0).unwrap();
        assert_eq!(first.id, "a");
        let second = s.pop_due(5.0).unwrap();
        assert_eq!(second.id, "b");
        let third = s.pop_due(5.0).unwrap();
        assert_eq!(third.id, "c");
        assert!(s.pop_due(100.0).is_none());
        assert!(s.is_empty());
    }

    #[test]
    fn cancelled_events_never_fire() {
        let mut s = Scheduler::new();
        s.schedule(1.0, "x", "src").unwrap();
        s.schedule(2.0, "y", "src").unwrap();
        assert!(s.cancel("x"));
        assert!(s.is_cancelled("x"));
        assert_eq!(s.pop_due(10.0).unwrap().id, "y");
        assert!(s.pop_due(10.0).is_none());
    }

    #[test]
    fn non_finite_times_rejected() {
        let mut s = Scheduler::new();
        assert!(s.schedule(f64::NAN, "x", "src").is_err());
        assert!(s.schedule(f64::INFINITY, "x", "src").is_err());
    }

    #[test]
    fn pop_order_is_sorted_by_time_then_insertion() {
        for seed in 0..20u64 {
            let mut rng = crate::rng::SeededRng::new(seed);
            let mut s = Scheduler::new();
            for i in 0..50 {
                let at = (rng.next_u64() % 10) as f64;
                s.schedule(at, &format!("e{i}"), "src").unwrap();
            }
            let mut previous: Option<(f64, u64)> = None;
            while let Some(event) = s.pop_due(f64::INFINITY) {
                if let Some((pt, ps)) = previous {
                    assert!(
                        event.time > pt || (event.time == pt && event.seq > ps),
                        "order violated at seed {seed}"
                    );
                }
                previous = Some((event.time, event.seq));
            }
        }
    }

    #[test]
    fn recurring_ties_keep_fifo_order_across_ticks() {
        let mut s = Scheduler::new();
        s.schedule(1.0, "first", "src").unwrap();
        s.schedule(1.0, "second", "src").unwrap();
        for tick in 0..3 {
            let a = s.pop_due(1.0 + tick as f64 * 2.0).unwrap();
            let b = s.pop_due(1.0 + tick as f64 * 2.0).unwrap();
            assert_eq!(a.id, "first");
            assert_eq!(b.id, "second");
            s.schedule(a.time + 2.0, "first", "src").unwrap();
            s.schedule(b.time + 2.0, "second", "src").unwrap();
        }
    }

    #[test]
    fn cancelled_id_stays_cancelled_after_reschedule() {
        let mut s = Scheduler::new();
        s.schedule(1.0, "ev", "src").unwrap();
        assert!(s.cancel("ev"));
        s.schedule(2.0, "ev", "src").unwrap();
        assert!(s.pop_due(10.0).is_none());
    }

    #[test]
    fn recurring_reschedule_uses_scheduled_time() {
        let mut s = Scheduler::new();
        s.schedule(2.0, "tick", "src").unwrap();
        let fired = s.pop_due(3.5).unwrap();
        assert_eq!(fired.time, 2.0);
        s.schedule(fired.time + 2.0, "tick", "src").unwrap();
        assert_eq!(s.peek_time(), Some(4.0));
    }
}
