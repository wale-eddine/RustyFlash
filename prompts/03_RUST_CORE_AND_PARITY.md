# Phase 3 — Rust Core, Format, HAL, CLI & QEMU Boot Parity

> **Prerequisites**: Phase 2 complete (`docs/specs/01..06` and `docs/PARITY.md` exist). Read `GEMINI.md`, `PROGRESS_LOG.md`, and all `docs/specs/` files before writing code.
> **Goal**: Implement the complete headless Rust engine across `rustyflash-hal`, `rustyflash-format`, `rustyflash-core`, and `rustyflash-cli`, verify every feature against `FileBlockDevice` and headless QEMU (`scripts/test_qemu_boot.sh`), and update `docs/PARITY.md` and `docs/GAPS.md`.

---

## 1. Non-Negotiable Safety & Code Quality Rules

- **NEVER** write to a real host physical drive in any unit test, integration test, or script. All automated tests MUST use `FileBlockDevice` inside temporary directories (`tempfile::tempdir()`).
- Maintain `#![forbid(unsafe_code)]` in `rustyflash-core`, `rustyflash-format`, and `rustyflash-cli`.
- In `rustyflash-hal`, enforce `#[deny(unsafe_op_in_unsafe_fn)]`, keep `unsafe` strictly inside platform FFI adapter modules, and document every single `unsafe` block with an explicit `// SAFETY:` comment.
- Use `thiserror` for structured library errors and `anyhow` only in binary crates (`rustyflash-cli`). Zero `.unwrap()` in non-test code.

---

## 2. Crate-by-Crate Implementation Requirements

### 2.1 `rustyflash-hal` (Hardware Abstraction & Safety)
Implement per `docs/specs/01_OS_DISK_IO_CONTRACT.md` and `docs/specs/05_DRIVE_SAFETY_CLASSIFIER.md`:
- `BlockDevice` trait + `DriveDescriptor`, `BusType`, `SafetyStatus`, `BlockReason`.
- **`FileBlockDevice`**:
  - Sparse/pre-allocated file backend with configurable capacity, sector size (512 / 4096), alignment assertion (rejects unaligned writes in strict mode), flush counter tracking (`fullfsync_called`, `sync_cache_called`), and fault-injection hook (e.g., fail after $K$ bytes with `io::ErrorKind::BrokenPipe` to test fan-out isolation).
- **Deterministic `DriveSafetyClassifier`**:
  - Pure function classifying any `DriveDescriptor` (plus optional `source_image_path` and `uncompressed_image_size`) into `Eligible` or `Blocked(Vec<BlockReason>)`.
  - Unit-test all 6 hard-block reasons: `SystemDrive`, `InternalBus`, `ApfsSynthesized`, `ReadOnly`, `InsufficientCapacity`, `MountedSourceImage`.
- **macOS Backend (`#[cfg(target_os = "macos")]`)**:
  - Read-only drive enumeration via `diskutil list -plist` / `diskutil info -plist` (or `DiskArbitration` + `IOKit` FFI) accurately detecting `SystemDrive`, `InternalBus`, `ApfsSynthesized`, `ReadOnly`, mount points, and `/dev/rdiskN` mapping.
  - Raw write path implementing all 5 steps of the **Critical macOS Raw USB Boot Contract**:
    1. Unmount all partitions (`DADiskUnmount` / `diskutil unmountDisk force /dev/diskN`).
    2. Open `/dev/rdiskN` (`O_RDWR`) and apply `fcntl(fd, F_NOCACHE, 1)`.
    3. Write 4 MiB aligned chunks (padding final partial sector to physical block size).
    4. Execute **BOTH** `fcntl(fd, F_FULLFSYNC)` **AND** `ioctl(fd, DKIOCSYNCHRONIZECACHE)` before closing.
    5. Reopen `/dev/rdiskN` (`O_RDONLY`) with `fcntl(fd, F_NOCACHE, 1)` for cold read-back SHA-256 verification.
- **Linux (`#[cfg(target_os = "linux")]`) & Windows (`#[cfg(target_os = "windows")]`) Backends**:
  - Implement cleanly behind `cfg` gates matching `docs/specs/01_OS_DISK_IO_CONTRACT.md` so cross-platform CI compiles cleanly on macOS, Linux, and Windows.

### 2.2 `rustyflash-format` (Streaming Decoders & OS Provisioning)
Implement per `docs/specs/02..04`:
- **Zero-Temp-File Streaming Decompression**:
  - Magic-byte detector (`ImageFormat::{Raw, Gzip, Xz, Zstd, Bzip2, Zip}`).
  - Pure-Rust / permissive-licensed decoders (`flate2`, `lzma-rs` or `xz2` with Apache/MIT check via `cargo-deny`, `zstd` / `ruzstd`, `bzip2`, `zip`) wrapped in a unified `StreamingImageReader` implementing `std::io::Read` with zero temp files written to disk.
  - Verify via `cargo deny check` that no GPL/LGPL C bindings sneak in.
- **Image Inspector**:
  - Inspect MBR/GPT partition table headers, ISO-9660 primary volume descriptor (volume ID, El Torito boot catalog presence), hybrid boot detection, and estimated/exact uncompressed size.
- **Windows 11 `autounattend.xml` Generator**:
  - `UnattendConfig` struct with toggles for TPM, Secure Boot, RAM, CPU, Storage, Online-Account (`BypassNRO`), Privacy screens, and optional local username.
  - Strict XML escaping and deterministic XML output matching `docs/specs/03_WIN11_AUTOUNATTEND_SPEC.md`.
  - Unit tests verifying well-formed XML, presence of exact `LabConfig` & `BypassNRO` registry commands, and XML-injection resistance.
- **Linux Live Persistence Partition Builder**:
  - Given a `BlockDevice` (tested on `FileBlockDevice`) containing a flashed hybrid MBR/GPT image and remaining free space:
    - Computes 1 MiB-aligned start LBA and usable size.
    - Writes a valid MBR or GPT partition entry (with recomputed GPT header + partition array CRC32).
    - Initializes a valid persistence volume (`persistence` / `casper-rw`) with `/persistence.conf` (`/ union\n`) when configured.
  - Unit tests verifying GPT CRC32 validity, non-overlapping LBAs, and readable persistence metadata.

### 2.3 `rustyflash-core` (Fan-Out Pipeline, Verification & Planner)
Implement per `docs/specs/02_STREAMING_DECOMPRESSION_AND_FANOUT.md`:
- **4 MiB Aligned Streaming Fan-Out Engine**:
  - Single producer reads 4 MiB chunks from `StreamingImageReader`, updates running SHA-256 digest (and optional expected checksum verifier for SHA-256 / SHA-512 / BLAKE3), wraps chunk in `Arc<[u8]>`, and dispatches to $N$ bounded per-drive channels (bounded capacity so peak RAM stays flat regardless of image size).
  - Independent per-drive writer tasks perform write → dual flush → cold read-back SHA-256 verification.
  - **Fault Isolation Proof**: Integration test flashing 3 `FileBlockDevice` targets concurrently where Target 2 injects a mid-stream I/O error; assert Target 1 and Target 3 report `Verified` with matching SHA-256 while Target 2 reports `Failed` without stalling or corrupting Targets 1 and 3.
- **Flash Planner (`FlashPlan`)**:
  - Dry-run planning model validating source image, expected checksum (if supplied), target drive safety classifications, capacity checks, and optional Windows 11 / Linux persistence post-steps before any write begins.
- **Progress Telemetry Bus**:
  - Structured progress events (`FlashProgressEvent`) emitting per-drive phase, bytes written/verified, instantaneous & EWMA MB/s, ETA, and terminal report (`FlashSummary`).

### 2.4 `rustyflash-cli` (Headless CLI)
Implement subcommands using `clap`:
- `rustyflash list [--json]` — lists detected drives with safety status and block reasons.
- `rustyflash inspect <image> [--json]` — detects compression, ISO/GPT/MBR metadata, bootability.
- `rustyflash verify <image> --expected <hex> [--algo sha256|sha512|blake3]` — streaming checksum verification.
- `rustyflash unattend --tpm --secure-boot --ram --bypass-nro [--user <name>]` — previews generated `autounattend.xml`.
- `rustyflash plan --image <path> --target <device_or_file> [...]` — produces dry-run plan and safety check report.
- `rustyflash flash --image <path> --target <path>... [--virtual] [--dry-run] [--yes] [--win11-bypass] [--persistence-mb <N>]` — executes flash + SHA-256 read-back verification (defaults to safe confirmation unless `--virtual` or explicit `--yes` is passed).

---

## 3. Headless QEMU Boot Verification (`scripts/test_qemu_boot.sh`)

Create `scripts/test_qemu_boot.sh` (`chmod +x`):
1. Generates a tiny synthetic bootable disk image (minimal x86/MBR or EFI boot sector that prints a known serial sentinel string like `RUSTYFLASH_BOOT_OK` over COM1/serial, or boots a minimal verified test payload) and compresses it with `.zst` (or `.gz`).
2. Flashes the compressed image onto a temporary virtual disk file using `rustyflash-cli flash --virtual` (exercising streaming decompression + 4 MiB aligned write + flush + cold read-back SHA-256 verification).
3. Boots the resulting virtual disk headlessly in `qemu-system-x86_64` (with `-nographic -serial stdio -no-reboot` and a strict timeout, e.g., 15 seconds) and asserts the serial output contains `RUSTYFLASH_BOOT_OK` (or clean boot signature).
4. Cleans up all temporary files on exit (`trap ... EXIT`).
5. If `qemu-system-x86_64` is unavailable on the host, fail clearly with install instructions (do not silently fake a pass).

---

## 4. Verification Gates & Scoreboard Update

Run all gates and verify exit code `0`:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
./scripts/test_qemu_boot.sh
```

Update:
1. `docs/PARITY.md`: Mark all completed Phase 3 items `[x]` with exact test names.
2. `docs/GAPS.md`: Log any platform caveats (e.g., Windows/Linux HAL tested via compilation + mocks until CI runners execute).
3. `PROGRESS_LOG.md`: Mark Phase 3 `[x]`, record test counts and QEMU verification output, and hand off to Phase 4 (`prompts/04_GPUI_APP_AND_DESIGN.md`).
