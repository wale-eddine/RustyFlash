#![forbid(unsafe_code)]

//! Built-in `rmcp` MCP server and local IPC bridge for RustyFlash.

pub mod ipc;
pub mod server;
pub mod tokens;

use rmcp::ServiceExt;
pub use server::RustyFlashMcpServer;

/// Start the RustyFlash MCP server over standard input/output (JSON-RPC).
pub async fn run_stdio_server() -> anyhow::Result<()> {
    let server = RustyFlashMcpServer::new();
    let running = server.serve(rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::handler::server::wrapper::Parameters;
    use server::{
        FlashPhysicalDriveParams, FlashVirtualImageParams, GenerateUnattendParams,
        InspectImageParams, ListDrivesParams, VerifyChecksumParams,
    };
    use std::path::PathBuf;

    fn fixture_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/generated")
    }

    #[tokio::test]
    async fn mcp_tools_inspect_verify_unattend_and_virtual_flash() {
        let srv = RustyFlashMcpServer::new();

        // 1. list_drives
        let drives_res = srv
            .list_drives(Parameters(ListDrivesParams {
                include_blocked: true,
            }))
            .await
            .unwrap();
        assert!(!drives_res.is_error.unwrap_or(false));

        // 2. generate_unattend_preview
        let unattend_res = srv
            .generate_unattend_preview(Parameters(GenerateUnattendParams {
                bypass_requirements: true,
                bypass_microsoft_account: true,
                local_username: Some("admin<1>".into()),
                disable_telemetry_privacy: true,
            }))
            .await
            .unwrap();
        let unattend_text = format!("{unattend_res:?}");
        assert!(unattend_text.contains("BypassTPMCheck"));
        assert!(unattend_text.contains("admin&lt;1&gt;"));

        let img = fixture_dir().join("golden_boot.img.zst");
        let sums = fixture_dir().join("SHA256SUMS");
        if !img.exists() {
            return;
        }

        // 3. inspect_image
        let inspect_res = srv
            .inspect_image(Parameters(InspectImageParams {
                image_path: img.display().to_string(),
            }))
            .await
            .unwrap();
        assert!(format!("{inspect_res:?}").contains("RUSTYFLASH_SYNTH_OS"));

        // 4. verify_checksum
        let verify_res = srv
            .verify_checksum(Parameters(VerifyChecksumParams {
                image_path: img.display().to_string(),
                expected_sha256: None,
                sha256sums_path: Some(sums.display().to_string()),
            }))
            .await
            .unwrap();
        assert!(
            format!("{verify_res:?}").contains("\\\"matched\\\": true")
                || format!("{verify_res:?}").contains("\"matched\": true")
        );

        // 5. flash_virtual_image
        let tmp = tempfile::tempdir().unwrap();
        let vtarget = tmp.path().join("mcp_virtual.img");
        let vres = srv
            .flash_virtual_image(Parameters(FlashVirtualImageParams {
                image_path: img.display().to_string(),
                virtual_target_path: vtarget.display().to_string(),
                virtual_size_mib: 8,
                verify_after_write: true,
            }))
            .await
            .unwrap();
        assert!(!vres.is_error.unwrap_or(false));
        assert!(vtarget.exists());

        // 6. Verify IPC snapshot updated
        let snap = ipc::read_snapshot();
        assert_eq!(snap.stage, "completed");
    }

    #[tokio::test]
    async fn mcp_physical_write_guardrails_block_system_disk_and_missing_env() {
        let srv = RustyFlashMcpServer::new();
        let img = fixture_dir().join("golden_boot.img");
        if !img.exists() {
            return;
        }
        // System disk (/dev/disk0 on macOS) MUST be unconditionally rejected
        let res = srv
            .flash_physical_drive(Parameters(FlashPhysicalDriveParams {
                image_path: img.display().to_string(),
                drive_id: "/dev/disk0".into(),
                confirm_token: None,
                dry_run: false,
                verify_after_write: true,
                auto_eject: false,
            }))
            .await
            .unwrap();
        assert!(res.is_error.unwrap_or(false));

        // Token store single-use & mismatch enforcement
        let store = srv.token_store();
        let tok = store.issue("abc123", "/dev/disk9", 32_000_000_000);
        assert!(
            store
                .consume(&tok, "wrong_sha", "/dev/disk9", 32_000_000_000)
                .is_err()
        );
        let tok2 = store.issue("abc123", "/dev/disk9", 32_000_000_000);
        assert!(
            store
                .consume(&tok2, "abc123", "/dev/disk9", 32_000_000_000)
                .is_ok()
        );
        // Replay must fail (single-use)
        assert!(
            store
                .consume(&tok2, "abc123", "/dev/disk9", 32_000_000_000)
                .is_err()
        );
    }
}
