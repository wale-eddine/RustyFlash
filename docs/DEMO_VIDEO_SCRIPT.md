# RustyFlash — 25-Second Launch Demo Video Storyboard (`docs/DEMO_VIDEO_SCRIPT.md`)

**Format**: 1280x800 (16:10) @ 60fps -> encoded to H.264 MP4 + two-pass `< 9.5 MB` README GIF via `scripts/encode_demo.sh`.

## Beat-by-Beat Timeline (25 Seconds)

| Timestamp | Scene | On-Screen Action | Visual Callout |
| :---: | :--- | :--- | :--- |
| **0:00 – 0:04** | **Instant Cold Launch** | Run `./scripts/seed_demo_workspace.sh`, launch `target/release/rustyflash-app`. Window opens instantaneously (`920x600`, dark hardware-instrument theme). | "Native Rust + GPUI — sub-50ms startup, zero Electron." |
| **0:04 – 0:09** | **Zero-Temp Streaming Source Inspection** | Press `Cmd+O` (or click Card 1) to load `golden_boot.img.zst`. Badges light up immediately: `ZSTD`, `BOOTABLE`, `HybridMbrGpt`, inline SHA-256. | "Zero temp files. Peeks MBR/GPT/ISO-9660 inside .zst/.xz/.gz/.bz2/.zip." |
| **0:09 – 0:14** | **Multi-Target Fan-Out + Safety Lock** | Click `+ Virtual Disk` twice to add 2 targets; hover `Locked System Drives: N (protected)` to show internal OS disk is unselectable. | "Hard-blocks OS/APFS/internal disks. Zero-copy Arc<[u8]> fan-out." |
| **0:14 – 0:20** | **120fps Live Flash & Cold Read-Back Verify** | Press `Cmd+Enter` (or click `FLASH`). Watch real-time throughput sparkline + segmented `Write -> Verify` bar hit `100% VERIFIED`. | "4 MiB aligned I/O + F_FULLFSYNC + cold uncached SHA-256 verify." |
| **0:20 – 0:25** | **Power Drawer + Built-In MCP** | Expand Power Options drawer, click `Preview XML` to flash the clean-room Windows 11 `autounattend.xml` modal, close (`Esc`), end on `VERIFIED` badge + green `MCP` LED. | "Win11 Unattend, Linux persistence & built-in rmcp MCP server." |
