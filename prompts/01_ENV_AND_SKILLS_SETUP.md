# Phase 1 — Environment, Toolchain & Agent Skills Setup

> **Prerequisites**: Phase 0 complete. Read `GEMINI.md` and `PROGRESS_LOG.md` before executing.
> **Goal**: Verify the local Rust & native media toolchain, install the clean-room & GPUI agent skills stack, initialize the 6-crate Cargo workspace (`edition = "2024"`, `resolver = "2"`), configure `cargo-deny` (`deny.toml`) for strict `MIT OR Apache-2.0` hygiene, and pass all baseline verification gates.

---

## 1. Host Toolchain Verification

Run non-destructive checks and record exact versions in `PROGRESS_LOG.md`:

1. **Rust Toolchain** (requires Rust 1.85+ for `edition = "2024"`):
   - `rustc --version`
   - `cargo --version`
   - `rustfmt --version`
   - `cargo clippy --version`
2. **License & Security Auditing**:
   - `cargo deny --version` (if missing, install with `cargo install --locked cargo-deny`)
3. **Virtual Boot & Demo Video Tooling** (record availability; install via Homebrew if missing on macOS or flag in `PROGRESS_LOG.md`):
   - `qemu-system-x86_64 --version` or `qemu-system-aarch64 --version` (for Phase 3 `scripts/test_qemu_boot.sh`)
   - `ffmpeg -version` (for Phase 7 `scripts/encode_demo.sh`)
   - `node --version` and `npx --version` (for skills installation)

---

## 2. Install the Phase 1 Agent Skills Stack

Install and verify the following skills into the workspace/agent environment so Phases 2–4 have full domain guidance available:

1. **Clean-Room Reverse Engineering & Binary Analysis**:
   ```bash
   npx skills add smartworldarafath/REA_Skill
   ```
   - Verify or configure **`sai2fast/zword`** (headless decompiler/binary-inspection MCP tool) for Phase 2 behavioral & format layout extraction. Document its exact binary path or MCP configuration in `docs/ENVIRONMENT.md`.
2. **Clean-Room Rust Rewrite Patterns**:
   ```bash
   npx skills add rewrite-rs/skills
   ```
3. **GPUI & Component Kit**:
   ```bash
   npx skills add metruzanca/use_gpui
   ```
   - Confirm access to **`longbridge/gpui-kit`** (or its published crate/git rev compatible with the pinned `zed-industries/gpui` revision) and record the exact compatible commit/version pair in `docs/ENVIRONMENT.md` so Phase 4 has zero dependency drift.
4. **High-Craft UI Design**:
   ```bash
   npx skills add pbakaus/impeccable
   npx skills add nextlevelbuilder/ui-ux-pro-max-skill
   ```

If any skill CLI invocation requires interactive confirmation or network access, run it cleanly or document the exact manual command and status in `docs/ENVIRONMENT.md`.

---

## 3. Initialize the 6-Crate Cargo Workspace

Create the root `Cargo.toml` and all 6 crate skeletons with clean-room licensing and strict lint configuration:

### Root `Cargo.toml` Requirements
- `[workspace]` with `resolver = "2"` and members:
  - `crates/rustyflash-core`
  - `crates/rustyflash-format`
  - `crates/rustyflash-hal`
  - `crates/rustyflash-cli`
  - `crates/rustyflash-mcp`
  - `crates/rustyflash-app`
- `[workspace.package]`:
  - `version = "0.1.0"`
  - `edition = "2024"`
  - `license = "MIT OR Apache-2.0"`
  - `repository = "https://github.com/<owner>/rustyflash"`
  - `rust-version = "1.85"`
- `[workspace.lints.rust]`:
  - `unsafe_op_in_unsafe_fn = "deny"`
  - `missing_debug_implementations = "warn"`
- `[workspace.lints.clippy]`:
  - `all = { level = "warn", priority = -1 }`
  - `pedantic = { level = "warn", priority = -1 }`
  - `unwrap_used = "deny"`
  - `expect_used = "warn"`
- `[profile.release]` tuned for the **~6 MB stripped binary target**:
  - `opt-level = "z"` (or `"s"` if throughput benchmarks in Phase 6 favor `"s"`)
  - `lto = "fat"`
  - `codegen-units = 1`
  - `strip = "symbols"`
  - `panic = "abort"`

### Per-Crate Unsafe Policy & Skeletons
1. `crates/rustyflash-core/src/lib.rs`: `#![forbid(unsafe_code)]`, placeholder module exports + 1 smoke unit test.
2. `crates/rustyflash-format/src/lib.rs`: `#![forbid(unsafe_code)]`, placeholder module exports + 1 smoke unit test.
3. `crates/rustyflash-hal/src/lib.rs`: `#[deny(unsafe_op_in_unsafe_fn)]`, `BlockDevice` trait stub + 1 smoke unit test.
4. `crates/rustyflash-cli/src/main.rs`: `#![forbid(unsafe_code)]`, minimal CLI entrypoint printing version/help.
5. `crates/rustyflash-mcp/src/main.rs`: `#![forbid(unsafe_code)]`, minimal MCP binary skeleton.
6. `crates/rustyflash-app/src/main.rs`: `#![forbid(unsafe_code)]` (unless platform interop requires otherwise in Phase 4), minimal app binary skeleton (defer heavy GPUI git-dep compilation or pin verified `gpui` + `gpui-kit` versions cleanly—if GPUI is added now, verify `cargo test --workspace` compiles cleanly).

### Licensing & Repository Hygiene
- Create `LICENSE-MIT` and `LICENSE-APACHE` at the repository root.
- Update `.gitignore` to exclude `/target`, `*.iso`, `*.img`, `*.raw`, `*.dmg`, `*.mov`, `*.mp4` (except explicit demo output paths if tracked), `.env`, and temporary fixture outputs.
- Create `deny.toml` configured for `cargo-deny`:
  - `[licenses]`: allow only permissive SPDX licenses (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `CC0-1.0`, `MPL-2.0` only if strictly required by a transitive dev-dep—prefer zero copyleft). Explicitly deny `GPL-2.0`, `GPL-3.0`, `LGPL-2.1`, `LGPL-3.0`, `AGPL-3.0`.
  - `[bans]`: `multiple-versions = "warn"`, `wildcards = "deny"`.
  - `[advisories]`: `vulnerability = "deny"`, `unmaintained = "warn"`.
  - `[sources]`: `unknown-registry = "deny"`, `unknown-git = "warn"` (allowlist only pinned `zed-industries/zed` or `longbridge/gpui-kit` git repos if needed).

---

## 4. Verification Gates

Run and verify every command exits with code `0`:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

## 5. Exit Criteria & Handoff

1. All 6 crates exist, compile, and pass `fmt`, `clippy`, `test`, and `deny`.
2. `docs/ENVIRONMENT.md` documents installed toolchain versions, skills stack status, and pinned GPUI/gpui-kit compatibility notes.
3. Update `PROGRESS_LOG.md` marking Phase 1 `[x]`, recording exact command outputs, and handing off cleanly to Phase 2 (`prompts/02_CLEAN_ROOM_REA_PLAYBOOK.md`).
