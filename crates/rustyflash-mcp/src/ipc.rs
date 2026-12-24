use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Snapshot of the active or most recent flash job shared between the headless
/// MCP server and the GPUI desktop app via a lightweight local IPC state file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActiveJobSnapshot {
    pub active: bool,
    pub source_path: Option<String>,
    pub targets: Vec<String>,
    pub stage: String,
    pub bytes_written: u64,
    pub bytes_verified: u64,
    pub last_sha256: Option<String>,
    pub last_error: Option<String>,
}

/// Deterministic local IPC path in the user's temporary runtime directory.
pub fn ipc_state_path() -> PathBuf {
    std::env::temp_dir().join("rustyflash-ipc-state.json")
}

/// Publish the current job snapshot so the GPUI desktop app (if open) or MCP
/// clients can observe live job state. Fails silently if unreachable.
pub fn publish_snapshot(snapshot: &ActiveJobSnapshot) {
    let path = ipc_state_path();
    if let Ok(json) = serde_json::to_vec_pretty(snapshot) {
        let _ = std::fs::write(path, json);
    }
}

/// Read the latest shared job snapshot (falls back to idle headless state if
/// no GUI or prior job has published one).
pub fn read_snapshot() -> ActiveJobSnapshot {
    let path = ipc_state_path();
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_else(|| ActiveJobSnapshot {
            stage: "idle".into(),
            ..Default::default()
        })
}
