# RustyFlash Benchmarks (`docs/BENCHMARKS.md`)

Measured on real host hardware using stripped `--release` binaries (`lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`, `opt-level = 3`).

## Test Environment

- **Date**: 2026-12-23 22:48:49 UTC (live Metal window RSS verified 2026-12-24)
- **CPU**: Apple M5 Pro (15 cores)
- **Memory**: 24 GiB
- **OS**: macOS 27.2.1
- **Hardware Safety**: All automated flash throughput tests ran strictly against `FileBlockDevice` virtual disks (zero writes to host physical drives).

## Binary Size, Startup & Memory (Measured vs. Published Reference Baselines)

| Metric | RustyFlash App (GPUI) | RustyFlash CLI | RustyFlash MCP | Reference: Electron Flasher* | Reference: Native Win32 Flasher* |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Stripped Release Binary** | **3.67 MiB** | **2.24 MiB** | **2.75 MiB** | ~150–320 MiB (bundled Chromium) | ~1.4 MiB (Windows-only) |
| **Cold Start (Median, 15 runs)** | **12.19 ms**† | **4.94 ms** | — | ~1,200–2,500 ms | ~40–80 ms |
| **Live Window RSS (Metal GPU)** | **115.0 MiB** | — | — | ~180–350 MiB | ~12–25 MiB |
| **Pre-Window / CLI Peak RSS** | **7.50 MiB**† | **6.70 MiB** | — | — | — |
| **Telemetry / Ads** | **0 (None)** | **0 (None)** | **0 (None)** | Opt-out analytics / promo panel | None |
| **Cross-Platform (macOS/Linux/Win)** | **Yes** | **Yes** | **Yes** | Yes | Windows only |

> \*Reference baselines are unmeasured published/typical footprint ranges for Electron-based cross-platform flashers and single-OS Win32 flashers; RustyFlash columns are direct live measurements on this machine.
> †`rustyflash-app --benchmark-startup-exit` measures process startup + `AppViewModel::new()` + host `diskutil` drive enumeration prior to Cocoa/Metal window creation; **115.0 MiB** is the directly measured live Metal GPU window RSS on macOS.

## Streaming Pipeline Throughput (Write + Dual Flush + Cold SHA-256 Read-Back Verify)

| Workload | Measured End-to-End Throughput (Write + Verify) |
| :--- | :--- |
| 64 MiB Raw Image -> Virtual Disk | **156.9 MiB/s (408 ms)** |
| 4 MiB High-Entropy `.img.zst` -> Virtual Disk | **125.0 MiB/s (32 ms)** |
