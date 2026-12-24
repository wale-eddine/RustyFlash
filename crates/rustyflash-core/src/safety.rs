use rustyflash_hal::{BusType, DriveInfo};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const LARGE_DRIVE_WARNING_BYTES: u64 = 256 * 1024 * 1024 * 1024; // 256 GiB

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockReason {
    SystemDrive,
    ApfsSynthesized,
    InternalBus,
    ReadOnly,
    InsufficientCapacity { required: u64, available: u64 },
    MountedSourceImage { mount_point: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoftWarning {
    LargeDrive { size_bytes: u64 },
    MultiPartition { count: u32 },
    MountedVolumes { mount_points: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SafetyStatus {
    Eligible { warnings: Vec<SoftWarning> },
    Blocked { reasons: Vec<BlockReason> },
}

impl SafetyStatus {
    pub fn is_eligible(&self) -> bool {
        matches!(self, Self::Eligible { .. })
    }

    pub fn is_blocked(&self) -> bool {
        matches!(self, Self::Blocked { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluatedDrive {
    pub drive: DriveInfo,
    pub safety: SafetyStatus,
}

/// Evaluate a drive against all hard-block and soft-warning rules (Spec 01).
pub fn evaluate_drive_safety(
    drive: &DriveInfo,
    required_bytes: Option<u64>,
    source_image_path: Option<&Path>,
) -> SafetyStatus {
    let mut blocks = Vec::new();

    // 1. System / OS boot disk
    let hosts_os_mount = drive.mount_points.iter().any(|m| {
        m == "/"
            || m == "/System"
            || m.starts_with("/System/Volumes")
            || m == "/boot"
            || m == "/boot/efi"
            || m.eq_ignore_ascii_case("C:\\")
            || m.eq_ignore_ascii_case("C:/")
    });
    if drive.is_system_disk || hosts_os_mount || drive.id == "/dev/disk0" {
        blocks.push(BlockReason::SystemDrive);
    }

    // 2. macOS APFS synthesized container
    if drive.is_apfs_synthesized {
        blocks.push(BlockReason::ApfsSynthesized);
    }

    // 3. Internal non-removable bus (allow Virtual and removable media)
    if drive.bus_type != BusType::Virtual
        && drive.bus_type.is_internal_non_removable_bus()
        && !drive.is_removable
    {
        blocks.push(BlockReason::InternalBus);
    }

    // 4. Read-only media
    if drive.is_read_only {
        blocks.push(BlockReason::ReadOnly);
    }

    // 5. Capacity check
    if drive.size_bytes == 0 {
        blocks.push(BlockReason::InsufficientCapacity {
            required: required_bytes.unwrap_or(1),
            available: 0,
        });
    } else if let Some(req) = required_bytes
        && drive.size_bytes < req
    {
        blocks.push(BlockReason::InsufficientCapacity {
            required: req,
            available: drive.size_bytes,
        });
    }

    // 6. Source image resides on a mounted partition of this drive
    if let Some(src) = source_image_path {
        let canonical = std::fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
        let src_str = canonical.to_string_lossy();
        for mount in &drive.mount_points {
            if !mount.is_empty() && mount != "/" && src_str.starts_with(mount.as_str()) {
                blocks.push(BlockReason::MountedSourceImage {
                    mount_point: mount.clone(),
                });
                break;
            }
        }
    }

    if !blocks.is_empty() {
        return SafetyStatus::Blocked { reasons: blocks };
    }

    let mut warnings = Vec::new();
    if drive.size_bytes >= LARGE_DRIVE_WARNING_BYTES {
        warnings.push(SoftWarning::LargeDrive {
            size_bytes: drive.size_bytes,
        });
    }
    if drive.partition_count > 1 {
        warnings.push(SoftWarning::MultiPartition {
            count: drive.partition_count,
        });
    }
    if !drive.mount_points.is_empty() {
        warnings.push(SoftWarning::MountedVolumes {
            mount_points: drive.mount_points.clone(),
        });
    }

    SafetyStatus::Eligible { warnings }
}
