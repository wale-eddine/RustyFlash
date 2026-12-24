# Phase 2 — Clean-Room REA & Behavioral Specifications Playbook

> **Prerequisites**: Phase 1 complete. Read `GEMINI.md` and `PROGRESS_LOG.md` before executing.
> **Goal**: Using the clean-room DMCA firewall (`REA_Skill` + `sai2fast/zword` + public standards), produce complete, implementation-ready behavioral specifications, binary/XML layouts, OS disk API contracts, and synthetic golden fixtures in `docs/specs/` and `tests/fixtures/`, and initialize the parity and gap trackers (`docs/PARITY.md`, `docs/GAPS.md`).

---

## 1. Clean-Room Firewall Rules (Mandatory)

Before writing any file in `docs/specs/`:
- **ALLOWED**: Behavioral state machines, partition table & filesystem binary layouts (GPT, MBR, ISO-9660/El Torito, FAT32, ext4), public Windows Unattended Setup XML schema, public OS kernel/syscall documentation (`DiskArbitration`, `IOKit`, `fcntl`, `ioctl`, `sysfs`, `DeviceIoControl`), edge-case error taxonomies, and **programmatically generated synthetic golden fixtures**.
- **FORBIDDEN**: Copying or paraphrasing vendor source code, pasting decompiled C/JS/TS functions, extracting vendor binary blobs/icons/strings, using third-party trademarks (`Balena`, `Etcher`, `Rufus`), or committing copyrighted OS ISOs.
- Every specification file in `docs/specs/` MUST include a top banner: `Clean-Room Specification — Original behavioral and format contract for RustyFlash (MIT OR Apache-2.0).`

---

## 2. Required Specification Documents (`docs/specs/`)

Author the following 6 thorough, unambiguous specification documents so Phase 3, Phase 4, and Phase 5 can implement directly from them without guesswork:

### 2.1 `docs/specs/01_OS_DISK_IO_CONTRACT.md`
Specify the exact `rustyflash-hal` trait and per-OS raw block I/O contracts:
- **`BlockDevice` trait**: `open_write`, `open_read_verify`, `write_aligned`, `read_aligned`, `sync_and_flush`, `sector_size`, `capacity_bytes`, `unmount_all`.
- **macOS Raw USB Boot Contract (Critical)**:
  1. Unmount all mounted volumes on `/dev/diskN` via `DiskArbitration` (`DADiskUnmount` with `kDADiskUnmountOptionWhole`) with `diskutil unmountDisk force /dev/diskN` fallback and retry/backoff on busy volumes.
  2. Open `/dev/rdiskN` (raw character device, never `/dev/diskN`) with `O_RDWR`, immediately setting `fcntl(fd, F_NOCACHE, 1)`.
  3. Write strictly in **4 MiB (`4,194,304` bytes)** aligned chunks; zero-pad final partial sector to device physical block size.
  4. Flush with **BOTH** `fcntl(fd, F_FULLFSYNC)` **AND** `ioctl(fd, DKIOCSYNCHRONIZECACHE)` before closing the write descriptor.
  5. Reopen `/dev/rdiskN` read-only (`O_RDONLY`) with `fcntl(fd, F_NOCACHE, 1)`, read back the exact flashed byte count in 4 MiB aligned chunks, compute SHA-256, and compare byte-for-byte against the write-pass source SHA-256.
  6. Document exact `IOKit` / `DiskArbitration` properties used to detect internal vs. removable bus, APFS-synthesized containers, read-only media, and mounted system volumes.
- **Linux Contract**:
  - Enumerate via `/sys/block/*` (`removable`, `ro`, `size`, `queue/physical_block_size`, `device/vendor`, `device/model`) and `/proc/mounts`.
  - Unmount partitions cleanly, open `/dev/sdX` or `/dev/nvmeXnY` with `O_RDWR | O_DIRECT | O_EXCL` (aligned buffer), `fsync` + `BLKFLSBUF` + `BLKRRPART`, then reopen `O_RDONLY | O_DIRECT` for SHA-256 read-back.
- **Windows Contract**:
  - Enumerate via SetupAPI / WMI / `IOCTL_STORAGE_QUERY_PROPERTY` (`BusTypeUsb`, `BusTypeSd`, etc.).
  - Lock and dismount volumes (`FSCTL_LOCK_VOLUME`, `FSCTL_DISMOUNT_VOLUME`), open `\\.\PhysicalDriveN` with `FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH`, `FlushFileBuffers`, and cold read-back verification.
- **`FileBlockDevice` Virtual Backend**:
  - Deterministic file-backed `BlockDevice` supporting configurable capacity, sector size (512 / 4096), simulated slow I/O, and injectable write/disconnect faults for unit and fan-out isolation tests.

### 2.2 `docs/specs/02_STREAMING_DECOMPRESSION_AND_FANOUT.md`
Specify the zero-temp-file streaming pipeline:
- **Magic-Byte Format Detection** (sniffs first 512 bytes + optional ZIP EOCD):
  - Raw `.iso` / `.img` / `.raw` (pass-through)
  - `.gz` (`1F 8B`), `.xz` (`FD 37 7A 58 5A 00`), `.zst` (`28 B5 2F FD`), `.bz2` (`42 5A 68`), `.zip` (locate largest `.iso`/`.img`/`.raw` entry inside archive without extracting to disk; reject multi-image ambiguous zips with structured error unless entry is selected).
- **Single-Pass Streaming + Hash Tap**:
  - Decompress directly into a 4 MiB aligned chunk stream.
  - Tap a running SHA-256 (and optional user-supplied SHA-256/SHA-512/BLAKE3 checksum comparison) on the uncompressed byte stream *during* flashing.
- **Multi-Drive Fan-Out with Per-Drive Fault Isolation**:
  - Bounded ring buffer / channel of `Arc<[u8]>` 4 MiB blocks (configurable depth, e.g., 8 slots = 32 MiB peak RAM cap regardless of 8 GB+ image size).
  - Independent writer worker per target drive; if Drive B encounters `EIO` or unplug (`ENXIO`), mark Drive B `Failed(err)`, drop its receiver so it never backpressures the producer, and let Drives A and C finish and verify cleanly.
  - Telemetry snapshot schema: per-drive state (`Queued`, `Unmounting`, `Flashing`, `Flushing`, `Verifying`, `Verified`, `Failed`), bytes written, bytes verified, instantaneous & EWMA MB/s, ETA.

### 2.3 `docs/specs/03_WIN11_AUTOUNATTEND_SPEC.md`
Specify clean-room Windows 11 `autounattend.xml` generation and injection:
- **Supported Feature Flags**:
  - `bypass_tpm_check`: `HKLM\SYSTEM\Setup\LabConfig\BypassTPMCheck = 1` (REG_DWORD)
  - `bypass_secure_boot_check`: `HKLM\SYSTEM\Setup\LabConfig\BypassSecureBootCheck = 1`
  - `bypass_ram_check`: `HKLM\SYSTEM\Setup\LabConfig\BypassRAMCheck = 1`
  - `bypass_cpu_check`: `HKLM\SYSTEM\Setup\LabConfig\BypassCPUCheck = 1`
  - `bypass_storage_check`: `HKLM\SYSTEM\Setup\LabConfig\BypassStorageCheck = 1`
  - `bypass_online_account`: `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE\BypassNRO = 1` + optional local admin account provisioning in `oobeSystem` pass
  - `disable_privacy_questions`: `HideEULAPage`, `HideOEMRegistrationScreen`, `HideOnlineAccountScreens`, `HideWirelessSetupInOOBE`, `ProtectYourPC = 3`
  - `local_username` (validated ASCII/NTFS-safe string; XML-escaped to prevent XML injection)
- **XML Schema Contract**:
  - Valid UTF-8 `unattend` root (`urn:schemas-microsoft-com:unattend`), `windowsPE` pass (`Microsoft-Windows-Setup` `RunSynchronousCommand` entries with deterministic `Order` 1..N) and `oobeSystem` pass (`Microsoft-Windows-Shell-Setup`).
  - Injection target strategy: FAT32 EFI/boot partition root (`\autounattend.xml`) or generated companion FAT32 `UNATTEND` volume when writing GPT hybrid layouts; specify exact validation rules (well-formed XML, exact expected registry commands, zero unescaped user input).

### 2.4 `docs/specs/04_LINUX_PERSISTENCE_SPEC.md`
Specify clean-room Linux live persistence partition creation:
- **Supported Layouts**:
  - Detect hybrid MBR / GPT partition table at the start of the flashed Linux live image.
  - Calculate first 1 MiB-aligned LBA after the end of the flashed image.
  - Validate user-requested persistence size (minimum 256 MiB, maximum remaining free space minus 1 MiB backup GPT tail).
  - Append a new partition entry (MBR primary slot 3/4 or GPT Linux filesystem GUID `0FC63DAF-8483-4772-8E79-3D69D8477DE4`, updating backup GPT header and CRC32 checksums accurately).
  - Format the persistence partition with a clean-room minimal `ext4` (or FAT32 fallback when configured) filesystem labeled `persistence` (Debian/Kali) or `casper-rw` (Ubuntu/Mint), writing `/persistence.conf` containing `/ union\n` for Debian-style persistence.

### 2.5 `docs/specs/05_DRIVE_SAFETY_CLASSIFIER.md`
Specify deterministic drive safety rules:
- Data model: `DriveDescriptor`, `BusType`, `SafetyStatus::{Eligible, Blocked(Vec<BlockReason>)}`.
- Hard-block matrix covering `SystemDrive`, `InternalBus`, `ApfsSynthesized`, `ReadOnly`, `InsufficientCapacity`, `MountedSourceImage`, `ZeroCapacity`.
- Explain why each rule is non-overridable by default and how test fixtures verify every single block reason.

### 2.6 `docs/specs/06_MCP_AND_IPC_PROTOCOL.md`
Specify the `rustyflash-mcp` (`rmcp`) tool schemas and local IPC bridge:
- Exact JSON input/output schemas for all 7 tools:
  1. `list_drives`
  2. `inspect_image`
  3. `verify_checksum`
  4. `generate_unattend_preview`
  5. `plan_flash`
  6. `flash_virtual_image`
  7. `flash_physical_drive`
- Confirmation token format (HMAC/SHA-256 bound to image digest, device ID, capacity, nonce, 120s TTL, single-use memory store).
- Environment variable gate (`RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1`) and `dry_run: true` default.
- Optional local Unix domain socket / named pipe JSON-RPC bridge protocol so an MCP client can inspect live state or trigger a pre-filled confirmation view in `rustyflash-app`.

---

## 3. Synthetic Golden Fixtures (`tests/fixtures/`)

Create a small Rust/shell generator script (`scripts/generate_fixtures.sh` or test helper in `rustyflash-format`) that programmatically produces deterministic, tiny synthetic fixtures (total < 1 MB in repo or generated on demand in `target/fixtures/`):
- A minimal synthetic MBR + GPT hybrid bootable disk image (e.g., 8 MiB sparse or minimal boot sector + FAT12/FAT32 stub) with known SHA-256.
- Compressed copies of a synthetic 1 MiB deterministic pattern image in `.gz`, `.xz`, `.zst`, `.bz2`, and `.zip` formats, all decompressing to the exact same SHA-256.
- Golden `autounattend.xml` snapshots for default bypasses and custom local-user configurations.

---

## 4. Initialize Scoreboards (`docs/PARITY.md` & `docs/GAPS.md`)

1. Create **`docs/PARITY.md`**: Feature-by-feature parity matrix tracking Status (`[ ]` Planned, `[~]` In Progress, `[x]` Verified), Crate, and Automated Test Reference across:
   - System-drive protection (6 block rules)
   - Zero-temp streaming decompression (`.raw`/`.iso`, `.gz`, `.xz`, `.zst`, `.bz2`, `.zip`)
   - Multi-drive fan-out + per-drive fault isolation
   - macOS raw USB boot contract (all 5 steps)
   - Linux & Windows HAL contracts
   - Windows 11 `autounattend.xml` bypasses
   - Linux live persistence partition builder
   - GPUI 120fps desktop UI
   - `rmcp` MCP server (7 tools + safety gates)
   - Headless QEMU boot verification
2. Create **`docs/GAPS.md`**: Living register of known limitations, platform-specific differences, and follow-up engineering items.

---

## 5. Verification Gates & Handoff

1. Audit `docs/specs/` to confirm zero vendor code, zero trademarked names (`Balena`, `Etcher`, `Rufus`), and zero copyrighted binary blobs.
2. Run baseline Cargo checks to confirm workspace remains green:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
3. Update `PROGRESS_LOG.md`: mark Phase 2 `[x]`, summarize specs and fixture generators created, and hand off cleanly to Phase 3 (`prompts/03_RUST_CORE_AND_PARITY.md`).
