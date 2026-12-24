//! Independent measurement arithmetic; not yet wired to the buffered engine.
use std::time::Duration;

#[derive(Debug, Default)]
pub struct Counters {
    bytes: u64,
    operations: u64,
    latency_seconds: f64,
}

impl Counters {
    pub fn record(&mut self, bytes: u64, latency: Duration) {
        self.bytes += bytes;
        self.operations += 1;
        self.latency_seconds += latency.as_secs_f64();
    }

    pub fn rates(&self, elapsed: Duration) -> Option<(f64, f64, f64)> {
        let seconds = elapsed.as_secs_f64();
        if seconds == 0.0 || self.operations == 0 {
            return None;
        }
        Some((
            self.bytes as f64 / seconds / 1_000_000.0,
            self.operations as f64 / seconds,
            self.latency_seconds * 1_000_000.0 / self.operations as f64,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_throughput_iops_and_latency() {
        let mut counters = Counters::default();
        counters.record(4096, Duration::from_micros(20));
        counters.record(4096, Duration::from_micros(40));
        let (mbps, iops, latency) = counters.rates(Duration::from_secs(2)).unwrap();
        assert!((mbps - 0.004096).abs() < 1e-12);
        assert_eq!(iops, 1.0);
        assert!((latency - 30.0).abs() < 1e-9);
    }

    #[test]
    fn empty_measurement_is_not_a_score() {
        assert!(Counters::default().rates(Duration::from_secs(1)).is_none());
    }
}
