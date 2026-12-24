# RustyFlash Launch Checklist (`docs/LAUNCH_CHECKLIST.md`)

## 1. GitHub Repository Metadata

- **Description**: `Clean-room cross-platform native OS image flasher in Rust + GPUI — zero Electron, zero telemetry, 120fps UI, macOS raw USB boot safety, Win11 Unattend, and built-in rmcp MCP server.`
- **Topics**: `rust`, `gpui`, `usb-flasher`, `iso-flasher`, `mcp`, `rmcp`, `macos`, `linux`, `windows`, `clean-room`, `systems-programming`
- **License**: Dual `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`)

## 2. Pre-Launch Verification

- [x] `cargo fmt --all -- --check` passes
- [x] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [x] `cargo test --workspace` passes (all virtual block device, compression, fault-isolation, corruption, cancellation, GUI view-model, and MCP stdio JSON-RPC tests)
- [x] `./scripts/cleanroom_audit.sh` exits `0` (zero forbidden trademarks, zero GPL/AGPL deps, `#![forbid(unsafe_code)]` enforced)
- [x] `./scripts/bench.sh` recorded real hardware benchmarks in `docs/BENCHMARKS.md`
- [ ] Record 25s demo video via `scripts/seed_demo_workspace.sh` + `scripts/encode_demo.sh` and embed GIF in `README.md`
- [ ] Smoke-test on one disposable physical USB stick (`rustyflash flash --image <iso> --target /dev/diskN --yes`)

## 3. Launch Posts

### Show HN
- **Title**: `Show HN: RustyFlash – Clean-room OS image flasher in Rust + GPUI (zero Electron, built-in MCP)`
- **Body**: Share stripped binary sizes, cold-start numbers from `docs/BENCHMARKS.md`, the macOS 5-step raw USB boot contract (`diskutil unmountDisk`, `/dev/rdiskN`, `F_NOCACHE`, `F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE`, cold read-back SHA-256), and how zero-copy `Arc<[u8]>` multi-drive fan-out isolates mid-flash disconnects.

### r/rust & r/homelab
- Highlight `#![forbid(unsafe_code)]` across 5 of 6 crates, pure-Rust streaming decoders (`.gz`, `.xz`, `.zst`, `.bz2`, `.zip`), `FileBlockDevice` fault-injection tests, and the guarded `rmcp` MCP server (`dry_run: true` by default + 120s `plan_flash` token + `RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1`).

### X / Social Thread (3 Posts)
1. **Hook + 25s GIF**: Why does flashing a 4 GB Linux ISO require a 300 MB Chromium browser? Built RustyFlash in Rust + GPUI: sub-50ms startup, 120fps sparkline telemetry, zero telemetry, MIT/Apache-2.0.
2. **Engineering Deep-Dive**: macOS raw USB boot reliability (`F_NOCACHE` + `F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE` + cold SHA-256 read-back) + zero-copy `Arc<[u8]>` fan-out that survives mid-flash unplugs.
3. **Power User + AI Agent Era**: Clean-room Windows 11 `autounattend.xml` generator, Linux persistence planner, and built-in `rmcp` MCP server with 4-layer physical-write guardrails.
