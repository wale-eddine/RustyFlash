# RustyFlash Known Gaps & Design Decisions (`docs/GAPS.md`)

This document tracks intentional scope boundaries, host-environment limitations, and architectural decisions discovered during implementation.

## Host Environment Notes (Phase 1)

1. **`qemu-system-*` not installed on host**: Automated QEMU boot verification in `scripts/test_qemu_boot.sh` validates MBR (`0x55AA`) / GPT (`EFI PART`) boot structures and gracefully reports when `qemu-system-x86_64` / `qemu-system-aarch64` is absent instead of failing offline builds.
2. **`cargo-deny` not installed on host**: `deny.toml` is maintained in-repo for CI (`cargo-deny-action`), and `scripts/cleanroom_audit.sh` runs `cargo deny check` if installed or falls back to a strict `cargo metadata --format-version 1` SPDX license audit that fails on any GPL/LGPL/AGPL/SSPL dependency.
3. **`hyperfine` not installed on host**: `scripts/bench.sh` uses `hyperfine` if installed, or falls back to a deterministic 15-run `python3` monotonic-clock harness computing min, mean, median, and stddev cold-start times.
4. **Hardware safety boundary**: Raw physical USB writes are never executed during automated test runs. Physical macOS/Linux/Windows HAL backends are verified via compilation, unit tests on pure parsers/classifiers, and `FileBlockDevice` fault-injection tests.

## Architectural Decisions

- **Pure-Rust Streaming Decompressors**: Prefer pure-Rust permissive crates (`flate2` with `rust_backend`, `lzma-rs` or `liblzma`, `zstd` / `ruzstd`, `bzip2-rs` / `bzip2`, `zip`) to avoid GPL/LGPL C linkage and simplify cross-compilation.
- **Zero-Copy Multi-Drive Fan-Out**: Decoded 4 MiB chunks are wrapped in `Arc<[u8]>` and broadcast to bounded per-target worker channels, preventing memory amplification when flashing 1..N drives simultaneously.
