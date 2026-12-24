#[path = "../src/benchmark.rs"]
mod benchmark;

use benchmark::{Config, Event};
use std::sync::{atomic::AtomicBool, Arc};

#[test]
fn read_write_are_measured_and_file_is_removed() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = crossbeam_channel::unbounded();
    benchmark::run(Config {
        directory: temp.path().to_path_buf(),
        size_mib: 2,
        passes: 2,
    }, sender, Arc::new(AtomicBool::new(false)));
    let events: Vec<_> = receiver.try_iter().collect();
    assert!(events.iter().any(|event| matches!(event, Event::Completed { write_mbps, read_mbps } if *write_mbps > 0.0 && *read_mbps > 0.0)));
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
}
