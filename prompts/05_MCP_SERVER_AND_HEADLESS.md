# Phase 5 — Built-in `rmcp` MCP Server & Optional Local IPC GUI Bridge

> **Prerequisites**: Phase 4 complete (`rustyflash-app` builds and passes tests). Read `GEMINI.md`, `PROGRESS_LOG.md`, and `docs/specs/06_MCP_AND_IPC_PROTOCOL.md` before executing.
> **Goal**: Implement `rustyflash-mcp` using the official Rust `rmcp` SDK (`#![forbid(unsafe_code)]`) exposing 7 strictly typed tools with multi-layer physical-write safety guardrails, add an optional local IPC bridge to `rustyflash-app`, and verify every tool and every safety-denial path via automated integration tests on `FileBlockDevice`.

---

## 1. Crate Architecture & Constraints (`crates/rustyflash-mcp`)

- Enforce `#![forbid(unsafe_code)]` at the crate root.
- Transport: Standard **MCP stdio** (`rmcp` server over stdin/stdout) with all diagnostic logging routed exclusively to `stderr` (never pollute `stdout` JSON-RPC framing).
- Schema generation: Use `schemars::JsonSchema` + `serde` so every tool input/output has an exact, machine-validated JSON Schema advertised to MCP clients (Gemini, Claude Desktop, Zed, Cursor).
- Zero network telemetry; all operations are strictly local.

---

## 2. Seven Typed MCP Tools (Exact Contract)

Implement all 7 tools backed by `rustyflash-core`, `rustyflash-format`, and `rustyflash-hal`:

| # | Tool Name | Mode | Behavior & Key Parameters |
| :---: | :--- | :---: | :--- |
| 1 | `list_drives` | Read-only | Enumerates drives (or virtual sandbox drives when `--virtual-demo` is active) with `device_id`, `raw_path`, `bus_type`, `capacity_bytes`, `sector_size`, `safety_status`, and exact `block_reasons`. |
| 2 | `inspect_image` | Read-only | Inspects a local image path: magic-byte compression format (`.raw`/`.iso`/`.gz`/`.xz`/`.zst`/`.bz2`/`.zip`), partition table (`MBR`/`GPT`/`Hybrid`), ISO-9660 volume label, El Torito boot flag, and size metadata. |
| 3 | `verify_checksum` | Read-only | Streams the image (raw or decompressed depending on `stream_mode`) and verifies against an expected hex digest (`sha256`, `sha512`, or `blake3`), returning `matched: bool`, `actual_digest`, and `bytes_hashed`. |
| 4 | `generate_unattend_preview` | Read-only | Accepts `UnattendConfig` flags (TPM, Secure Boot, RAM, CPU, Storage, `BypassNRO`, privacy skip, optional `local_username`) and returns the validated, XML-escaped `autounattend.xml` string plus a summary of applied registry keys. |
| 5 | `plan_flash` | Read-only | Validates `image_path`, optional `expected_checksum`, `target_device_ids`, optional `UnattendConfig` / `PersistenceConfig`. Re-runs `DriveSafetyClassifier` on every target. If all targets are `Eligible`, issues a short-lived, single-use `confirm_token` (TTL = 120 seconds) bound via SHA-256 to `(image_path, image_size_or_digest, sorted_target_ids, target_capacities, nonce)` and returns the full `FlashPlan` + `confirm_token` + `expires_at_unix`. |
| 6 | `flash_virtual_image` | Virtual Write | Flashes an image to one or more virtual `FileBlockDevice` output paths (inside an allowed temp/workspace directory; rejects `/dev/*` and `\\.\PhysicalDrive*` paths unconditionally), performs full 4 MiB aligned write + flush + cold SHA-256 read-back verification, and returns per-drive `FlashSummary`. |
| 7 | `flash_physical_drive` | Guarded Physical Write | Executes a physical flash ONLY when **all 5 safety layers** pass simultaneously (see Section 3 below). |

---

## 3. Five-Layer Safety Gate on `flash_physical_drive`

`flash_physical_drive` MUST enforce every single layer in order before opening any raw device descriptor, returning a structured, actionable refusal error on any violation:

1. **Default `dry_run: true`**: The `dry_run` parameter MUST default to `true`. When `dry_run` is omitted or `true`, perform all validations and return the exact execution preview without opening any drive for writing.
2. **Explicit Environment Opt-In**: When `dry_run: false`, refuse execution unless `std::env::var("RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE") == Ok("1")`.
3. **Short-Lived Single-Use `confirm_token`**: Require a valid `confirm_token` issued by `plan_flash` in the same session:
   - Must not be expired (`now <= expires_at`, max TTL 120s).
   - Must match the exact `image_path`, `target_device_ids`, and target capacities from `plan_flash`.
   - Consumed immediately on use (single-use; replay attempts are rejected).
4. **Live Re-Classification Hard Blocks**: Re-enumerate drives at execution time and reject ANY target matching `SystemDrive`, `InternalBus`, `ApfsSynthesized`, `ReadOnly`, `InsufficientCapacity`, or `MountedSourceImage`.
5. **macOS Raw USB Boot Contract & Read-Back Verification**: On macOS, delegate directly to `rustyflash-hal` so all 5 steps (`DiskArbitration` unmount → `/dev/rdiskN` + `F_NOCACHE` → 4 MiB aligned writes → `F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE` → cold read-only `F_NOCACHE` SHA-256 verify) are guaranteed.

---

## 4. Optional Local IPC Bridge to `rustyflash-app`

Implement a lightweight, local-only IPC bridge (Unix domain socket at `$TMPDIR/rustyflash-ipc.sock` with `0600` owner-only permissions on macOS/Linux; local named pipe on Windows):
- **Protocol**: Newline-delimited JSON-RPC messages (`GetLiveStatus`, `StagePlanInGui`, `Ping`).
- **Behavior**:
  - If `rustyflash-app` is running with IPC enabled (`--ipc`), `rustyflash-mcp` can query live flash progress or push a `plan_flash` preview into the GPUI app for human visual confirmation.
  - If `rustyflash-app` is not running, `rustyflash-mcp` operates 100% headlessly with zero errors.
  - Never bind to TCP/network interfaces (`0.0.0.0` or public ports).

---

## 5. Automated Integration Tests (Zero Physical Hardware Touched)

Write comprehensive integration tests in `crates/rustyflash-mcp/tests/` covering:
1. MCP `initialize` + `tools/list` verifying all 7 tool names and valid JSON Schemas.
2. `list_drives`, `inspect_image`, `verify_checksum` (match + mismatch), and `generate_unattend_preview` (with XML escaping test).
3. `flash_virtual_image` flashing a `.zst`-compressed synthetic image to 2 virtual `FileBlockDevice` paths concurrently, asserting matching SHA-256 read-back verification and rejecting any `/dev/*` path argument.
4. `flash_physical_drive` **exhaustive denial matrix**:
   - Denies when `dry_run` is omitted (returns dry-run preview without writing).
   - Denies when `RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE` is unset or not `"1"`.
   - Denies when `confirm_token` is missing, forged, expired, or replayed.
   - Denies when target parameters differ from the `plan_flash` token binding.
   - Denies when target drive is classified as `SystemDrive`, `InternalBus`, `ApfsSynthesized`, `ReadOnly`, or `InsufficientCapacity`.
5. Local IPC bridge roundtrip test using a temporary Unix socket path in `tempdir()`.

---

## 6. Verification Gates & Handoff

Run all gates and confirm exit code `0`:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

Update:
1. `docs/PARITY.md`: Mark all 7 MCP tools, safety gates, and IPC bridge `[x]`.
2. `docs/GAPS.md`: Note any MCP client configuration quirks discovered.
3. `PROGRESS_LOG.md`: Mark Phase 5 `[x]`, record MCP test pass counts, and hand off to Phase 6 (`prompts/06_BENCHMARKS_AND_DMCA_AUDIT.md`).
