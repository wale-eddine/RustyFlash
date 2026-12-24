# Spec 02 — Streaming I/O, Alignment & Cold Read-Back Verification

## 1. Zero-Temp-File Streaming Pipeline

RustyFlash decodes compressed images (`.gz`, `.xz`, `.zst`, `.bz2`, `.zip`) and raw images (`.img`, `.raw`, `.iso`) in a single streaming pass directly from the source file into a bounded ring of **4 MiB (`4,194,304` bytes)** aligned chunks. No decompressed temporary files are written to `/tmp` or disk.

## 2. Parallel Write-Pass SHA-256 Digest

As each decompressed chunk is filled from the streaming reader:
1. The uncompressed bytes are fed into a running `Sha256` hasher on the producer thread (tracking exact `uncompressed_bytes`).
2. If the final chunk is not a multiple of the target's physical block size (512 B or 4096 B), a padded copy aligned to the block size is written to the raw block device, while the SHA-256 digest covers the exact `uncompressed_bytes` payload length.
3. The filled chunk is frozen into `Arc<[u8]>` and fanned out with zero extra copies to all active target writer workers.

## 3. Critical macOS Raw USB Boot Contract

On macOS, writing to buffered `/dev/diskN` or skipping controller cache flushes produces silently corrupted or unbootable USB media. `rustyflash-hal` enforces this exact 5-step sequence:

1. **Unmount Whole Disk**: Execute `diskutil unmountDisk force /dev/diskN` (or `DiskArbitration` `DADiskUnmount` with `kDADiskUnmountOptionWhole`) and verify exit status `0`.
2. **Open Raw Character Node**: Open `/dev/rdiskN` (`O_RDWR`) and immediately invoke `fcntl(fd, F_NOCACHE, 1)` to disable the unified buffer cache.
3. **4 MiB Aligned Writes**: Write 4 MiB chunks sequentially, sector-padding only the final partial block.
4. **Dual Barrier Flush**:
   - `fcntl(fd, F_FULLFSYNC)`
   - `ioctl(fd, DKIOCSYNCHRONIZECACHE)` (`0x20006416` on macOS Darwin `sys/disk.h`)
   Both must succeed before closing the write descriptor.
5. **Cold Uncached Read-Back Verification**: Reopen `/dev/rdiskN` read-only (`O_RDONLY`) with `fcntl(fd, F_NOCACHE, 1)`, read back `uncompressed_bytes` in 4 MiB aligned chunks, compute SHA-256, and assert byte-for-byte equality with the write-pass digest.

## 4. Linux & Windows Contracts

- **Linux**: Unmount child partitions via `/proc/mounts`, open `/dev/sdX` or `/dev/mmcblkX` with `O_RDWR | O_SYNC` (and `O_DIRECT` when aligned), issue `fsync` + `ioctl(fd, BLKFLSBUF)` + `ioctl(fd, BLKRRPART)`, then reopen read-only for verification.
- **Windows**: Lock and dismount volumes via `FSCTL_LOCK_VOLUME` + `FSCTL_DISMOUNT_VOLUME`, open `\\.\PhysicalDriveN` with `FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH`, flush buffers, and verify read-back.
