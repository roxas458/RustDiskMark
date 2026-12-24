//! Experimental synchronous Windows file backend (Q1T1).
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::metrics::Counters;

const NO_BUFFERING: u32 = 0x20000000;
const DELETE_ON_CLOSE: u32 = 0x04000000;

// Conservative alignment for common 512-byte and 4 KiB sectors.
// Other alignment requirements must be rejected by the OS.
#[repr(align(4096))]
struct Block([u8; 1024 * 1024]);

pub struct DirectFile {
    file: File,
    bytes: u64,
    block: usize,
    buffer: Box<Block>,
}

impl DirectFile {
    /// Creates a new dedicated test file; never opens an existing target.
    /// Windows deletes the dedicated file when the last handle closes.
    pub fn create(path: &Path, bytes: u64, block: usize) -> io::Result<Self> {
        if !matches!(block, 4096 | 131072 | 1048576)
            || bytes == 0
            || bytes % block as u64 != 0
        {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid geometry"));
        }
        let mut buffer = Box::new(Block([0; 1024 * 1024]));
        let mut seed = 0x12345678u32;
        for byte in &mut buffer.0 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *byte = seed as u8;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .custom_flags(NO_BUFFERING | DELETE_ON_CLOSE)
            .open(path)?;
        Ok(Self { file, bytes, block, buffer })
    }

    pub fn prepare(&mut self) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        for _ in 0..self.bytes / self.block as u64 {
            self.file.write_all(&self.buffer.0[..self.block])?;
        }
        self.file.sync_all()
    }

    pub fn measure(
        &mut self,
        duration: Duration,
        random: bool,
        write: bool,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> io::Result<(Counters, Duration)> {
        use std::sync::atomic::Ordering;
        let mut counters = Counters::default();
        let start = Instant::now();
        let blocks = self.bytes / self.block as u64;
        let mut index = 0u64;
        let mut seed = 0x123456789abcdefu64;
        while start.elapsed() < duration {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            if random {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                index = seed % blocks;
            }
            self.file.seek(SeekFrom::Start(index * self.block as u64))?;
            let issued = Instant::now();
            let buffer = &mut self.buffer.0[..self.block];
            if write {
                self.file.write_all(buffer)?;
            } else {
                self.file.read_exact(buffer)?;
            }
            counters.record(self.block as u64, issued.elapsed());
            index = (index + 1) % blocks;
        }
        Ok((counters, start.elapsed()))
    }
}
