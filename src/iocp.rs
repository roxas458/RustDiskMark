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
    fn CreateIoCompletionPort(
        file: *mut c_void,
        existing: *mut c_void,
        key: usize,
        concurrency: u32,
    ) -> *mut c_void;
}

pub struct CompletionPort(OwnedHandle);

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
    fn creates_completion_port() {
        assert!(CompletionPort::new(1).is_ok());
    }
}
