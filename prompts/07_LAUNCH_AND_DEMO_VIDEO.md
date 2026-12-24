# Phase 7 — Launch Pack, Cross-Platform CI/CD & 25-Second Demo Video Pipeline

> **Prerequisites**: Phase 6 complete (`bench.sh`, `cleanroom_audit.sh`, `test_qemu_boot.sh`, `cargo deny`, and all workspace tests green). Read `GEMINI.md`, `PROGRESS_LOG.md`, `docs/BENCHMARKS.md`, and `docs/PARITY.md` before executing.
> **Goal**: Ship the complete open-source launch package: a Trendshift-ready `README.md`, cross-platform GitHub Actions CI + release workflows, a 25-second demo video storyboard (`docs/DEMO_VIDEO_SCRIPT.md`), `scripts/seed_demo_workspace.sh`, `scripts/encode_demo.sh` (FFmpeg H.264 MP4 + two-pass `<9.5 MB` GIF), and ready-to-post Show HN / Reddit / X launch templates.

---

## 1. Trendshift-Ready `README.md`

Write a sharp, developer-first, zero-fluff `README.md` grounded strictly in verified metrics from `docs/BENCHMARKS.md` and `docs/PARITY.md`:

- **Hero Block**:
  - Project title + one-line value proposition: Native cross-platform OS image flasher in Rust + GPUI — stripped native binary, zero telemetry, 120fps UI, hard system-drive protection, Windows 11 `autounattend.xml` bypasses, Linux live persistence, multi-drive fan-out, and built-in `rmcp` MCP server.
  - Clean badge row (CI status, License `MIT OR Apache-2.0`, Rust Edition 2024, Zero Telemetry).
  - Embedded demo visual slot (`assets/demo/rustyflash_demo.gif` with clear instructions to generate via `scripts/encode_demo.sh`).
- **Why RustyFlash?**:
  - Highlight the 5 technical pillars: (1) Native Rust + GPUI speed & footprint, (2) Zero-temp-file streaming decompression (`.gz`/`.xz`/`.zst`/`.bz2`/`.zip`) + multi-drive fan-out with per-drive fault isolation, (3) Critical macOS raw USB boot contract (`DiskArbitration` + `/dev/rdiskN` + `F_NOCACHE` + `F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE` + cold SHA-256 read-back), (4) Windows 11 `autounattend.xml` + Linux live persistence, (5) Guarded `rmcp` MCP server for AI-assisted workflows.
  - Keep comparisons strictly factual and clean-room (do not infringe trademarks or make unverified claims; cite actual numbers from `docs/BENCHMARKS.md`).
- **Quick Start & Usage**:
  - Build from source (`cargo build --release`), run GPUI app (`rustyflash-app` and `rustyflash-app --virtual-demo`), CLI examples (`list`, `inspect`, `verify`, `unattend`, `plan`, `flash`), and MCP server JSON configuration snippet for Gemini / Claude Desktop / Cursor / Zed (explicitly documenting the `dry_run: true` default and `RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1` safety gate).
- **Architecture & Safety Overview**:
  - Compact 6-crate workspace table showing `#![forbid(unsafe_code)]` boundaries.
  - Link to `docs/PARITY.md`, `docs/BENCHMARKS.md`, and `scripts/cleanroom_audit.sh`.
- **License**: Dual-licensed under `MIT OR Apache-2.0`.

---

## 2. Cross-Platform GitHub Actions CI & Release Workflows

### 2.1 `.github/workflows/ci.yml`
Runs on every push and pull request:
- **Lint & Audit Job (Ubuntu)**:
  - `cargo fmt --all -- --check`
  - `cargo deny check`
  - `./scripts/cleanroom_audit.sh`
- **Test Matrix (`macos-latest`, `ubuntu-latest`, `windows-latest`)**:
  - Install minimal OS dependencies needed for GPUI/HAL compilation (e.g., Linux `libxcb`/`libxkbcommon`/`libvulkan` dev libs if required).
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- **QEMU Boot Verification Job (`ubuntu-latest` or `macos-latest`)**:
  - Install `qemu-system-x86` and run `./scripts/test_qemu_boot.sh`.

### 2.2 `.github/workflows/release.yml`
Triggered on `v*.*.*` git tags:
- Cross-platform release matrix:
  - `aarch64-apple-darwin` (`macos-14` / `macos-latest`)
  - `x86_64-apple-darwin` (`macos-13` / cross-target)
  - `x86_64-unknown-linux-gnu` (`ubuntu-latest`)
  - `x86_64-pc-windows-msvc` (`windows-latest`)
- Builds stripped `--release` binaries (`rustyflash-app`, `rustyflash-cli`, `rustyflash-mcp`), packages archives (`.tar.gz` / `.zip`), generates `SHA256SUMS.txt`, and publishes a GitHub Release via `softprops/action-gh-release`.

---

## 3. 25-Second Demo Video Storyboard (`docs/DEMO_VIDEO_SCRIPT.md`)

Write a tight, high-impact **25-second** storyboard designed for GitHub README GIFs, X/Twitter, and Show HN:
- **00:00–00:04 (Cold Launch & Footprint)**: Instant GPUI launch (`rustyflash-app --virtual-demo`) showing dark obsidian industrial UI, 3 virtual 32 GB USB targets, and the locked "Protected System Drive (APFS / SystemDrive)" footer.
- **00:04–00:09 (Zero-Temp Compressed Image Drop + Power Options)**: Drag-and-drop `ubuntu-24.04-demo.iso.zst` (or `win11-demo.iso.zst`), instant format/boot badge, toggle Power Options drawer showing Windows 11 TPM/SecureBoot/RAM + `BypassNRO` toggles and live `autounattend.xml` preview, plus Linux persistence slider.
- **00:09–00:17 (3-Drive Concurrent Fan-Out + Fault Isolation)**: Click `Flash 3 Drives` → live 120fps throughput sparkline, `0 B temp disk used` badge, Drive 2 injects a simulated unplug fault (`Isolated Fault — Drives 1 & 3 unaffected`), Drives 1 & 3 finish `F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE` and transition into cyan `Verifying SHA-256` → emerald `Verified`.
- **00:17–00:22 (Built-in `rmcp` MCP Server Guardrail)**: Quick split-pane terminal showing `rustyflash-mcp` `plan_flash` issuing a `confirm_token` and `flash_physical_drive` refusing an unguarded system drive.
- **00:22–00:25 (End Card)**: Crisp binary size & metric overlay (exact numbers from `docs/BENCHMARKS.md`), `MIT OR Apache-2.0`, GitHub repo URL.

---

## 4. Demo Seeding & FFmpeg Encoding Scripts

### 4.1 `scripts/seed_demo_workspace.sh` (`chmod +x`)
- Creates a clean, disposable demo directory (e.g., `/tmp/rustyflash-demo/`) containing:
  - Synthetic `.zst` and `.iso` demo images with realistic filenames (`linux-live-demo.iso.zst`, `win11-setup-demo.iso`) and matching `.sha256` checksum files.
  - Pre-allocated virtual target files (`usb_slot_1.img`, `usb_slot_2.img`, `usb_slot_3.img`).
- Prints the exact command to launch `rustyflash-app --virtual-demo` pointing at `/tmp/rustyflash-demo/` so the operator can record a 100% repeatable 25-second capture safely.
- Test-run `scripts/seed_demo_workspace.sh` during Phase 7 and clean up its temp output afterward.

### 4.2 `scripts/encode_demo.sh` (`chmod +x`)
- Usage: `./scripts/encode_demo.sh <input_recording.mov> [output_dir]` (defaults `output_dir` to `assets/demo`).
- Produces **two** publication-ready outputs using `ffmpeg`:
  1. **Crisp H.264 MP4** (`rustyflash_demo.mp4`): `1920x1080` (aspect-preserving scale + pad), `yuv420p`, `-crf 20`, `-preset slow`, `-movflags +faststart`, 60fps/30fps clean playback for X/Twitter and GitHub PRs.
  2. **Two-Pass Palette-Optimized GIF** (`rustyflash_demo.gif`): Uses `palettegen=stats_mode=diff` + `paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle`, enforces **strict `< 9.5 MB` (9,961,472 bytes)** GitHub README ceiling by automatically stepping down width/fps (`1200px @ 15fps` → `960px @ 12fps` → `800px @ 10fps`) if the first pass exceeds 9.5 MB, and prints final file sizes.
- Verify script syntax with `bash -n scripts/encode_demo.sh` (and run a synthetic 2-second `ffmpeg -f lavfi -i testsrc2` smoke test in `/tmp` if `ffmpeg` is installed, cleaning up afterward).

---

## 5. Launch Templates (`docs/LAUNCH_TEMPLATES.md`)

Write ready-to-post, high-signal, non-hype launch copy grounded strictly in verified benchmarks and engineering details:
1. **Show HN** (`Show HN: RustyFlash – Native Rust + GPUI OS image flasher with macOS raw USB safety and MCP`): Title + concise technical first comment covering the macOS `F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE` trap, zero-temp streaming fan-out, clean-room `autounattend.xml`, and `rmcp` safety gates.
2. **Reddit** (tailored drafts for `r/rust`, `r/macapps`, and `r/homelab` emphasizing `#![forbid(unsafe_code)]`, GPUI 120fps UX, and multi-drive fan-out).
3. **X / Twitter Thread** (4–5 tight posts: hook + 25s MP4 embed, architecture/macOS raw USB deep dive, multi-drive fault isolation + `autounattend.xml`, MCP guardrails + GitHub link).

---

## 6. Final Verification Gates & Project Completion

Run every final gate and confirm exit code `0`:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
./scripts/test_qemu_boot.sh
./scripts/cleanroom_audit.sh
bash -n scripts/seed_demo_workspace.sh
bash -n scripts/encode_demo.sh
```

Update `PROGRESS_LOG.md`:
- Mark Phase 7 `[x]` and set `Current Phase` to `Phase 7 Complete — Ready for Human Review & Launch`.
- Record all final gate outputs, binary sizes, and the exact 2-step operator instructions to record and encode the 25-second demo video.
