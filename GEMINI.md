# RustyFlash — Root Autonomous Agent Directive (`GEMINI.md`)

This file is auto-loaded by Gemini Neon at the start of every Task chat in the `rustyflash` repository. Follow every rule in this directive strictly and without exception.

---

## 1. Product Mission & Engineering Targets

**RustyFlash** is a clean-room, cross-platform native OS image flasher written in **Rust** and **GPUI** (`zed-industries/gpui` + `longbridge/gpui-kit`).

- **Binary & Runtime Targets**: ~6 MB stripped release binary, zero telemetry, zero bundled web browser / Electron runtime, 120fps GPU-accelerated UI, sub-50 ms cold start, < 35 MB idle RSS.
- **Safety + Power Feature Parity**:
  - **System-Drive Protection**: Hard-block OS boot/system drives, internal disks, APFS-synthesized containers, read-only devices, and undersized targets before any write descriptor is opened.
  - **Zero-Temp-File Streaming Decompression**: Single-pass streaming decompression and flashing for `.iso`, `.img`, `.raw`, `.gz`, `.xz`, `.zst`, `.bz2`, and `.zip` directly from source stream to block device(s) without staging gigabytes to `/tmp`.
  - **Multi-Drive Fan-Out with Fault Isolation**: Concurrent streaming write to $N$ target drives from a single decompression pipeline using bounded ring buffers; a write error or unplug on one drive isolates and fails only that drive while remaining drives complete cleanly.
  - **Windows 11 Power Provisioning**: Clean-room `autounattend.xml` generation supporting TPM 2.0, Secure Boot, and 4 GB RAM bypasses (`LabConfig` registry keys during WindowsPE), plus local-account / OOBE online-account bypass (`OOBE\BYPASSNRO` / local user provisioning) injected cleanly into the target EFI/FAT32 or UDF/ISO-derived boot layout.
  - **Linux Live Persistence**: Automatic GPT/MBR persistence partition creation (`ext4` labeled `persistence` / `casper-rw` with `persistence.conf` `/ union` where applicable) in remaining unallocated USB space after raw hybrid ISO write.
  - **Built-in MCP Server (`rmcp`)**: Headless, strictly guarded Model Context Protocol server exposing 7 typed tools and an optional local IPC bridge to the GPUI app.

---

## 2. Clean-Room DMCA Firewall (Zero-Tolerance Policy)

RustyFlash is licensed under **`MIT OR Apache-2.0`**. Every line of code, asset, schema, and document must be 100% original clean-room work.

### Permitted Clean-Room Inputs (Phase 2 Only)
- Reverse engineering (`REA_Skill` + `sai2fast/zword`) and public documentation inspection may **ONLY** extract:
  - Behavioral specifications and state machines
  - Binary/partition/XML/filesystem layouts (GPT, MBR, ISO-9660/El Torito, FAT32, ext4 superblock, Windows `autounattend.xml` schema)
  - OS disk API contracts (`DiskArbitration`, `IOKit`, `fcntl`, `ioctl`, Linux `sysfs`/`udev`/`BLKRRPART`, Windows `DeviceIoControl` / `IOCTL_DISK_*`)
  - Synthetic golden test fixtures generated programmatically from scratch
- All Phase 2 outputs live exclusively in `docs/specs/` and `tests/fixtures/` (synthetic only).

### Strictly Forbidden
- Copying, translating line-by-line, or adapting vendor source code from any existing flasher.
- Including third-party binary blobs, vendor icons, logos, UI screenshots, or trademarks (`Balena`, `Etcher`, `Rufus`, or derivatives) in code, assets, tests, or branding.
- Linking or vendoring **GPL**, **LGPL**, or **AGPL** crates or C libraries anywhere in the dependency graph.
- Committing copyrighted OS ISOs (Windows, macOS, commercial Linux) to git.
- License compliance is enforced continuously via `cargo-deny` (`deny.toml`) and `scripts/cleanroom_audit.sh`.

---

## 3. Six-Crate Workspace Architecture

The Cargo workspace MUST use `edition = "2024"` and `resolver = "2"`, dual-licensed `MIT OR Apache-2.0`, with the following 6 crates:

| Crate | Responsibility | Unsafe Code Policy |
| :--- | :--- | :--- |
| `rustyflash-core` | Streaming pipeline, bounded fan-out ring buffers, per-drive fault isolation, SHA-256 / SHA-512 / BLAKE3 verification, flash planner, progress telemetry, state machine | `#![forbid(unsafe_code)]` |
| `rustyflash-format` | Zero-temp-file streaming decoders (`.gz`, `.xz`, `.zst`, `.bz2`, `.zip`), ISO-9660 / El Torito / hybrid MBR+GPT parser, Windows 11 `autounattend.xml` generator, Linux persistence partition builder | `#![forbid(unsafe_code)]` |
| `rustyflash-hal` | `BlockDevice` trait, `FileBlockDevice` virtual backend (for all automated tests), OS drive enumeration, safety classifier, raw block I/O for macOS / Linux / Windows | `#[deny(unsafe_op_in_unsafe_fn)]`; minimal OS FFI only, every `unsafe` block MUST carry a `// SAFETY:` justification |
| `rustyflash-cli` | Headless CLI (`list`, `inspect`, `verify`, `plan`, `flash`, `unattend`), JSON output mode, exit codes, interactive confirmation guard | `#![forbid(unsafe_code)]` |
| `rustyflash-mcp` | Official `rmcp` MCP server (stdio + optional local Unix-socket/named-pipe IPC bridge to GPUI app) with 7 typed tools and multi-layer physical-write guards | `#![forbid(unsafe_code)]` |
| `rustyflash-app` | Native 120fps GPUI desktop application (`zed-industries/gpui` + `longbridge/gpui-kit`), 3-step precision workflow, live throughput sparklines, multi-drive cards, power-options drawer | No `unsafe` unless required by platform window/icon interop; if absent, `#![forbid(unsafe_code)]` |

---

## 4. Critical macOS Raw USB Boot Contract

On macOS, buffered `/dev/diskN` writes or incomplete cache flushes silently produce unbootable USB drives. `rustyflash-hal` MUST implement this exact 5-step sequence on macOS:

1. **Unmount All Partitions**: Unmount every mounted volume on the target whole disk via `DiskArbitration` (`DADiskUnmount` with `kDADiskUnmountOptionWhole`) or verified `diskutil unmountDisk force /dev/diskN` fallback before opening the raw node.
2. **Open Raw Character Device**: Open `/dev/rdiskN` (never `/dev/diskN`) with `O_RDWR`, and immediately disable unified buffer caching with `fcntl(fd, F_NOCACHE, 1)`.
3. **4 MiB Aligned Writes**: Write strictly in **4 MiB (`4 * 1024 * 1024` bytes)** aligned chunks (padding the final partial sector to the device's physical block size, typically 512 B or 4096 B).
4. **Dual Barrier Flush**: After the final write completes, flush controller and media caches using **BOTH**:
   - `fcntl(fd, F_FULLFSYNC)`
   - `ioctl(fd, DKIOCSYNCHRONIZECACHE)`
   Close the write file descriptor only after both calls succeed (log and surface explicit error if either fails).
5. **Cold Read-Back SHA-256 Verification**: Reopen `/dev/rdiskN` **read-only** (`O_RDONLY`) with `fcntl(fd, F_NOCACHE, 1)` to bypass the OS page cache, read back the exact flashed byte count in 4 MiB aligned chunks, compute SHA-256, and assert byte-for-byte equality with the source stream digest computed during write.

---

## 5. Hardware Safety & Automated Testing Rules

- **NEVER Write to Host Physical Drives in Tests**: Unit tests, integration tests, benchmarks, and CI MUST exclusively target `FileBlockDevice` (sparse/loopback files in temp directories) and headless QEMU (`scripts/test_qemu_boot.sh`).
- **Physical Safety Invariants**: Every drive returned by `rustyflash-hal` is classified with explicit `SafetyStatus` (`Eligible` vs. `Blocked(Vec<BlockReason>)`). Hard-block reasons include:
  - `SystemDrive` (hosts `/` or OS boot volume or recovery/EFI partition)
  - `InternalBus` (NVMe, SATA, Apple Fabric, PCIe internal — unless explicitly non-system removable media)
  - `ApfsSynthesized` (macOS virtual APFS container disk)
  - `ReadOnly`
  - `InsufficientCapacity` (drive size < uncompressed image size)
  - `MountedSourceImage` (source image file resides on the target drive)
- **MCP Physical-Write Guardrails**: `flash_physical_drive` MUST default to `dry_run: true`, require a short-lived single-use `confirm_token` issued by `plan_flash` (bound to image SHA-256 + target device ID + size + timestamp TTL ≤ 120s), re-verify all hard blocks at execution time, and refuse execution unless `RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1` is set in the environment.

---

## 6. Verification Gates (Required Every Phase)

Before marking any phase complete, run and pass all applicable gates with zero warnings and zero skipped failures:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Additional phase-specific gates:
- **Phase 3+**: `scripts/test_qemu_boot.sh` passes on synthetic bootable image; `docs/PARITY.md` and `docs/GAPS.md` updated.
- **Phase 6+**: `cargo deny check` passes; `scripts/cleanroom_audit.sh` passes with 0 violations; `scripts/bench.sh` updates `docs/BENCHMARKS.md`.
- **Phase 7**: `scripts/seed_demo_workspace.sh` and `scripts/encode_demo.sh` verified; CI workflows linted; all launch assets present.

---

## 7. Mandatory Session Handoff Protocol

Every Task chat MUST follow this exact start-and-finish lifecycle:

1. **Session Start**:
   - Read `GEMINI.md` (auto-loaded) and `PROGRESS_LOG.md`.
   - Read the assigned phase prompt under `prompts/0X_*.md` in full.
   - Verify all prerequisite deliverables from previous phases exist before modifying files.
2. **During Execution**:
   - Follow the assigned phase scope strictly; do not jump ahead into later phases.
   - Record every non-trivial architectural decision, discovered gap, or workaround in `docs/GAPS.md` or `PROGRESS_LOG.md`.
3. **Session End (Mandatory Before Stopping)**:
   - Run all verification gates for the current phase and capture exact command outputs/pass counts.
   - Update `PROGRESS_LOG.md`: mark completed deliverables `[x]`, update `Current Phase` and `Next Phase`, record date, git commit/diff summary, test/clippy/audit results, and explicit handoff notes for the next chat.
   - Leave the working tree clean of temporary files, scratch binaries, or stray test images.
