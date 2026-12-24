//! Geometry queries for a dedicated benchmark file, never a raw device.
use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

#[repr(C)]
#[derive(Default)]
struct SectorInfo {
    logical: u32,
    physical_atomic: u32,
    physical_performance: u32,
    effective_atomic: u32,
    flags: u32,
    sector_offset: u32,
    partition_offset: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetFileInformationByHandleEx(
        file: *mut c_void,
        class: i32,
        info: *mut c_void,
        size: u32,
    ) -> i32;
}

#[derive(Debug)]
pub struct Geometry {
    pub logical: usize,
    pub physical: usize,
    pub alignment: usize,
}

pub fn geometry(file: &File) -> io::Result<Geometry> {
    let mut info = SectorInfo::default();
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            16, // FileStorageInfo
            (&mut info as *mut SectorInfo).cast(),
            std::mem::size_of::<SectorInfo>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let logical = info.logical as usize;
    let physical = info.physical_atomic.max(info.physical_performance)
        .max(info.effective_atomic) as usize;
    if logical < 512 || !logical.is_power_of_two()
        || physical < logical || !physical.is_power_of_two() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported sector geometry"));
    }
    Ok(Geometry { logical, physical, alignment: physical })
}

pub fn check_space(directory: &Path, bytes: u64) -> io::Result<()> {
    let required = bytes.checked_add(64 * 1024 * 1024)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "size overflow"))?;
    if bytes == 0 || fs2::available_space(directory)? < required {
        return Err(io::Error::new(io::ErrorKind::Other, "insufficient benchmark space"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_overflow() {
        assert_eq!(check_space(Path::new("."), u64::MAX).unwrap_err().kind(),
            io::ErrorKind::InvalidInput);
    }

    #[test]
    fn queries_temporary_file_geometry() {
        let file = tempfile::tempfile().unwrap();
        let result = geometry(&file).unwrap();
        assert!(result.alignment >= result.logical);
        assert!(result.physical.is_power_of_two());
    }
}
