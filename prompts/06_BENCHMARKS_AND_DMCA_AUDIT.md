# Phase 6 — Benchmarks, Hardening & DMCA Clean-Room Audit

> **Prerequisites**: Phase 5 complete (all 6 crates implemented and passing tests). Read `GEMINI.md`, `PROGRESS_LOG.md`, `docs/PARITY.md`, and `docs/GAPS.md` before executing.
> **Goal**: Build reproducible performance benchmarks (`scripts/bench.sh` → `docs/BENCHMARKS.md`), automate the clean-room DMCA & security audit (`scripts/cleanroom_audit.sh` + `cargo-deny`), optimize stripped release binaries toward the ~6 MB target, verify zero telemetry, and close or document every gap in `docs/GAPS.md`.

---

## 1. Reproducible Benchmark Suite (`scripts/bench.sh` & `docs/BENCHMARKS.md`)

Create `scripts/bench.sh` (`chmod +x`) that runs strictly against temporary `FileBlockDevice` targets (never host physical disks) and records real, reproducible measurements into `docs/BENCHMARKS.md`:

1. **Streaming Decompression & Flash Throughput (MB/s)**:
   - Generate a deterministic 64 MiB (or configurable `BENCH_SIZE_MB`) synthetic image in a temp directory and compress it into `.gz`, `.xz`, `.zst`, `.bz2`, and `.zip`.
   - Measure wall-clock time, throughput (MB/s), and peak RSS (`/usr/bin/time -l` on macOS or `/usr/bin/time -v` on Linux) for:
     - Raw `.img` flash + SHA-256 read-back verification
     - `.zst` streaming flash + verification
     - `.gz` streaming flash + verification
     - `.xz` streaming flash + verification
     - `.bz2` streaming flash + verification
     - `.zip` streaming flash + verification
   - Assert **0 bytes** written to `$TMPDIR` staging files during compressed streaming flashes.
2. **Multi-Drive Fan-Out Scaling**:
   - Measure 1, 2, 3, and 4 concurrent virtual `FileBlockDevice` targets flashing from a single `.zst` stream.
   - Verify peak RSS stays bounded (flat memory ceiling, e.g., < 64 MB) across 1→4 drives.
3. **Binary Size & Startup Latency**:
   - Build `--release` for `rustyflash-cli`, `rustyflash-mcp`, and `rustyflash-app`.
   - Measure exact stripped binary sizes (`ls -lh` / `stat`) and compare against the ~6 MB target. If any binary exceeds target, investigate with `cargo bloat` or symbol inspection (optional) and apply safe release-profile optimizations (`lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `opt-level = "z"`, feature-trimming unused crate defaults) while keeping throughput strong.
   - Measure cold-start CLI latency (`rustyflash-cli --version` and `rustyflash-cli inspect`).
4. **Write `docs/BENCHMARKS.md`**:
   - Include exact host hardware/OS specs (`uname -m`, macOS/Linux version, CPU cores, Rust compiler version), exact benchmark date, reproducible command (`./scripts/bench.sh`), and clean Markdown tables of measured results. Never fabricate or extrapolate numbers.

---

## 2. Automated Clean-Room DMCA & Security Audit (`scripts/cleanroom_audit.sh`)

Create `scripts/cleanroom_audit.sh` (`chmod +x`) that exits non-zero on any violation and verifies all 7 compliance invariants:

1. **Zero Trademark / Vendor Code Contamination**:
   - Scan `crates/`, `assets/`, `tests/`, and `scripts/` (case-insensitive) for forbidden third-party brand/product strings (`balena`, `etcher`, `rufus`, `win32diskimager`) and fail if any match is found.
   - Verify no GPL/LGPL/AGPL license headers (`GNU General Public License`, `LGPL`, `AGPL`) exist anywhere in the repository.
2. **Dependency License Firewall (`cargo-deny`)**:
   - Run `cargo deny check licenses bans advisories sources` and require exit code `0`.
3. **Unsafe Code Policy Enforcement**:
   - Assert `#![forbid(unsafe_code)]` is present in `crates/rustyflash-core/src/lib.rs`, `crates/rustyflash-format/src/lib.rs`, `crates/rustyflash-cli/src/main.rs`, and `crates/rustyflash-mcp/src/main.rs`.
   - Assert `#[deny(unsafe_op_in_unsafe_fn)]` is active in `crates/rustyflash-hal/src/lib.rs`.
   - Scan all `unsafe` blocks in `crates/rustyflash-hal/` and verify every single `unsafe` block is preceded by a `// SAFETY:` comment.
4. **Zero-Telemetry Static Check**:
   - Verify no HTTP client / analytics / telemetry crates (`reqwest`, `ureq`, `sentry`, `opentelemetry`, `posthog`, `amplitude`, `mixpanel`) exist in `Cargo.lock`.
5. **macOS Raw USB Boot Contract Static Check**:
   - Verify `crates/rustyflash-hal/` contains references to `F_NOCACHE`, `F_FULLFSYNC`, `DKIOCSYNCHRONIZECACHE`, and `/dev/rdisk` in the macOS backend.
6. **Binary Blob & Copyrighted ISO Guard**:
   - Fail if any tracked file in `git ls-files` ends in `.iso`, `.img`, `.dmg`, `.exe`, `.dll`, `.dylib`, `.so`, or exceeds 512 KiB (excluding explicitly allowlisted demo media in Phase 7 if ever tracked).
7. **License Files Present**:
   - Verify `LICENSE-MIT` and `LICENSE-APACHE` exist at the repo root and every crate `Cargo.toml` inherits `license.workspace = true`.

---

## 3. Hardening & Gap Resolution

1. Review every open item in `docs/GAPS.md`:
   - Fix all actionable bugs, edge cases, error messages, or missing unit tests directly in code.
   - For genuine external/platform constraints (e.g., testing Windows `DeviceIoControl` on a physical Windows host), document exact verification status and CI coverage cleanly in `docs/GAPS.md`.
2. Re-run `scripts/test_qemu_boot.sh` after any release-profile or core optimizations to confirm bootability remains 100% green.

---

## 4. Verification Gates & Handoff

Run all gates and confirm exit code `0`:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
./scripts/test_qemu_boot.sh
./scripts/cleanroom_audit.sh
./scripts/bench.sh
```

Update:
1. `docs/PARITY.md`: Finalize feature verification table.
2. `docs/GAPS.md`: Mark resolved gaps `[x]` and confirm zero critical/blocker gaps remain.
3. `docs/BENCHMARKS.md`: Populated with fresh verified benchmark numbers.
4. `PROGRESS_LOG.md`: Mark Phase 6 `[x]`, record audit/benchmark summaries and binary sizes, and hand off to Phase 7 (`prompts/07_LAUNCH_AND_DEMO_VIDEO.md`).
