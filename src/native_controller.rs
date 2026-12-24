//! Experimental native controller. Not exposed to the GUI until validated.
use crate::{controller, iocp, storage};
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub fn execute(directory: &Path, size_mib: u64, cancel: &AtomicBool,
    publish: impl FnMut(controller::ResultRow)) -> io::Result<()> {
    if !(16..=4096).contains(&size_mib) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid test size"));
    }
    let length = size_mib * 1048576;
    storage::check_space(directory, length)?;
    // Exclusive private directory; cleanup is attempted on all return paths.
    let temp = tempfile::Builder::new().prefix("rustdiskmark-").tempdir_in(directory)?;
    let path = temp.path().join("benchmark.bin");
    {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        let mut buffer = vec![0u8; 1048576];
        let mut seed = 0x123456789abcdefu64;
        for _ in 0..size_mib {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            for chunk in buffer.chunks_exact_mut(8) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                chunk.copy_from_slice(&seed.to_le_bytes());
            }
            file.write_all(&buffer)?;
        }
        file.sync_all()?;
    }
    let file = OpenOptions::new().read(true).write(true)
        .custom_flags(0x40000000 | 0x20000000).open(&path)?;
    let geometry = storage::geometry(&file)?;
    let port = iocp::CompletionPort::new(1)?;
    port.associate(&file, 1)?;
    controller::execute(cancel, |workload, write, phase| {
        let duration = match phase {
            controller::Phase::Warmup => Duration::from_secs(2),
            controller::Phase::Measurement => Duration::from_secs(5),
            controller::Phase::Cooldown => {
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(1) {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                return Ok((crate::metrics::Counters::default(), start.elapsed()));
            }
        };
        unsafe { iocp::run(&file, &port, workload, length, geometry.alignment, duration, write, cancel) }
    }, publish)?;
    drop(file);
    drop(port);
    temp.close()
}
