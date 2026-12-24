# RustyFlash Environment Report

- **Date**: 2026-12-23
- **Host OS**: macOS 27.2.1 (Build 26B131, Darwin 27.2.0 arm64)
- **Hardware**: Apple M5 Pro, 15 logical cores, 24 GiB RAM (`25,769,803,776` bytes)

## Core Rust Toolchain

| Tool | Status | Version / Path |
| :--- | :---: | :--- |
| `rustc` | Installed | `rustc 1.100.1 (20ddd0171 2026-11-25)` (supports `edition = "2024"`) |
| `cargo` | Installed | `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| `clippy` | Installed | `clippy-aarch64-apple-darwin` |
| `rustfmt` | Installed | `rustfmt-aarch64-apple-darwin` |

## Optional & System Utilities

| Tool | Status | Path / Notes |
| :--- | :---: | :--- |
| `git` | Installed | `/usr/bin/git` (`git version 2.54.0`) |
| `brew` | Installed | `/opt/homebrew/bin/brew` (`Homebrew 7.0.22`) |
| `ffmpeg` | Installed | `/opt/homebrew/bin/ffmpeg` (demo video & GIF encoding ready) |
| `hdiutil` | Installed | `/usr/bin/hdiutil` |
| `diskutil` | Installed | `/usr/sbin/diskutil` |
| `zstd` | Installed | `/opt/homebrew/bin/zstd` (`v1.6.0`) |
| `xz` | Installed | `/opt/homebrew/bin/xz` (`5.8.5`) |
| `gzip` | Installed | `/usr/bin/gzip` |
| `bzip2` | Installed | `/usr/bin/bzip2` |
| `zip` / `unzip` | Installed | `/usr/bin/zip`, `/usr/bin/unzip` |
| `python3` | Installed | `/opt/homebrew/bin/python3` (`Python 3.15.3`) |
| `cargo-deny` | Not installed | `deny.toml` configured; `scripts/cleanroom_audit.sh` runs `cargo deny check` when present and falls back to `cargo metadata` SPDX license enforcement |
| `hyperfine` | Not installed | `scripts/bench.sh` uses `hyperfine` when present and falls back to high-precision Python monotonic multi-run timing |
| `qemu-system-*` | Not installed | `scripts/test_qemu_boot.sh` validates bootable MBR/GPT signatures and gracefully skips live QEMU boot if absent |
| `xorriso` / `mtools` | Not installed | Synthetic golden fixtures built deterministically in pure Rust/shell without external ISO tool dependencies |

## Agent Skills & Architecture References

- **Clean-Room Specification Engineering**: Behavioral specifications written from first principles in `docs/specs/01..05`.
- **Rust Edition 2024 Workspace**: 6-crate workspace with `#![forbid(unsafe_code)]` across core, format, CLI, and MCP crates, isolating OS FFI strictly inside `rustyflash-hal`.
- **GPUI Desktop Stack**: Native hardware-instrument desktop application using `gpui` (120fps GPU-accelerated rendering, custom canvas sparklines, zero-scroll `920x600` layout).
- **MCP Server Stack**: Official `rmcp` Rust SDK over stdio JSON-RPC + local Unix-socket IPC bridge.
