# RustyFlash MCP Server Setup (`docs/MCP_SETUP.md`)

RustyFlash ships a built-in, zero-telemetry Model Context Protocol (MCP) server powered by the official Rust `rmcp` SDK over stdio JSON-RPC. It works 100% headlessly when the desktop UI is closed, and synchronizes active job telemetry with `rustyflash-app` via a local IPC bridge when the UI is open.

## Entrypoints

- Standalone binary: `rustyflash-mcp`
- CLI subcommand: `rustyflash mcp`

## Client Configuration (Claude Desktop / Cursor / Zed / Gemini CLI)

Add the following entry to your MCP client configuration:

```json
{
  "mcpServers": {
    "rustyflash": {
      "command": "/path/to/target/release/rustyflash-mcp",
      "args": [],
      "env": {
        "RUST_LOG": "warn"
      }
    }
  }
}
```

## Available Tools (7)

1. `list_drives` — Enumerate host drives with hard-block / soft-warning safety classification.
2. `inspect_image` — Peek MBR, GPT, ISO-9660, El Torito, and compression format of `.iso`, `.img`, `.raw`, `.gz`, `.xz`, `.zst`, `.bz2`, `.zip`.
3. `verify_checksum` — Compute SHA-256 and match against an expected hash or `SHA256SUMS`.
4. `generate_unattend_preview` — Generate an XML-escaped Windows 11 `autounattend.xml` preview.
5. `plan_flash` — Evaluate safety rules and issue a single-use 120-second `confirm_token` for eligible drives.
6. `flash_virtual_image` — Safely flash an image to a file-backed `FileBlockDevice` with cold read-back SHA-256 verification.
7. `flash_physical_drive` — Strictly guarded physical drive flasher (defaults to `dry_run: true`).

## Live Resources (3)

- `rustyflash://drives` — Live JSON list of host & virtual drives.
- `rustyflash://parity` — Current `docs/PARITY.md` capability matrix.
- `rustyflash://active-job` — Active or most recent flash job telemetry from the IPC bridge.

## Physical Write Safety Guardrails

`flash_physical_drive` enforces four independent layers of protection:
1. Defaults to `dry_run: true` (never writes unless `dry_run: false` is explicitly passed).
2. Unconditionally rejects any hard-blocked drive (`SystemDrive`, `ApfsSynthesized`, `InternalBus`, `ReadOnly`, `InsufficientCapacity`, `MountedSourceImage`).
3. Requires a single-use, 120-second TTL `confirm_token` from `plan_flash` bound to `(image_sha256, drive_id, drive_size_bytes)`.
4. Refuses physical writes unless `RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1` is explicitly exported in the MCP server's environment.
