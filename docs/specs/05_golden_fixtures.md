# Spec 05 — Deterministic Synthetic Golden Fixtures

## 1. Clean-Room Fixture Guarantee

All test fixtures are generated programmatically from deterministic pseudo-random / structured byte patterns by `scripts/build_fixtures.sh`. Zero copyrighted OS images, binaries, or vendor assets are ever downloaded or committed.

## 2. Generated Fixture Set (`tests/fixtures/generated/`)

1. **`golden_boot.img`** (4 MiB = `4,194,304` bytes):
   - Valid MBR boot signature (`0x55 0xAA` at offset 510)
   - Protective/hybrid MBR partition entry
   - Valid GPT header (`"EFI PART"` at LBA 1, offset 512)
   - ISO-9660 Primary Volume Descriptor (`"CD001"` at offset `0x8001`) with Volume ID `"RUSTYFLASH_SYNTH_OS"`
   - Deterministic PRNG payload across the remaining sectors so every 4 MiB block has high entropy and detects any 1-byte corruption.
2. **Compressed Variants** (all decompressing byte-for-byte identically to `golden_boot.img`):
   - `golden_boot.img.gz`
   - `golden_boot.img.xz`
   - `golden_boot.img.zst`
   - `golden_boot.img.bz2`
   - `golden_boot.img.zip`
3. **`SHA256SUMS`**: Ground-truth SHA-256 checksums for `golden_boot.img` and all compressed variants.
4. **`mock_win_tree/`**: Synthetic minimal directory layout (`sources/install.wim` stub, `efi/boot/bootx64.efi` stub) representing a Windows installation media structure.
5. **`golden_autounattend.xml`**: Expected deterministic XML output for the default Windows 11 bypass + local user configuration.
