//! Shared benchmark phase orchestration, independent of the GUI.
use crate::workload::{Workload, DEFAULT};
use crate::metrics::Counters;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase { Warmup, Measurement, Cooldown }

pub struct ResultRow {
    pub workload: Workload,
    pub write: bool,
    pub rates: (f64, f64, f64),
}

pub fn execute(
    cancel: &AtomicBool,
    mut run: impl FnMut(Workload, bool, Phase) -> io::Result<(Counters, Duration)>,
    mut publish: impl FnMut(ResultRow),
) -> io::Result<()> {
    for workload in DEFAULT {
        for write in [false, true] {
            for phase in [Phase::Warmup, Phase::Measurement, Phase::Cooldown] {
                if cancel.load(Ordering::Relaxed) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                let (counters, elapsed) = run(workload, write, phase)?;
                if cancel.load(Ordering::Relaxed) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                if phase == Phase::Measurement {
                    let rates = counters.rates(elapsed).ok_or_else(||
                        io::Error::new(io::ErrorKind::InvalidData, "empty measurement"))?;
                    publish(ResultRow { workload, write, rates });
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_measurements_are_published() {
        let cancel = AtomicBool::new(false);
        let mut phases = Vec::new();
        let mut rows = Vec::new();
        execute(&cancel, |_, _, phase| {
            phases.push(phase);
            let mut counters = Counters::default();
            counters.record(4096, Duration::from_micros(20));
            Ok((counters, Duration::from_secs(1)))
        }, |row| rows.push(row)).unwrap();
        assert_eq!(phases.len(), 24);
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[0].workload, DEFAULT[0]);
        assert!(!rows[0].write);
        assert!(rows[1].write);
    }
}
