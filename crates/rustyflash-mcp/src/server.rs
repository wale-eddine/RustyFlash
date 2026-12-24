use crate::ipc::{ActiveJobSnapshot, publish_snapshot, read_snapshot};
use crate::tokens::ConfirmTokenStore;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    Annotated, CallToolResult, Content, Implementation, ListResourcesResult, PaginatedRequestParam,
    RawResource, ReadResourceRequestParam, ReadResourceResult, ResourceContents,
    ServerCapabilities, ServerInfo,
};
use rmcp::schemars;
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData as McpError, ServerHandler, tool, tool_handler, tool_router};
use rustyflash_core::{
    CancellationToken, EvaluatedDrive, FlashOptions, SafetyStatus, evaluate_drive_safety,
    flash_image_to_targets,
};
use rustyflash_format::{
    UnattendConfig, compute_file_sha256, generate_autounattend_xml, inspect_image,
    verify_file_checksum,
};
use rustyflash_hal::{BlockDevice, FileBlockDevice, open_physical_device, system_enumerator};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListDrivesParams {
    /// Include hard-blocked system/internal drives in the response.
    #[serde(default = "default_true")]
    pub include_blocked: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct InspectImageParams {
    /// Path to the OS image (.img, .iso, .raw, .gz, .xz, .zst, .bz2, .zip).
    pub image_path: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct VerifyChecksumParams {
    /// Path to the image file to hash.
    pub image_path: String,
    /// Optional expected SHA-256 hex digest.
    pub expected_sha256: Option<String>,
    /// Optional path to a SHA256SUMS manifest file.
    pub sha256sums_path: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GenerateUnattendParams {
    #[serde(default = "default_true")]
    pub bypass_requirements: bool,
    #[serde(default = "default_true")]
    pub bypass_microsoft_account: bool,
    pub local_username: Option<String>,
    #[serde(default = "default_true")]
    pub disable_telemetry_privacy: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanFlashParams {
    /// Path to the source OS image.
    pub image_path: String,
    /// Target drive ID (e.g. /dev/disk4 or virtual path).
    pub drive_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FlashVirtualImageParams {
    /// Source OS image path.
    pub image_path: String,
    /// Destination file path for the virtual block device.
    pub virtual_target_path: String,
    /// Size of the virtual target in MiB (default 16 MiB).
    #[serde(default = "default_virtual_mib")]
    pub virtual_size_mib: u64,
    /// Perform cold read-back SHA-256 verification (default true).
    #[serde(default = "default_true")]
    pub verify_after_write: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FlashPhysicalDriveParams {
    /// Source OS image path.
    pub image_path: String,
    /// Physical drive ID (e.g. /dev/disk4).
    pub drive_id: String,
    /// Single-use confirmation token issued by `plan_flash` (TTL 120s).
    pub confirm_token: Option<String>,
    /// Safety default: true (dry run only). Must explicitly pass false AND set RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1.
    #[serde(default = "default_true")]
    pub dry_run: bool,
    /// Perform cold read-back SHA-256 verification (default true).
    #[serde(default = "default_true")]
    pub verify_after_write: bool,
    /// Eject drive after verified flash.
    #[serde(default)]
    pub auto_eject: bool,
}

fn default_true() -> bool {
    true
}

fn default_virtual_mib() -> u64 {
    16
}

#[derive(Debug, Serialize)]
struct PlanFlashResponse {
    image_path: String,
    image_sha256: String,
    drive_id: String,
    safety: SafetyStatus,
    confirm_token: Option<String>,
    ttl_seconds: u64,
}

#[derive(Clone)]
pub struct RustyFlashMcpServer {
    tool_router: ToolRouter<Self>,
    tokens: Arc<ConfirmTokenStore>,
}

impl Default for RustyFlashMcpServer {
    fn default() -> Self {
        Self::new()
    }
}

impl RustyFlashMcpServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
            tokens: Arc::new(ConfirmTokenStore::new()),
        }
    }

    pub fn token_store(&self) -> Arc<ConfirmTokenStore> {
        Arc::clone(&self.tokens)
    }

    fn json_ok<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
        let text = serde_json::to_string_pretty(value)
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        Ok(CallToolResult::success(vec![Content::text(text)]))
    }

    fn tool_err(msg: impl Into<String>) -> Result<CallToolResult, McpError> {
        Ok(CallToolResult::error(vec![Content::text(msg.into())]))
    }

    pub fn enumerate_evaluated_drives(&self, include_blocked: bool) -> Vec<EvaluatedDrive> {
        let drives = system_enumerator().enumerate().unwrap_or_default();
        drives
            .into_iter()
            .map(|drive| {
                let safety = evaluate_drive_safety(&drive, None, None);
                EvaluatedDrive { drive, safety }
            })
            .filter(|e| include_blocked || e.safety.is_eligible())
            .collect()
    }
}

#[tool_router]
impl RustyFlashMcpServer {
    #[tool(
        description = "List host block devices with hard-block and soft-warning safety classification."
    )]
    pub async fn list_drives(
        &self,
        Parameters(params): Parameters<ListDrivesParams>,
    ) -> Result<CallToolResult, McpError> {
        let drives = self.enumerate_evaluated_drives(params.include_blocked);
        Self::json_ok(&drives)
    }

    #[tool(
        description = "Inspect an OS image (raw, .gz, .xz, .zst, .bz2, .zip) for MBR/GPT/ISO-9660/El Torito metadata."
    )]
    pub async fn inspect_image(
        &self,
        Parameters(params): Parameters<InspectImageParams>,
    ) -> Result<CallToolResult, McpError> {
        match inspect_image(&PathBuf::from(&params.image_path)) {
            Ok(info) => Self::json_ok(&info),
            Err(err) => Self::tool_err(format!("inspect_image failed: {err}")),
        }
    }

    #[tool(
        description = "Compute and verify a file's SHA-256 digest against an expected hash or SHA256SUMS manifest."
    )]
    pub async fn verify_checksum(
        &self,
        Parameters(params): Parameters<VerifyChecksumParams>,
    ) -> Result<CallToolResult, McpError> {
        let sums = params.sha256sums_path.as_deref().map(PathBuf::from);
        match verify_file_checksum(
            &PathBuf::from(&params.image_path),
            params.expected_sha256.as_deref(),
            sums.as_deref(),
        ) {
            Ok(res) => Self::json_ok(&res),
            Err(err) => Self::tool_err(format!("verify_checksum failed: {err}")),
        }
    }

    #[tool(
        description = "Generate a clean-room Windows 11 autounattend.xml preview with XML escaping."
    )]
    pub async fn generate_unattend_preview(
        &self,
        Parameters(params): Parameters<GenerateUnattendParams>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = UnattendConfig {
            bypass_requirements: params.bypass_requirements,
            bypass_microsoft_account: params.bypass_microsoft_account,
            local_username: params.local_username.or_else(|| Some("rusty".to_string())),
            disable_telemetry_privacy: params.disable_telemetry_privacy,
        };
        let xml = generate_autounattend_xml(&cfg);
        Self::json_ok(&serde_json::json!({
            "config": cfg,
            "xml": xml,
        }))
    }

    #[tool(
        description = "Plan a flash job, evaluate hard-block safety rules, and issue a 120s single-use confirm_token for eligible drives."
    )]
    pub async fn plan_flash(
        &self,
        Parameters(params): Parameters<PlanFlashParams>,
    ) -> Result<CallToolResult, McpError> {
        let image_path = PathBuf::from(&params.image_path);
        let inspection = match inspect_image(&image_path) {
            Ok(i) => i,
            Err(err) => return Self::tool_err(format!("failed to inspect image: {err}")),
        };
        let sha256 = match compute_file_sha256(&image_path) {
            Ok(h) => h,
            Err(err) => return Self::tool_err(format!("failed to hash image: {err}")),
        };

        let drives = system_enumerator().enumerate().unwrap_or_default();
        let Some(drive) = drives
            .into_iter()
            .find(|d| d.id == params.drive_id || d.raw_path == params.drive_id)
        else {
            return Self::tool_err(format!("drive not found: {}", params.drive_id));
        };

        let safety = evaluate_drive_safety(
            &drive,
            inspection.known_uncompressed_size,
            Some(&image_path),
        );
        let confirm_token = if safety.is_eligible() {
            Some(self.tokens.issue(&sha256, &drive.id, drive.size_bytes))
        } else {
            None
        };

        Self::json_ok(&PlanFlashResponse {
            image_path: params.image_path,
            image_sha256: sha256,
            drive_id: drive.id,
            safety,
            confirm_token,
            ttl_seconds: 120,
        })
    }

    #[tool(
        description = "Safely flash an OS image to a virtual file-backed block device with cold read-back SHA-256 verification."
    )]
    pub async fn flash_virtual_image(
        &self,
        Parameters(params): Parameters<FlashVirtualImageParams>,
    ) -> Result<CallToolResult, McpError> {
        let image_path = PathBuf::from(&params.image_path);
        let target_path = PathBuf::from(&params.virtual_target_path);
        let size_bytes = params.virtual_size_mib.saturating_mul(1024 * 1024);

        let dev = match FileBlockDevice::create(&target_path, "MCP Virtual Target", size_bytes) {
            Ok(d) => Arc::new(d) as Arc<dyn BlockDevice>,
            Err(err) => return Self::tool_err(format!("failed to create virtual target: {err}")),
        };

        publish_snapshot(&ActiveJobSnapshot {
            active: true,
            source_path: Some(params.image_path.clone()),
            targets: vec![params.virtual_target_path.clone()],
            stage: "flashing".into(),
            ..Default::default()
        });

        let opts = FlashOptions {
            verify_after_write: params.verify_after_write,
            ..Default::default()
        };
        let res = tokio::task::spawn_blocking(move || {
            flash_image_to_targets(
                &image_path,
                vec![dev],
                opts,
                CancellationToken::new(),
                |_| {},
            )
        })
        .await
        .map_err(|e| McpError::internal_error(e.to_string(), None))?;

        match res {
            Ok(report) => {
                publish_snapshot(&ActiveJobSnapshot {
                    active: false,
                    source_path: Some(report.source_path.clone()),
                    targets: vec![params.virtual_target_path],
                    stage: if report.all_succeeded() {
                        "completed".into()
                    } else {
                        "failed".into()
                    },
                    bytes_written: report.uncompressed_bytes,
                    bytes_verified: report
                        .targets
                        .first()
                        .map(|t| t.bytes_verified)
                        .unwrap_or(0),
                    last_sha256: Some(report.source_sha256.clone()),
                    last_error: report.targets.first().and_then(|t| t.error.clone()),
                });
                Self::json_ok(&report)
            }
            Err(err) => {
                publish_snapshot(&ActiveJobSnapshot {
                    active: false,
                    stage: "failed".into(),
                    last_error: Some(err.to_string()),
                    ..Default::default()
                });
                Self::tool_err(format!("flash_virtual_image failed: {err}"))
            }
        }
    }

    #[tool(
        description = "Flash a physical removable drive. Defaults to dry_run=true; live writes require a valid 120s plan_flash confirm_token, eligible non-blocked drive, and RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1."
    )]
    pub async fn flash_physical_drive(
        &self,
        Parameters(params): Parameters<FlashPhysicalDriveParams>,
    ) -> Result<CallToolResult, McpError> {
        let image_path = PathBuf::from(&params.image_path);
        let inspection = match inspect_image(&image_path) {
            Ok(i) => i,
            Err(err) => return Self::tool_err(format!("failed to inspect image: {err}")),
        };
        let sha256 = match compute_file_sha256(&image_path) {
            Ok(h) => h,
            Err(err) => return Self::tool_err(format!("failed to hash image: {err}")),
        };

        let drives = system_enumerator().enumerate().unwrap_or_default();
        let Some(drive) = drives
            .into_iter()
            .find(|d| d.id == params.drive_id || d.raw_path == params.drive_id)
        else {
            return Self::tool_err(format!("physical drive not found: {}", params.drive_id));
        };

        // Always re-verify hard blocks at execution time.
        let safety = evaluate_drive_safety(
            &drive,
            inspection.known_uncompressed_size,
            Some(&image_path),
        );
        if let SafetyStatus::Blocked { reasons } = safety {
            return Self::tool_err(format!(
                "BLOCKED: drive {} cannot be flashed ({reasons:?})",
                drive.id
            ));
        }

        if params.dry_run {
            return Self::json_ok(&serde_json::json!({
                "dry_run": true,
                "drive_id": drive.id,
                "image_sha256": sha256,
                "safety": safety,
                "message": "Dry-run succeeded. To execute, pass dry_run=false, a valid 120s plan_flash confirm_token, and set RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1."
            }));
        }

        if std::env::var("RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE").as_deref() != Ok("1") {
            return Self::tool_err(
                "BLOCKED: physical writes via MCP require RUSTYFLASH_MCP_ALLOW_PHYSICAL_WRITE=1",
            );
        }

        let Some(token) = params.confirm_token.as_deref() else {
            return Self::tool_err(
                "BLOCKED: missing confirm_token; call plan_flash first to obtain a 120s token",
            );
        };
        if let Err(err) = self
            .tokens
            .consume(token, &sha256, &drive.id, drive.size_bytes)
        {
            return Self::tool_err(format!("BLOCKED: {err}"));
        }

        let dev = match open_physical_device(drive) {
            Ok(d) => Arc::from(d),
            Err(err) => return Self::tool_err(format!("failed to open physical device: {err}")),
        };
        let opts = FlashOptions {
            verify_after_write: params.verify_after_write,
            auto_eject: params.auto_eject,
            ..Default::default()
        };
        let res = tokio::task::spawn_blocking(move || {
            flash_image_to_targets(
                &image_path,
                vec![dev],
                opts,
                CancellationToken::new(),
                |_| {},
            )
        })
        .await
        .map_err(|e| McpError::internal_error(e.to_string(), None))?;

        match res {
            Ok(report) => Self::json_ok(&report),
            Err(err) => Self::tool_err(format!("physical flash failed: {err}")),
        }
    }
}

#[tool_handler]
impl ServerHandler for RustyFlashMcpServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            server_info: Implementation {
                name: "rustyflash-mcp".into(),
                title: Some("RustyFlash Native OS Image Flasher MCP Server".into()),
                version: env!("CARGO_PKG_VERSION").into(),
                icons: None,
                website_url: None,
            },
            capabilities: ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
            instructions: Some(
                "RustyFlash MCP server. Use list_drives, inspect_image, verify_checksum, \
                 generate_unattend_preview, plan_flash, flash_virtual_image, and guarded \
                 flash_physical_drive."
                    .into(),
            ),
            ..Default::default()
        }
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParam>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let resources = vec![
            Annotated::new(
                RawResource {
                    uri: "rustyflash://drives".into(),
                    name: "Enumerated Drives".into(),
                    title: Some("Host & Virtual Drives with Safety Classification".into()),
                    description: Some(
                        "Live JSON list of drives and hard-block/soft-warning status.".into(),
                    ),
                    mime_type: Some("application/json".into()),
                    size: None,
                    icons: None,
                },
                None,
            ),
            Annotated::new(
                RawResource {
                    uri: "rustyflash://parity".into(),
                    name: "Feature Parity Matrix".into(),
                    title: Some("RustyFlash PARITY.md".into()),
                    description: Some("Current verified feature parity matrix.".into()),
                    mime_type: Some("text/markdown".into()),
                    size: None,
                    icons: None,
                },
                None,
            ),
            Annotated::new(
                RawResource {
                    uri: "rustyflash://active-job".into(),
                    name: "Active Flash Job".into(),
                    title: Some("Live Flash Job Telemetry".into()),
                    description: Some(
                        "Current or last flash job state synced with the local IPC bridge.".into(),
                    ),
                    mime_type: Some("application/json".into()),
                    size: None,
                    icons: None,
                },
                None,
            ),
        ];
        Ok(ListResourcesResult {
            resources,
            next_cursor: None,
        })
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParam,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResult, McpError> {
        match request.uri.as_str() {
            "rustyflash://drives" => {
                let drives = self.enumerate_evaluated_drives(true);
                let json = serde_json::to_string_pretty(&drives)
                    .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                Ok(ReadResourceResult {
                    contents: vec![ResourceContents::text(json, request.uri)],
                })
            }
            "rustyflash://parity" => {
                let parity_path =
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/PARITY.md");
                let text = std::fs::read_to_string(&parity_path)
                    .unwrap_or_else(|_| "# RustyFlash Parity Matrix\n".into());
                Ok(ReadResourceResult {
                    contents: vec![ResourceContents::text(text, request.uri)],
                })
            }
            "rustyflash://active-job" => {
                let snap = read_snapshot();
                let json = serde_json::to_string_pretty(&snap)
                    .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                Ok(ReadResourceResult {
                    contents: vec![ResourceContents::text(json, request.uri)],
                })
            }
            _ => Err(McpError::resource_not_found(
                format!("unknown resource URI: {}", request.uri),
                None,
            )),
        }
    }
}
