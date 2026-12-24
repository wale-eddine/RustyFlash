# Spec 03 — Partition Inspection, Windows 11 Unattend & Linux Persistence

## 1. Image & Partition Table Inspection

`rustyflash-format` inspects the first 64 KiB of any raw or compressed image stream (peeking without full decompression) to detect:
- **Compression / Container Format** via magic bytes:
  - Gzip: `1F 8B`
  - XZ: `FD 37 7A 58 5A 00`
  - Zstandard: `28 B5 2F FD`
  - Bzip2: `42 5A 68`
  - ZIP: `50 4B 03 04`
  - Raw / ISO: fallback
- **MBR**: Boot signature `0x55 0xAA` at offset `510..512`, 4 primary partition entries at `446..510`, protective MBR (`type == 0xEE`) detection.
- **GPT**: Header signature `"EFI PART"` at LBA 1 (offset `512..520`), partition count, usable LBA range.
- **ISO-9660 / El Torito**: Primary Volume Descriptor `"CD001"` at offset `32769` (`0x8001`), Volume Identifier at `32808..32840`, El Torito Boot Record `"EL TORITO SPECIFICATION"` at sector 17 (`0x8807`).

## 2. Windows 11 `autounattend.xml` Generator

Generates a clean-room, schema-valid Microsoft-Windows-Setup `autounattend.xml` (`urn:schemas-microsoft-com:unattend`) with strict XML character escaping (`&`, `<`, `>`, `"`, `'`) on all user-supplied values:

- **`bypass_requirements` (TPM 2.0 / Secure Boot / 4 GB RAM)**: Injects `RunSynchronousCommand` entries in the `windowsPE` pass setting `HKLM\SYSTEM\Setup\LabConfig` DWORD values `BypassTPMCheck=1`, `BypassSecureBootCheck=1`, `BypassRAMCheck=1`.
- **`bypass_microsoft_account` (`BYPASSNRO`)**: Injects `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE\BypassNRO=1` during `specialize` pass.
- **`local_username`**: Optional local Administrator account creation in `oobeSystem` (`UserAccounts/LocalAccounts/LocalAccount`) with XML-escaped username and empty password prompt or user-specified display name.
- **`disable_telemetry_privacy`**: Injects `OOBE` flags (`ProtectYourPC=3`, `HideEULAPage=true`, `HideOnlineAccountScreens=true`, `HideWirelessSetupInOOBE=true`).

## 3. Linux Live Persistence Partition Spec

When flashing a hybrid Linux Live ISO with persistence enabled (`persistence_size_mib > 0`):
- Computes aligned start LBA strictly after the end of the flashed image (aligned to 1 MiB = 2048 sectors).
- Verifies remaining unallocated space on the target drive is at least `persistence_size_mib`.
- Produces a deterministic `PersistencePlan` specifying:
  - Partition label: `casper-rw` (Ubuntu/Debian-casper) or `persistence` (Debian/Kali live-boot)
  - Filesystem type: `ext4`
  - Start offset, length in bytes, and `persistence.conf` content (`/ union\n`)
- Optionally appends/records the persistence partition descriptor in the MBR/GPT table when space permits.

## 4. `SHA256SUMS` Verification

Parses standard GNU coreutils `SHA256SUMS` files (`<64-hex-digest>  <filename>` or `<64-hex-digest> *<filename>`), ignores blank/comment lines, and matches against target image filenames (exact or basename).
