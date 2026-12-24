//! Workload descriptors; queue depths above one require an asynchronous backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Workload {
    pub label: &'static str,
    pub block_bytes: usize,
    pub queue_depth: u32,
    pub threads: u32,
    pub random: bool,
}

pub const DEFAULT: [Workload; 4] = [
    Workload { label: "SEQ1M Q8T1", block_bytes: 1048576, queue_depth: 8, threads: 1, random: false },
    Workload { label: "SEQ1M Q1T1", block_bytes: 1048576, queue_depth: 1, threads: 1, random: false },
    Workload { label: "RND4K Q32T1", block_bytes: 4096, queue_depth: 32, threads: 1, random: true },
    Workload { label: "RND4K Q1T1", block_bytes: 4096, queue_depth: 1, threads: 1, random: true },
];

impl Workload {
    pub fn synchronous_supported(self) -> bool {
        self.queue_depth == 1 && self.threads == 1
    }

    pub fn valid_geometry(self, bytes: u64, alignment: usize) -> bool {
        alignment.is_power_of_two()
            && self.block_bytes != 0
            && self.block_bytes % alignment == 0
            && bytes >= self.block_bytes as u64
            && bytes % self.block_bytes as u64 == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_depth_is_not_emulated() {
        assert!(!DEFAULT[0].synchronous_supported());
        assert!(DEFAULT[1].synchronous_supported());
        assert!(!DEFAULT[2].synchronous_supported());
        assert!(DEFAULT[3].synchronous_supported());
    }

    #[test]
    fn geometry_rejects_partial_blocks() {
        assert!(DEFAULT[3].valid_geometry(1048576, 4096));
        assert!(!DEFAULT[3].valid_geometry(1048577, 4096));
        assert!(!DEFAULT[3].valid_geometry(1048576, 8192));
        assert!(!DEFAULT[3].valid_geometry(1048576, 0));
    }
}
