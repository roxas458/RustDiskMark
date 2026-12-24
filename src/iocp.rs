//! Windows completion port primitives. No requests are submitted by this module yet.
use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

#[repr(C)]
pub struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    event: *mut c_void,
}

impl Overlapped {
    pub fn at(offset: u64) -> Self {
        Self {
            internal: 0,
            internal_high: 0,
            offset: offset as u32,
            offset_high: (offset >> 32) as u32,
            event: ptr::null_mut(),
        }
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn ReadFile(file: *mut c_void, buffer: *mut c_void, bytes: u32,
        transferred: *mut u32, request: *mut Overlapped) -> i32;
    fn WriteFile(file: *mut c_void, buffer: *const c_void, bytes: u32,
        transferred: *mut u32, request: *mut Overlapped) -> i32;
    fn GetQueuedCompletionStatus(
        port: *mut c_void,
        bytes: *mut u32,
        key: *mut usize,
        request: *mut *mut Overlapped,
        timeout: u32,
    ) -> i32;
    fn CancelIoEx(file: *mut c_void, request: *mut Overlapped) -> i32;
    fn CreateIoCompletionPort(
        file: *mut c_void,
        existing: *mut c_void,
        key: usize,
        concurrency: u32,
    ) -> *mut c_void;
}

pub struct Completion {
    pub bytes: u32,
    pub key: usize,
    pub request: *mut Overlapped,
    pub error: Option<io::Error>,
}

pub struct CompletionPort(OwnedHandle);

/// Requests cancellation, not completion. The caller must still drain all
/// outstanding completion packets before releasing request storage.
pub fn cancel_all(file: &std::fs::File) -> io::Result<()> {
    let ok = unsafe { CancelIoEx(file.as_raw_handle(), ptr::null_mut()) };
    if ok != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(1168) {
        Ok(())
    } else {
        Err(error)
    }
}

impl CompletionPort {
    pub fn new(concurrency: u32) -> io::Result<Self> {
        let handle = unsafe {
            CreateIoCompletionPort(-1isize as *mut c_void, ptr::null_mut(), 0, concurrency)
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful creation returns a newly owned kernel handle.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    /// Failed operations also produce packets and must retire their slots.
    pub fn poll(&self, timeout_ms: u32) -> io::Result<Option<Completion>> {
        let mut bytes = 0;
        let mut key = 0;
        let mut request = ptr::null_mut();
        let ok = unsafe {
            GetQueuedCompletionStatus(
                self.0.as_raw_handle(), &mut bytes, &mut key, &mut request, timeout_ms,
            )
        };
        let error = if ok == 0 { Some(io::Error::last_os_error()) } else { None };
        if request.is_null() {
            return match error {
                Some(e) if e.raw_os_error() == Some(258) => Ok(None),
                Some(e) => Err(e),
                None => Err(io::Error::new(io::ErrorKind::InvalidData, "unexpected empty packet")),
            };
        }
        Ok(Some(Completion { bytes, key, request, error }))
    }

    /// The caller must open the file for overlapped I/O.
    pub fn associate(&self, file: &std::fs::File, key: usize) -> io::Result<()> {
        let result = unsafe {
            CreateIoCompletionPort(file.as_raw_handle(), self.0.as_raw_handle(), key, 0)
        };
        if result.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_large_offsets() {
        let request = Overlapped::at(0x123456789abcdef0);
        assert_eq!(request.offset, 0x9abcdef0);
        assert_eq!(request.offset_high, 0x12345678);
        assert!(request.event.is_null());
    }

    #[test]
    fn empty_port_times_out() {
        let port = CompletionPort::new(1).unwrap();
        assert!(port.poll(0).unwrap().is_none());
    }

    #[test]
    fn creates_completion_port() {
        assert!(CompletionPort::new(1).is_ok());
    }
}


/// Heap-allocated, independently aligned request storage.
pub struct Request {
    buffer: std::ptr::NonNull<u8>,
    layout: std::alloc::Layout,
    pub overlapped: Overlapped,
}

impl Request {
    pub fn new(bytes: usize, alignment: usize) -> io::Result<Box<Self>> {
        if !matches!(bytes, 4096 | 131072 | 1048576) || alignment < 512
            || bytes % alignment != 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid buffer geometry"));
        }
        let layout = std::alloc::Layout::from_size_align(bytes, alignment)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid alignment"))?;
        let buffer = std::ptr::NonNull::new(unsafe { std::alloc::alloc_zeroed(layout) })
            .ok_or_else(|| io::Error::new(io::ErrorKind::OutOfMemory, "request allocation failed"))?;
        Ok(Box::new(Self { buffer, layout, overlapped: Overlapped::at(0) }))
    }

    /// # Safety
    /// File must be opened for overlapped I/O and associated with the port.
    /// Caller must keep this allocation and file alive and exclusively reserved
    /// until its completion packet is consumed, including after cancellation.
    /// Offset and buffer geometry must satisfy the device requirements.
    pub unsafe fn submit(&mut self, file: &std::fs::File, offset: u64, write: bool) -> io::Result<()> {
        self.overlapped = Overlapped::at(offset);
        let request = &mut self.overlapped;
        let buffer = self.buffer.as_ptr().cast::<c_void>();
        let bytes = self.layout.size() as u32;
        let ok = if write {
            unsafe { WriteFile(file.as_raw_handle(), buffer, bytes, ptr::null_mut(), request) }
        } else {
            unsafe { ReadFile(file.as_raw_handle(), buffer, bytes, ptr::null_mut(), request) }
        };
        if ok != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(997) { Ok(()) } else { Err(error) }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        unsafe { std::alloc::dealloc(self.buffer.as_ptr(), self.layout) };
    }
}

#[cfg(test)]
mod request_tests {
    use super::*;

    #[test]
    fn independent_aligned_allocations() {
        let a = Request::new(4096, 4096).unwrap();
        let b = Request::new(4096, 4096).unwrap();
        assert_eq!(a.buffer.as_ptr() as usize % 4096, 0);
        assert_ne!(a.buffer, b.buffer);
        assert!(Request::new(4096, 8192).is_err());
    }
}


/// Experimental single-worker runtime. The caller supplies an exclusively
/// owned, prepared overlapped test file, already associated with this port.
/// No other requests may use the port or file during this run.
/// # Safety
/// The file must have the stated length and alignment and must not suppress
/// completion packets for synchronous success.
pub unsafe fn run(
    file: &std::fs::File,
    port: &CompletionPort,
    workload: crate::workload::Workload,
    length: u64,
    alignment: usize,
    duration: std::time::Duration,
    write: bool,
    cancel: &std::sync::atomic::AtomicBool,
) -> io::Result<(crate::metrics::Counters, std::time::Duration)> {
    use std::sync::atomic::Ordering;
    use std::time::Instant;
    if workload.threads != 1 || !workload.valid_geometry(length, alignment)
        || duration.is_zero() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid workload"));
    }
    let mut queue = crate::scheduler::Scheduler::new(workload.queue_depth as usize)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "unsupported queue depth"))?;
    let mut requests = Vec::new();
    for _ in 0..workload.queue_depth {
        requests.push(Request::new(workload.block_bytes, alignment)?);
    }
    let mut counters = crate::metrics::Counters::default();
    let start = Instant::now();
    let mut index = 0u64;
    let blocks = length / workload.block_bytes as u64;
    let mut seed = 0x123456789abcdefu64;
    let mut failure = None;
    let mut stopping = false;
    let mut measured = duration;
    loop {
        if !stopping && (start.elapsed() >= duration || cancel.load(Ordering::Relaxed) || failure.is_some()) {
            measured = start.elapsed();
            stopping = true;
            queue.stop();
            if cancel.load(Ordering::Relaxed) || failure.is_some() {
                if let Err(e) = cancel_all(file) {
                    if failure.is_none() { failure = Some(e); }
                }
            }
        }
        if !stopping {
            while let Some(slot) = queue.reserve(Instant::now()) {
                if workload.random {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    index = seed % blocks;
                }
                let offset = index * workload.block_bytes as u64;
                index = (index + 1) % blocks;
                if let Err(e) = unsafe { requests[slot].submit(file, offset, write) } {
                    queue.complete(slot, Instant::now());
                    failure = Some(e);
                    break;
                }
            }
            if failure.is_some() { continue; }
        }
        if queue.drained() { break; }
        match port.poll(50) {
            Ok(Some(packet)) => {
                let slot = requests.iter_mut().position(|r| std::ptr::eq(&mut r.overlapped, packet.request));
                if let Some(slot) = slot {
                    if let Some(latency) = queue.complete(slot, Instant::now()) {
                        if let Some(e) = packet.error {
                            if !stopping && failure.is_none() { failure = Some(e); }
                        } else if packet.bytes as usize != workload.block_bytes {
                            if failure.is_none() { failure = Some(io::Error::new(io::ErrorKind::UnexpectedEof, "short transfer")); }
                        } else if !stopping && start.elapsed() <= duration {
                            counters.record(packet.bytes as u64, latency);
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(e) => {
                // A broken completion port cannot prove that the kernel has
                // released the buffers. Leak them rather than free live memory.
                let _ = cancel_all(file);
                std::mem::forget(requests);
                return Err(e);
            }
        }
    }
    if let Some(e) = failure { return Err(e); }
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
    }
    Ok((counters, measured))
}
