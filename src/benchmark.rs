use crossbeam_channel::Sender;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

pub const MIB: u64 = 1024 * 1024;
const BUFFER_SIZE: usize = 1024 * 1024;
const SAFETY_MARGIN: u64 = 64 * MIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Writing,
    Reading,
}
impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Writing => "Sequential write",
            Self::Reading => "Sequential read",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub directory: PathBuf,
    pub size_mib: u64,
    pub passes: u32,
}
impl Config {
    pub fn validate(&self) -> io::Result<u64> {
        if self.size_mib == 0 || self.size_mib > 4096 || !(1..=10).contains(&self.passes) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid size or pass count"));
        }
        let bytes = self.size_mib.checked_mul(MIB).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Test file is too large")
        })?;
        if !self.directory.is_dir() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Directory is unavailable"));
        }
        let available = fs2::available_space(&self.directory)?;
        if available < bytes.saturating_add(SAFETY_MARGIN) {
            return Err(io::Error::new(
                io::ErrorKind::Other,
                format!("Insufficient disk space: require test size + 64 MiB free, have {} MiB", available / MIB),
            ));
        }
        Ok(bytes)
    }
}

#[derive(Debug)]
pub enum Event {
    Progress { phase: Phase, pass: u32, fraction: f32, mbps: f64 },
    Completed { write_mbps: f64, read_mbps: f64 },
    Cancelled,
    Failed(String),
}

struct TempTestFile {
    path: PathBuf,
    file: File,
}
impl TempTestFile {
    fn create(directory: &Path) -> io::Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        for _ in 0..32 {
            let count = SEQUENCE.fetch_add(1, AtomicOrdering::Relaxed);
            let name = format!(
                ".rustdiskmark-{}-{}-{:x}.tmp",
                std::process::id(),
                count,
                randless_nonce()
            );
            let path = directory.join(name);
            match OpenOptions::new().read(true).write(true).create_new(true).open(&path) {
                Ok(file) => return Ok(Self { path, file }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "Unable to allocate unique test file"))
    }
}
impl Drop for TempTestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
fn randless_nonce() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
}

fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"))
    } else {
        Ok(())
    }
}

fn run_inner(cfg: Config, tx: &Sender<Event>, cancel: &AtomicBool) -> io::Result<(f64, f64)> {
    let bytes = cfg.validate()?;
    let mut temp = TempTestFile::create(&cfg.directory)?;
    // Fixed nonzero pattern discourages trivial sparse/zero-block optimizations.
    let mut buffer = vec![0u8; BUFFER_SIZE];
    let mut state: u64 = 0x9e3779b97f4a7c15;
    for chunk in buffer.chunks_exact_mut(8) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        chunk.copy_from_slice(&state.to_le_bytes());
    }
    let mut write_rates = Vec::new();
    let mut read_rates = Vec::new();
    for pass in 1..=cfg.passes {
        for phase in [Phase::Writing, Phase::Reading] {
            cancelled(cancel)?;
            temp.file.seek(SeekFrom::Start(0))?;
            let start = Instant::now();
            let mut transferred = 0u64;
            while transferred < bytes {
                cancelled(cancel)?;
                let len = (bytes - transferred).min(buffer.len() as u64) as usize;
                match phase {
                    Phase::Writing => temp.file.write_all(&buffer[..len])?,
                    Phase::Reading => temp.file.read_exact(&mut buffer[..len])?,
                }
                transferred += len as u64;
                let seconds = start.elapsed().as_secs_f64().max(1e-9);
                let mbps = transferred as f64 / 1_000_000.0 / seconds;
                let _ = tx.send(Event::Progress {
                    phase,
                    pass,
                    fraction: transferred as f32 / bytes as f32,
                    mbps,
                });
            }
            // Flush completed writes to filesystem/storage stack before timing ends.
            if phase == Phase::Writing {
                temp.file.sync_all()?;
            }
            let seconds = start.elapsed().as_secs_f64().max(1e-9);
            let rate = bytes as f64 / 1_000_000.0 / seconds;
            match phase {
                Phase::Writing => write_rates.push(rate),
                Phase::Reading => read_rates.push(rate),
            }
        }
    }
    let mean = |rates: &[f64]| -> f64 {
        rates.iter().sum::<f64>() / rates.len() as f64
    };
    Ok((mean(&write_rates), mean(&read_rates)))
}

pub fn run(cfg: Config, tx: Sender<Event>, cancel: Arc<AtomicBool>) {
    let outcome = run_inner(cfg, &tx, &cancel);
    let event = match outcome {
        Ok((write_mbps, read_mbps)) => Event::Completed { write_mbps, read_mbps },
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Event::Cancelled,
        Err(e) => Event::Failed(e.to_string()),
    };
    let _ = tx.send(event);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_size_and_passes() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Config { directory: dir.path().into(), size_mib: 0, passes: 1 }.validate().is_err());
        assert!(Config { directory: dir.path().into(), size_mib: 1, passes: 0 }.validate().is_err());
    }
    #[test]
    fn cancelled_run_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = crossbeam_channel::unbounded();
        let cancel = Arc::new(AtomicBool::new(true));
        run(Config { directory: dir.path().into(), size_mib: 1, passes: 1 }, tx, cancel);
        assert!(matches!(rx.try_recv().unwrap(), Event::Cancelled));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    #[test]
    fn real_small_test_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = crossbeam_channel::unbounded();
        run(Config { directory: dir.path().into(), size_mib: 1, passes: 1 }, tx, Arc::new(AtomicBool::new(false)));
        assert!(rx.try_iter().any(|e| matches!(e, Event::Completed { .. })));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
