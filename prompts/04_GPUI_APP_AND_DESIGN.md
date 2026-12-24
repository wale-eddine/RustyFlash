# Phase 4 — GPUI 120fps Native Desktop App & Industrial Design

> **Prerequisites**: Phase 3 complete (`rustyflash-core`, `rustyflash-format`, `rustyflash-hal`, `rustyflash-cli` passing all tests and QEMU boot check). Read `GEMINI.md`, `PROGRESS_LOG.md`, and the installed GPUI/design skills (`metruzanca/use_gpui`, `pbakaus/impeccable`, `nextlevelbuilder/ui-ux-pro-max-skill`).
> **Goal**: Build `rustyflash-app` using `zed-industries/gpui` and `longbridge/gpui-kit`—a tactile, zero-chrome, 120fps native OS image flasher with a 3-step precision workflow, multi-drive cards, power-options drawer, live throughput/verification telemetry, and a safe virtual-demo mode.

---

## 1. Visual & UX Architecture (Industrial Hardware-Instrument Aesthetic)

Design `rustyflash-app` like a precision hardware utility—not a bloated web wrapper:

- **Palette & Typography**:
  - Deep obsidian / slate-charcoal surface hierarchy (`#0B0D10` canvas, `#13171D` elevated cards, `#1C222B` subtle borders), crisp high-contrast foreground text (`#F2F5F8`), muted secondary telemetry (`#8B95A5`).
  - Functional semantic accents only: Electric Amber/Orange (`#F97316`) for active flash & primary CTA, Emerald (`#10B981`) for SHA-256 Verified & Eligible drives, Crimson (`#EF4444`) for Hard-Blocked system drives and isolated drive faults, Cyan (`#38BDF8`) for active read-back verification.
  - Monospace tabular numerals (`tabular-nums`) for all byte counts, MB/s throughput, ETA, sector sizes, and SHA-256 digests so numbers never jitter at 120fps.
- **Window & Layout**:
  - Compact, balanced default window (`980 × 640`, resizable with clean minimum bounds `840 × 560`).
  - Top status bar: RustyFlash wordmark + version pill, live mode badge (`HARDWARE` vs. `VIRTUAL SANDBOX`), and a subtle `MCP` indicator pill (ready for Phase 5 IPC status).
  - **3-Column / 3-Step Precision Workflow**:
    1. **Source Image Card**: Drag-and-drop zone + native file picker; immediately displays detected compression badge (`.zst`, `.xz`, `.gz`, `.bz2`, `.zip`, `.iso`), parsed volume label, boot type (Hybrid MBR+GPT / UEFI), compressed vs. uncompressed size, and optional checksum input with instant match/mismatch badge.
    2. **Target Drives Panel (Multi-Select)**:
       - Lists all detected drives with bus badge (`USB 3.2`, `SD`, `VIRTUAL`), capacity, device node (`/dev/rdisk4`), and explicit safety pill.
       - **Hard-Blocked System Drives**: Shown in a collapsible "Protected System Drives" footer (locked, non-selectable, displaying exact `BlockReason` like `SystemDrive` / `ApfsSynthesized` / `InternalBus`) so users immediately trust the safety model.
       - Multi-drive selection checkboxes allowing concurrent fan-out flashing to $N$ eligible targets.
    3. **Flash & Live Telemetry Panel**:
       - Primary CTA (`Flash N Drives` / `Flash & Verify`) disabled until both a valid image and $\ge 1$ eligible drive are selected; requires an explicit confirmation sheet listing exact device paths and capacities before writing to physical drives.
       - During flashing: real-time 120fps canvas sparkline of aggregate MB/s throughput, zero-temp streaming indicator (`0 B temp disk used`), and stacked per-drive progress cards showing individual phase (`Unmounting` → `Flashing` → `Flushing (F_FULLFSYNC)` → `Verifying SHA-256` → `Verified` or isolated `Failed`).
- **Collapsible Power Options Drawer**:
  - **Windows 11 Unattended Setup**: Toggleable switches for TPM 2.0 bypass, Secure Boot bypass, 4 GB RAM bypass, Online Account (`BypassNRO`) bypass, Privacy screens skip, and optional Local Username input + live "Preview `autounattend.xml`" modal.
  - **Linux Live Persistence**: Toggle + size slider (256 MiB to available remaining drive space) + label selector (`persistence` / `casper-rw`).

---

## 2. State Management & Non-Blocking Core Integration

- Keep all blocking I/O and decompression off the GPUI main thread:
  - Spawn `rustyflash-core` flash pipelines on a dedicated background runtime/thread pool.
  - Stream `FlashProgressEvent` updates into GPUI via an async channel (`cx.spawn` + `cx.notify()`), throttled cleanly to display refresh without dropping terminal state transitions.
  - Support graceful cancellation (`AbortHandle` / `AtomicBool`) that stops writing safely and marks interrupted drives clearly.
- **Safe Virtual Demo Mode (`--virtual-demo` or `RUSTYFLASH_VIRTUAL_DEMO=1`)**:
  - Populates realistic synthetic `FileBlockDevice` targets (e.g., 3 virtual 32 GB USB drives + 1 hard-blocked internal APFS system drive) so developers, automated tests, and the Phase 7 demo video can run full end-to-end multi-drive flashing, fault isolation, Windows 11 `autounattend.xml` preview, and SHA-256 verification with **zero risk to host hardware**.
  - Include a toggleable fault-injection flag (`--demo-fault-drive-2`) in virtual demo mode to showcase per-drive fault isolation live.

---

## 3. UI Component & Logic Tests

- Unit-test view-model state transitions (`AppState`) independently of GPU window creation:
  - Selecting/deselecting drives refuses `Blocked` drives.
  - Flash CTA enabled state requires valid image + $\ge 1$ eligible drive + sufficient capacity.
  - Power Options drawer toggles propagate cleanly into `FlashPlan` (`UnattendConfig` and `PersistenceConfig`).
  - Throughput ring buffer for the sparkline handles zero-duration, burst, and stalled intervals without `NaN` or panic.
- Verify `rustyflash-app` launches cleanly on the local machine in `--virtual-demo` mode (or compiles cleanly in headless environments).

---

## 4. Verification Gates & Handoff

Run all workspace gates and confirm zero warnings:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p rustyflash-app
```

Record the release binary size (`ls -lh target/release/rustyflash-app`) in `PROGRESS_LOG.md` to track progress toward the ~6 MB target.

Update:
1. `docs/PARITY.md`: Mark GPUI desktop app items `[x]`.
2. `docs/GAPS.md`: Record any remaining UI polish items or platform-specific GPUI quirks.
3. `PROGRESS_LOG.md`: Mark Phase 4 `[x]`, log build/test results and binary size, and hand off to Phase 5 (`prompts/05_MCP_SERVER_AND_HEADLESS.md`).
