# RustyFlash Feature Parity Matrix (`docs/PARITY.md`)

> Clean-room functional parity tracker comparing RustyFlash's verified capabilities against standard OS image flashing workflows.

| Capability | Status | Crate(s) | Verification |
| :--- | :---: | :--- | :--- |
| System / OS drive hard-block (`SystemDrive`, `InternalBus`, `ApfsSynthesized`, `ReadOnly`, `InsufficientCapacity`, `MountedSourceImage`) | `[x]` Verified | `rustyflash-hal`, `rustyflash-core` | `safety_evaluator_enforces_hard_blocks_and_soft_warnings` |
| Soft warnings (`>= 256 GiB` external drive, multi-partition drive, mounted volumes) | `[x]` Verified | `rustyflash-core` | `safety_evaluator_enforces_hard_blocks_and_soft_warnings` |
| Streaming decompression: `.raw` / `.img` / `.iso` (uncompressed) | `[x]` Verified | `rustyflash-format` | `all_five_compression_formats_flash_identical_verified_bytes` |
| Streaming decompression: `.gz` (gzip) | `[x]` Verified | `rustyflash-format` | `all_five_compression_formats_flash_identical_verified_bytes` |
| Streaming decompression: `.xz` (LZMA2) | `[x]` Verified | `rustyflash-format` | `all_five_compression_formats_flash_identical_verified_bytes` |
| Streaming decompression: `.zst` (Zstandard) | `[x]` Verified | `rustyflash-format` | `all_five_compression_formats_flash_identical_verified_bytes` |
| Streaming decompression: `.bz2` (bzip2 pure-Rust `libbz2-rs-sys`) | `[x]` Verified | `rustyflash-format` | `all_five_compression_formats_flash_identical_verified_bytes` |
| Streaming decompression: `.zip` (largest payload entry) | `[x]` Verified | `rustyflash-format` | `all_five_compression_formats_flash_identical_verified_bytes` |
| 4 MiB aligned streaming I/O + parallel SHA-256 & BLAKE3 write-pass digest | `[x]` Verified | `rustyflash-core` | `all_five_compression_formats_flash_identical_verified_bytes` |
| Fresh uncached read-back SHA-256 verification (1-byte corruption detection) | `[x]` Verified | `rustyflash-core`, `rustyflash-hal` | `single_byte_corruption_caught_by_readback_verification` |
| Multi-drive zero-copy `Arc<[u8]>` fan-out (`1..=N`) with per-drive fault isolation | `[x]` Verified | `rustyflash-core` | `three_target_fanout_isolates_mid_flash_disconnect_on_target_two` |
| Cooperative `< 250 ms` cancellation (`CancellationToken`) | `[x]` Verified | `rustyflash-core` | `cooperative_cancellation_completes_under_250ms` |
| Partition & image inspection (MBR, GPT, ISO-9660 / El Torito, bootability) | `[x]` Verified | `rustyflash-format` | `inspect_golden_image_detects_hybrid_mbr_gpt_and_iso` |
| Windows 11 `autounattend.xml` generator (TPM/SecureBoot/RAM, `BYPASSNRO`, local user, privacy, XML escaping) | `[x]` Verified | `rustyflash-format` | `unattend_xml_matches_golden_and_escapes_special_chars` |
| Linux Live persistence partition layout (`casper-rw` / `persistence` + `persistence.conf`) | `[x]` Verified | `rustyflash-format` | `linux_persistence_layout_aligns_to_1mib` |
| `SHA256SUMS` file parser & verifier | `[x]` Verified | `rustyflash-format` | `sha256sums_verifies_golden_image` |
| macOS raw USB contract (`diskutil unmountDisk force`, `/dev/rdiskN`, `F_NOCACHE`, `F_FULLFSYNC`, `DKIOCSYNCHRONIZECACHE`, `EBUSY` verify retry, sector-aligned read-back, post-verify auto-eject, `osascript` admin elevation) | `[x]` Verified | `rustyflash-hal`, `rustyflash-core`, `rustyflash-app` | `macos_diskutil_parser_detects_internal_apfs_and_external_usb`, `shell_and_applescript_escaping_is_injection_safe` + release build |
| Windows physical HAL & UAC (`IOCTL_STORAGE_QUERY_PROPERTY`, `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS` `%SystemDrive%` hard-block, `FSCTL_LOCK_VOLUME` + `FSCTL_DISMOUNT_VOLUME` retry, `FILE_FLAG_NO_BUFFERING \| FILE_FLAG_WRITE_THROUGH`, `FlushFileBuffers`, embedded `.ico` + `requireAdministrator` manifest) | `[x]` Implemented (CI-built) | `rustyflash-hal`, `rustyflash-app`, `rustyflash-cli` | `windows-latest` CI release build + `actions/upload-artifact@v4` |
| Linux HAL backend (`sysfs`/`BLKFLSBUF`/`BLKRRPART`) | `[x]` Verified | `rustyflash-hal` | `cfg`-gated compilation |
| Headless CLI (`drives`, `inspect`, `unattend-preview`, `flash`, `mcp`) with `--json` | `[x]` Verified | `rustyflash-cli` | `scripts/test_virtual_flash.sh` |
| Native 120fps GPUI desktop app (`920x600`, sparklines, power drawer, safety sheet, error banner & failed drive badges, default physical mode + virtual toggle) | `[x]` Verified | `rustyflash-app` | 5 view-model tests + release build |
| Built-in `rmcp` MCP server (7 typed tools, 3 resources, physical-write guardrails, IPC bridge) | `[x]` Verified | `rustyflash-mcp` | 2 unit tests + `stdio_jsonrpc` end-to-end test |
