# Spec 01 — Drive Safety Classification & Hard/Soft Guardrails

## 1. Objective

Prevent accidental data loss by evaluating every candidate block device against deterministic, fail-closed safety rules before any writable file descriptor is opened.

## 2. Drive Metadata Model

Every enumerated drive (`DriveInfo`) carries:
- `id`: Stable OS identifier (e.g., `/dev/disk4`, `/dev/sdb`, `\\.\PhysicalDrive2`, or `virtual://disk0`)
- `raw_path`: Character/raw device path used for unbuffered I/O (e.g., `/dev/rdisk4` on macOS, `/dev/sdb` on Linux, `\\.\PhysicalDrive2` on Windows)
- `display_name`: Human-readable vendor + model string
- `size_bytes`: Total addressable media capacity in bytes
- `logical_block_size` / `physical_block_size`: Sector sizes (default 512 / 4096)
- `bus_type`: `Usb | SdCard | Thunderbolt | Virtual | Nvme | Sata | AppleFabric | Pcie | Unknown`
- `is_removable`: OS-reported removable flag
- `is_system_disk`: Hosts `/`, `/System`, `C:\`, EFI System Partition of the active OS, or Recovery volume
- `is_apfs_synthesized`: macOS APFS synthesized container (`synthesized` in `diskutil info`)
- `is_read_only`: Hardware or OS write-protect state
- `mount_points`: Currently mounted volume paths on any child partition
- `partition_count`: Number of existing partitions

## 3. Hard-Block Rules (Unconditionally Unflashable)

If **any** of the following hold, `SafetyStatus::Blocked(reasons)` is returned and both the CLI, GUI, and MCP server refuse to open the device for writing:

1. **`SystemDrive`**: `is_system_disk == true`, or any mount point is `/`, `/System`, `/System/Volumes/Data`, `/boot`, `/boot/efi`, or `C:\`.
2. **`ApfsSynthesized`**: `is_apfs_synthesized == true` (macOS virtual APFS containers must never be written directly).
3. **`InternalBus`**: `bus_type` is `Nvme`, `Sata`, `AppleFabric`, or `Pcie` AND `!is_removable` (virtual `FileBlockDevice` targets use `BusType::Virtual` and are eligible).
4. **`ReadOnly`**: `is_read_only == true`.
5. **`InsufficientCapacity`**: When an image size `required_bytes` is known and `size_bytes < required_bytes` (or `size_bytes == 0`).
6. **`MountedSourceImage`**: The canonical path of the source image file resides under one of the target drive's `mount_points`.

## 4. Soft-Warning Rules (Eligible with Explicit User Acknowledgement)

If no hard blocks apply, `SafetyStatus::Eligible { warnings }` is returned. Soft warnings include:
- **`LargeDriveWarning`**: `size_bytes >= 256 GiB` (`256 * 1024^3` bytes) — guards against accidentally wiping external backup HDDs/SSDs.
- **`MultiPartitionWarning`**: `partition_count > 1` — warns that multiple existing volumes will be destroyed.
- **`MountedVolumesWarning`**: `!mount_points.is_empty()` — informs the user that mounted volumes will be unmounted before flashing.

## 5. UI & Automation Enforcement

- Blocked drives are collapsed under a locked section in the GPUI app and cannot be selected.
- Physical drives require a high-friction Safety Confirmation Sheet in the GUI, `--yes` or interactive prompt in the CLI, and a 120s single-use `plan_flash` token + `RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1` in the MCP server.
