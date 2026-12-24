<p align="center">
  <img src="assets/icon-512.png" alt="RustyFlash — The Ignited Drive" width="128" height="128" />
</p>

# RustyFlash

**A 3.67 MiB native OS image flasher written from scratch in Rust + GPUI — zero Electron, zero telemetry, 12 ms pre-window startup, 115 MiB live Metal GPU RSS, multi-drive fan-out, and a built-in MCP server.**

![RustyFlash 25-second demo](demo_workspace/rustyflash_demo.gif)

---

## Why RustyFlash?

Flashing a Linux ISO, Raspberry Pi image, or Windows 11 installer shouldn't require a 250 MiB Chromium browser or ad-injected telemetry panels. RustyFlash is a clean-room, dual-licensed (`MIT OR Apache-2.0`) native utility built on a 6-crate Rust `edition = "2024"` architecture with an **Obsidian Copper** / **Alabaster Copper** GPUI desktop interface, scriptable JSON CLI, and native `rmcp` Model Context Protocol server.

### Highlights

- **Streaming 4 MiB Aligned Engine**: Decompresses `.gz`, `.xz`, `.zst`, `.bz2`, and `.zip` on the fly with zero temp files, computing SHA-256 during the write pass and verifying via a fresh sector-aligned uncached (`F_NOCACHE` / `FILE_FLAG_NO_BUFFERING`) read-back pass.
- **macOS Raw USB Boot Contract & Elevation**: Automates `diskutil unmountDisk force`, raw `/dev/rdiskN` writes with `F_NOCACHE`, dual hardware flushes (`F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE`), `diskarbitrationd` `EBUSY`/`EAGAIN` retry on Cold SHA-256 read-back, post-verify auto-eject, and native macOS administrator authentication when flashing physical drives unprivileged.
- **Windows Physical Drive HAL & UAC**: Enumerates physical disks via `IOCTL_STORAGE_QUERY_PROPERTY` + `IOCTL_DISK_GET_DRIVE_GEOMETRY_EX`, hard-blocks `%SystemDrive%` and internal fixed disks via `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS`, locks & dismounts mounted volumes (`FSCTL_LOCK_VOLUME` + `FSCTL_DISMOUNT_VOLUME` retry), writes unbuffered with `FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH` + `FlushFileBuffers`, and embeds `assets/icon.ico` + a UAC `requireAdministrator` manifest (built & uploaded on `windows-latest` CI).
- **Zero-Copy Multi-Drive Fan-Out**: Broadcasts `Arc<[u8]>` buffers to `1..=N` targets simultaneously with per-drive fault isolation and `<250 ms` cooperative cancellation.
- **Hard-Wired Drive Safety**: Unconditionally blocks OS/root disks, macOS APFS synthesized containers, internal non-removable drives, read-only media, and undersized targets; warns on external drives `>= 256 GiB` or multi-partition media.
- **Windows 11 Unattend & Linux Persistence**: Generates strictly XML-escaped `autounattend.xml` (TPM/SecureBoot/RAM bypass, `BYPASSNRO`, local account, privacy toggles) and 1 MiB-aligned `casper-rw` / `persistence` layouts.
- **Built-in `rmcp` MCP Server**: Exposes 7 typed tools and 3 live resources over stdio JSON-RPC so AI coding agents can inspect images, verify checksums, plan flashes, and test on virtual disks with 4-layer physical-write guardrails.

---

## Benchmarks

Measured on **Apple M5 Pro (15 cores, 24 GiB RAM, macOS 27.2.1)** using stripped `--release` binaries (`lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`, `opt-level = 3`). Full methodology in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).

| Metric | RustyFlash App (GPUI) | RustyFlash CLI | RustyFlash MCP | Reference: Electron Flasher* | Reference: Native Win32 Flasher* |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Stripped Release Binary** | **3.67 MiB** | **2.24 MiB** | **2.75 MiB** | ~150–320 MiB (bundled Chromium) | ~1.4 MiB (Windows-only) |
| **Cold Start (Median, 15 runs)** | **12.19 ms**† | **4.94 ms** | — | ~1,200–2,500 ms | ~40–80 ms |
| **Live Window RSS (Metal GPU)** | **115.0 MiB** | — | — | ~180–350 MiB | ~12–25 MiB |
| **Pre-Window / CLI Peak RSS** | **7.50 MiB**† | **6.70 MiB** | — | — | — |
| **Telemetry / Ads** | **0 (None)** | **0 (None)** | **0 (None)** | Opt-out analytics / promo panel | None |
| **Cross-Platform (macOS/Linux/Win)** | **Yes** | **Yes** | **Yes** | Yes | Windows only |

> \*Reference baselines are unmeasured published/typical footprint ranges; RustyFlash columns are direct live measurements on this machine.
> †Pre-window startup (`--benchmark-startup-exit`) measures process + `AppViewModel` + `diskutil` initialization prior to Cocoa/Metal window creation; **115.0 MiB** is the measured live Metal GPU window RSS.

**End-to-End Virtual Disk Pipeline Throughput (Write + Dual Flush + Cold SHA-256 Read-Back Verify):**
- **64 MiB Raw Image → Virtual Disk**: **156.9 MiB/s** (`408 ms`)
- **4 MiB High-Entropy `.img.zst` → Virtual Disk**: **125.0 MiB/s** (`32 ms`)

---

## Quickstart

### Build from Source

```bash
cargo build --release --workspace
```

### Launch the 120fps GPUI Desktop App

```bash
./target/release/rustyflash-app
```

Toggle **Virtual Disk Mode** in the top bar and click **+ Virtual Disk** to test multi-drive fan-out, power drawer options, and live telemetry without touching physical hardware.

#### macOS First Launch (Unsigned Open-Source Build)

Prebuilt macOS `.dmg` releases are ad-hoc signed rather than Apple-notarized. After dragging `RustyFlash.app` into `/Applications`, if macOS Gatekeeper blocks the first launch, either:

- Open **System Settings → Privacy & Security** and click **Open Anyway** next to RustyFlash, **or**
- Clear the quarantine attribute once from Terminal:
  ```bash
  xattr -cr /Applications/RustyFlash.app
  ```

### Custom Theme Overrides (`theme.toml`)

RustyFlash defaults to **Obsidian Copper** (dark) and **Alabaster Copper** (light) (see [`DESIGN.md`](DESIGN.md)). You can optionally override any hex color token in `~/.config/rustyflash/theme.toml`:

```toml
[dark]
accent = "#F97316"
window_bg = "#0C0C0E"

[light]
accent = "#EA580C"
```

### CLI Usage (`rustyflash`)

```bash
# List connected drives (with safety classification)
./target/release/rustyflash drives --all --json

# Inspect an OS image (magic bytes, MBR/GPT, ISO9660/El Torito, Windows layout)
./target/release/rustyflash inspect --image tests/fixtures/generated/golden_boot.img.zst --json

# Preview a Windows 11 autounattend.xml
./target/release/rustyflash unattend-preview --username builder --bypass-tpm --bypass-nro

# Flash safely to a virtual file-backed block device (full write + cold SHA-256 verify)
./target/release/rustyflash flash \
  --image tests/fixtures/generated/golden_boot.img.zst \
  --target /tmp/virtual_usb.img \
  --virtual-target \
  --virtual-size-mib 16 \
  --json
```

### MCP Server (`rustyflash-mcp`)

Run over stdio directly or via the CLI subcommand:

```bash
./target/release/rustyflash-mcp
# or:
./target/release/rustyflash mcp
```

See [`docs/MCP_SETUP.md`](docs/MCP_SETUP.md) for Claude Desktop, Cursor, and Gemini CLI configuration plus the 4-layer physical-write safety protocol (`dry_run: true` by default, 120s `plan_flash` confirmation token, hard drive-safety gate, and `RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1`).

---

## Architecture

| Crate | Responsibility | Unsafe Policy |
| :--- | :--- | :--- |
| `rustyflash-format` | Magic-byte sniffer, streaming `.gz`/`.xz`/`.zst`/`.bz2`/`.zip` readers, MBR/GPT/ISO9660/El Torito inspector, `autounattend.xml`, Linux persistence, `SHA256SUMS` | `#![forbid(unsafe_code)]` |
| `rustyflash-hal` | `DriveEnumerator` & `BlockDevice` traits, `FileBlockDevice` with fault injection, OS backends (macOS, Linux, Windows) | `#![deny(unsafe_op_in_unsafe_fn)]` + `// SAFETY:` |
| `rustyflash-core` | Drive safety evaluator, 4 MiB aligned streaming pipeline, zero-copy `Arc<[u8]>` multi-drive fan-out, cancellation, read-back verification | `#![forbid(unsafe_code)]` |
| `rustyflash-cli` | Scriptable CLI (`drives`, `inspect`, `unattend-preview`, `flash`, `mcp`) with `--json` output | `#![forbid(unsafe_code)]` |
| `rustyflash-mcp` | Official `rmcp` stdio MCP server (7 tools, 3 resources, local IPC bridge) | `#![forbid(unsafe_code)]` |
| `rustyflash-app` | Native GPUI desktop application (Obsidian/Alabaster Copper UI, sparkline telemetry, Power Drawer, Safety Confirmation Sheet) | `#![forbid(unsafe_code)]` |

---

## Verification & Clean-Room Assurance

- **Feature Parity Matrix**: [`docs/PARITY.md`](docs/PARITY.md)
- **Known Gaps & Roadmap**: [`docs/GAPS.md`](docs/GAPS.md)
- **Design System & Icons**: [`DESIGN.md`](DESIGN.md) (`assets/logo.svg`, `assets/icon-512.png`, `assets/icon.icns`, `assets/icon.ico`)
- **Clean-Room & DMCA Audit**: [`docs/CLEANROOM_AUDIT.md`](docs/CLEANROOM_AUDIT.md) — **PASS (0 violations)** across 530 audited crate packages (zero GPL/LGPL/AGPL/SSPL dependencies, zero third-party vendor code, logos, or trademarks).

## License

Dual-licensed under **MIT** ([`LICENSE-MIT`](LICENSE-MIT)) or **Apache-2.0** ([`LICENSE-APACHE`](LICENSE-APACHE)) at your option. See [`NOTICE`](NOTICE) for clean-room authorship details.
