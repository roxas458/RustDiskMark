use std::path::PathBuf;
use sysinfo::Disks;

#[derive(Clone, Debug)]
pub struct Drive {
    pub name: String,
    pub mount: PathBuf,
    pub available_bytes: u64,
    pub total_bytes: u64,
}

pub fn enumerate() -> Vec<Drive> {
    let disks = Disks::new_with_refreshed_list();
    let mut drives: Vec<Drive> = disks
        .list()
        .iter()
        .filter(|disk| disk.mount_point().is_dir())
        .map(|disk| Drive {
            name: format!(
                "{} ({})",
                disk.name().to_string_lossy(),
                disk.mount_point().display()
            ),
            mount: disk.mount_point().to_path_buf(),
            available_bytes: disk.available_space(),
            total_bytes: disk.total_space(),
        })
        .collect();
    drives.sort_by(|a, b| a.mount.cmp(&b.mount));
    drives.dedup_by(|a, b| a.mount == b.mount);
    drives
}

pub fn free_space(path: &std::path::Path) -> std::io::Result<u64> {
    fs2::available_space(path)
}
