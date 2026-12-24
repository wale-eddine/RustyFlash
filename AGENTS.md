# RustyFlash — Cross-Agent Entrypoint (`AGENTS.md`)

This repository is governed by an autonomous 7-phase clean-room build playbook. Regardless of which coding agent or IDE session opens this workspace (Gemini Neon, Claude Code, Codex, Zed, or Cursor), follow these exact rules:

1. **Read the Root Directive First**: Read [`GEMINI.md`](./GEMINI.md) in full before taking any action. It is the single source of truth for:
   - Product mission and performance targets (~6 MB native Rust + GPUI binary, zero telemetry, 120fps)
   - Clean-room DMCA firewall (`MIT OR Apache-2.0`, zero vendor code/assets/trademarks, zero GPL)
   - 6-crate Cargo workspace (`edition = "2024"`, `resolver = "2"`) and `unsafe` code boundaries
   - Critical macOS raw USB boot contract (`DiskArbitration` unmount → `/dev/rdiskN` + `F_NOCACHE` → 4 MiB aligned writes → `F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE` → cold read-back SHA-256)
   - Hardware safety invariants (`FileBlockDevice` + QEMU in all tests; never write host physical disks)
   - `rmcp` MCP server 7-tool contract and physical-write guardrails
   - Mandatory verification gates (`cargo fmt`, `cargo clippy -D warnings`, `cargo test`)

2. **Check Live Progress**: Read [`PROGRESS_LOG.md`](./PROGRESS_LOG.md) to determine the current phase, completed milestones, active blockers, and handoff notes from the previous session.

3. **Execute Only the Active Phase Playbook**: Open the corresponding file in `prompts/`:
   - Phase 1: [`prompts/01_ENV_AND_SKILLS_SETUP.md`](./prompts/01_ENV_AND_SKILLS_SETUP.md)
   - Phase 2: [`prompts/02_CLEAN_ROOM_REA_PLAYBOOK.md`](./prompts/02_CLEAN_ROOM_REA_PLAYBOOK.md)
   - Phase 3: [`prompts/03_RUST_CORE_AND_PARITY.md`](./prompts/03_RUST_CORE_AND_PARITY.md)
   - Phase 4: [`prompts/04_GPUI_APP_AND_DESIGN.md`](./prompts/04_GPUI_APP_AND_DESIGN.md)
   - Phase 5: [`prompts/05_MCP_SERVER_AND_HEADLESS.md`](./prompts/05_MCP_SERVER_AND_HEADLESS.md)
   - Phase 6: [`prompts/06_BENCHMARKS_AND_DMCA_AUDIT.md`](./prompts/06_BENCHMARKS_AND_DMCA_AUDIT.md)
   - Phase 7: [`prompts/07_LAUNCH_AND_DEMO_VIDEO.md`](./prompts/07_LAUNCH_AND_DEMO_VIDEO.md)

4. **Update State Before Exiting**: Before ending any session, pass every verification gate for the active phase and update [`PROGRESS_LOG.md`](./PROGRESS_LOG.md) with verified command outputs and next-session handoff notes.
