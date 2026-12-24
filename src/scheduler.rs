//! Platform-independent accounting for outstanding requests.
use std::time::{Duration, Instant};

pub struct Scheduler {
    slots: Vec<Option<Instant>>,
    stopping: bool,
}

impl Scheduler {
    pub fn new(depth: usize) -> Option<Self> {
        if !matches!(depth, 1 | 8 | 32) {
            return None;
        }
        Some(Self { slots: vec![None; depth], stopping: false })
    }

    pub fn reserve(&mut self, now: Instant) -> Option<usize> {
        if self.stopping {
            return None;
        }
        let index = self.slots.iter().position(Option::is_none)?;
        self.slots[index] = Some(now);
        Some(index)
    }

    pub fn complete(&mut self, index: usize, now: Instant) -> Option<Duration> {
        let issued = self.slots.get_mut(index)?.take()?;
        Some(now.saturating_duration_since(issued))
    }

    pub fn stop(&mut self) {
        self.stopping = true;
    }

    pub fn outstanding(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn drained(&self) -> bool {
        self.stopping && self.outstanding() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_and_replenishment() {
        for depth in [1, 8, 32] {
            let mut queue = Scheduler::new(depth).unwrap();
            let now = Instant::now();
            for index in 0..depth {
                assert_eq!(queue.reserve(now), Some(index));
            }
            assert_eq!(queue.reserve(now), None);
            assert_eq!(queue.complete(0, now), Some(Duration::ZERO));
            assert_eq!(queue.complete(0, now), None);
            assert_eq!(queue.reserve(now), Some(0));
            assert_eq!(queue.outstanding(), depth);
        }
    }

    #[test]
    fn stop_requires_drain() {
        let mut queue = Scheduler::new(8).unwrap();
        let now = Instant::now();
        queue.reserve(now);
        queue.stop();
        assert_eq!(queue.reserve(now), None);
        assert!(!queue.drained());
        assert_eq!(queue.complete(0, now + Duration::from_millis(2)), Some(Duration::from_millis(2)));
        assert!(queue.drained());
    }

    #[test]
    fn invalid_depth_rejected() {
        assert!(Scheduler::new(0).is_none());
        assert!(Scheduler::new(33).is_none());
    }
}
