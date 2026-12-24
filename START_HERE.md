# RustyFlash — Human Operator Guide (`START_HERE.md`)

Welcome to the **RustyFlash** 7-phase autonomous build playbook. Each phase is designed to run in a **fresh Gemini Neon Task chat** connected to this `rustyflash` folder so context stays crisp, deterministic, and auditable.

`GEMINI.md` is auto-loaded in every chat, and `PROGRESS_LOG.md` carries verified state between chats.

---

## Quick-Start: Copy-Paste Prompt Table (Chat 1 → Chat 7)

Open a **new** Gemini Neon Task chat connected to `rustyflash` for each row below, paste the prompt, and wait for the phase verification gates and `PROGRESS_LOG.md` update before starting the next chat.

| Chat | Phase | Playbook File | Copy-Paste Prompt |
| :---: | :--- | :--- | :--- |
| **Chat 1** | Environment, Toolchain & Skills Setup | `prompts/01_ENV_AND_SKILLS_SETUP.md` | `Read GEMINI.md, PROGRESS_LOG.md, and prompts/01_ENV_AND_SKILLS_SETUP.md. Execute Phase 1 completely: verify toolchain, install the required agent skills stack, initialize the 6-crate Cargo workspace (edition 2024, resolver 2) with deny.toml, pass all verification gates, and update PROGRESS_LOG.md.` |
| **Chat 2** | Clean-Room REA & Behavioral Specs | `prompts/02_CLEAN_ROOM_REA_PLAYBOOK.md` | `Read GEMINI.md, PROGRESS_LOG.md, and prompts/02_CLEAN_ROOM_REA_PLAYBOOK.md. Execute Phase 2 completely: enforce the clean-room DMCA firewall, extract behavioral specs, OS disk API contracts, autounattend.xml/persistence layouts, and synthetic golden fixtures into docs/specs/ and tests/fixtures/, initialize docs/PARITY.md and docs/GAPS.md, and update PROGRESS_LOG.md.` |
| **Chat 3** | Rust Core, Format, HAL, CLI & QEMU Parity | `prompts/03_RUST_CORE_AND_PARITY.md` | `Read GEMINI.md, PROGRESS_LOG.md, and prompts/03_RUST_CORE_AND_PARITY.md. Execute Phase 3 completely: implement rustyflash-hal (macOS raw USB boot contract + FileBlockDevice), rustyflash-format (streaming decompressors, Windows 11 autounattend.xml, Linux persistence), rustyflash-core (fan-out pipeline + SHA-256 read-back), rustyflash-cli, and scripts/test_qemu_boot.sh. Pass all gates, update docs/PARITY.md and docs/GAPS.md, and update PROGRESS_LOG.md.` |
| **Chat 4** | GPUI 120fps Desktop App & Design | `prompts/04_GPUI_APP_AND_DESIGN.md` | `Read GEMINI.md, PROGRESS_LOG.md, and prompts/04_GPUI_APP_AND_DESIGN.md. Execute Phase 4 completely: build rustyflash-app using zed-industries/gpui and longbridge/gpui-kit with a precision industrial UI (source picker, safety-guarded multi-drive selector, power-options drawer, live throughput/verification telemetry, mock/virtual mode), pass all gates, and update PROGRESS_LOG.md.` |
| **Chat 5** | Built-in `rmcp` MCP Server & Local IPC Bridge | `prompts/05_MCP_SERVER_AND_HEADLESS.md` | `Read GEMINI.md, PROGRESS_LOG.md, and prompts/05_MCP_SERVER_AND_HEADLESS.md. Execute Phase 5 completely: implement rustyflash-mcp with all 7 typed tools, dry_run + confirm_token + env-var physical-write guardrails, optional local IPC bridge to rustyflash-app, full virtual-device integration tests, pass all gates, and update PROGRESS_LOG.md.` |
| **Chat 6** | Benchmarks, Hardening & DMCA Clean-Room Audit | `prompts/06_BENCHMARKS_AND_DMCA_AUDIT.md` | `Read GEMINI.md, PROGRESS_LOG.md, and prompts/06_BENCHMARKS_AND_DMCA_AUDIT.md. Execute Phase 6 completely: implement scripts/bench.sh and docs/BENCHMARKS.md, implement and run scripts/cleanroom_audit.sh + cargo-deny, verify release binary size (~6 MB target) and zero-telemetry guarantees, close or document all items in docs/GAPS.md, and update PROGRESS_LOG.md.` |
| **Chat 7** | Launch Pack, CI/CD & 25s Demo Video Pipeline | `prompts/07_LAUNCH_AND_DEMO_VIDEO.md` | `Read GEMINI.md, PROGRESS_LOG.md, and prompts/07_LAUNCH_AND_DEMO_VIDEO.md. Execute Phase 7 completely: write the Trendshift-ready README.md, cross-platform GitHub Actions CI + release workflows, docs/DEMO_VIDEO_SCRIPT.md (25s storyboard), scripts/seed_demo_workspace.sh, scripts/encode_demo.sh (H.264 MP4 + two-pass <9.5 MB GIF), and Show HN / Reddit / X launch templates. Pass all final gates and update PROGRESS_LOG.md.` |

---

## Human Safety Checkpoints

Even though the playbook is autonomous, pause and verify at these **4 human checkpoints**:

1. **After Chat 1 (Skills & License Fence)**:
   - Confirm `deny.toml` explicitly bans GPL/LGPL/AGPL licenses and allows only `MIT`, `Apache-2.0`, `BSD-*`, `ISC`, `Zlib`, `Unicode-3.0`, and `CC0-1.0`.
   - Confirm `git status` shows the 6-crate workspace compiles cleanly before any feature code is written.
2. **After Chat 2 (Clean-Room Firewall Sign-Off)**:
   - Spot-check `docs/specs/` to verify it contains **only** behavioral contracts, binary/XML format schemas, and synthetic fixtures—zero copied vendor code, zero trademarked names, and zero binary blobs.
3. **After Chat 3 & Chat 5 (Optional Real USB Smoke Test — Human Only)**:
   - Automated tests strictly use `FileBlockDevice` and QEMU. If you want to test on a **disposable physical USB stick**, do so manually yourself after Chat 3 or Chat 5:
     - Inspect drives first: `cargo run --release -p rustyflash-cli -- list`
     - Verify your system disk (`disk0` / `disk3` APFS container on macOS) is marked **BLOCKED**.
     - Only test `flash_physical_drive` via MCP if you explicitly export `RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1` and pass `dry_run: false` with a fresh `plan_flash` token.
4. **After Chat 7 (Pre-Launch Review & Screen Recording)**:
   - Run `scripts/seed_demo_workspace.sh` to populate a clean demo environment, record the 25-second screen capture following `docs/DEMO_VIDEO_SCRIPT.md`, and run `scripts/encode_demo.sh <raw_recording.mov>` to produce the MP4 and `<9.5 MB` GIF.
   - Review `docs/LAUNCH_TEMPLATES.md` and `README.md` before publishing the repository or posting to Show HN / Reddit / X.
