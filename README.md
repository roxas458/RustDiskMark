# RustDiskMark

Free, open-source, cross-platform disk benchmark written in Rust. Inspired by CrystalDiskMark, with its own implementation and design.

## 0.1.0 Native Benchmark Engine & Desktop Foundation

- Native egui/eframe desktop interface with light/dark mode
- Mounted drive discovery and selection
- Sequential file-based write/read throughput in decimal MB/s
- Configurable test size (16–4096 MiB) and passes (1–10)
- Live progress and cancellation
- Unique create-new temporary file with automatic best-effort cleanup
- Free-space validation and a 64 MiB safety reserve
- GitHub Actions CI for Windows, Linux and macOS; Windows x64 EXE artifact

## Run

Install the latest stable Rust toolchain, then:

```bash
cargo run --release
```

Tests: `cargo test --all-targets`

## Safety and measurement notes

RustDiskMark never directly writes raw block devices. It only creates a new dedicated test file in the selected mount point, and will not overwrite an existing file. **Choose a writable mount.** File creation may fail due to permissions, quota, or antivirus protection.

Writes are timed including final `sync_all`, but standard buffered reads may hit the operating system page cache. Results are not necessarily comparable to CrystalDiskMark or bare-device throughput. A future release will add explicit cache-control/direct-I/O modes with platform-specific alignment. Cancellation is cooperative: it may be delayed while an OS write/flush is blocked. Deletion is best effort; after a crash a leftover `.rustdiskmark-*.tmp` file may require manual removal. No disk benchmark is completely without wear or system impact.

The implementation does not claim to detect physical media type: detection lists mounted volumes, including supported SSD/HDD/NVMe/USB mounts if exposed by the OS.

## License

MIT. See [LICENSE](LICENSE).
