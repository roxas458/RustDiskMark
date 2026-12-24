# Upstream audit (initial)
Pinned references:
- https://github.com/hiyohiyo/CrystalDiskMark/tree/0ceaa7aee343d039438104fc18b7a7304531cd3d
- https://github.com/microsoft/diskspd/tree/5e7025bfc9d1364f185d4c30963d7ac79195435e
- https://github.com/hiyohiyo/diskspd/tree/b6fbca202a4576a5e8ad8dee560c131dd9aeacdd

CrystalDiskMark DiskBench.cpp prepares a dedicated file, invokes DiskSpd with block size, outstanding requests per thread, thread count, random/sequential access, write ratio, duration and latency collection. It discards the initial preparation run and retains maximum throughput and minimum reported latency independently. Its -S option disables software caching; do not assume hardware write-through is equivalent. DiskSpd replenishes outstanding requests on completion. Its latency histograms separate operation types.

Migration requirements: timed measurement windows, actual completion counts, aligned buffers and offsets, explicit cache policy, cancellation and draining before cleanup. Windows overlapped I/O is the first target. Linux/macOS require separate validation. Existing buffered engine is not compatible yet. Never silently substitute buffered I/O for direct mode.

Comparison protocol: same physical volume, file size, block size, queue depth, threads, data pattern, duration and cache policy; alternate tools and record individual runs, temperature and OS. No parity claims until real measurements are available.
