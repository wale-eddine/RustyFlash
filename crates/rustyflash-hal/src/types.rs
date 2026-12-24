use serde::{Deserialize, Serialize};
use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum HalError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("device not found: {0}")]
    DeviceNotFound(String),
    #[error("permission denied opening {0}: run with elevated privileges")]
    PermissionDenied(String),
    #[error("Authorization cancelled by user")]
    AuthCancelled,
    #[error("macOS blocked raw disk access on {0} (Full Disk Access required)")]
    FullDiskAccessRequired(String),
    #[error("failed to unmount {device}: {reason}")]
    UnmountFailed { device: String, reason: String },
    #[error("media cache flush failed on {device}: {reason}")]
    FlushFailed { device: String, reason: String },
    #[error("device {device} disconnected or injected fault: {reason}")]
    DeviceDisconnected { device: String, reason: String },
    #[error("device {0} is read-only")]
    ReadOnly(String),
    #[error("operation unsupported on this platform: {0}")]
    Unsupported(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BusType {
    Usb,
    SdCard,
    Thunderbolt,
    Virtual,
    Nvme,
    Sata,
    AppleFabric,
    Pcie,
    Unknown,
}

impl BusType {
    pub fn is_internal_non_removable_bus(self) -> bool {
        matches!(
            self,
            Self::Nvme | Self::Sata | Self::AppleFabric | Self::Pcie
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveInfo {
    pub id: String,
    pub raw_path: String,
    pub display_name: String,
    pub size_bytes: u64,
    pub logical_block_size: u32,
    pub physical_block_size: u32,
    pub bus_type: BusType,
    pub is_removable: bool,
    pub is_system_disk: bool,
    pub is_apfs_synthesized: bool,
    pub is_read_only: bool,
    pub mount_points: Vec<String>,
    pub partition_count: u32,
}

/// Writable handle to an unmounted raw block device (or virtual file-backed device).
pub trait BlockDeviceWriter: Send {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), HalError>;
    /// Perform full controller + media barrier flush (`F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE` on macOS).
    fn sync_and_flush(&mut self) -> Result<(), HalError>;
    /// Optional single-handle transition into an uncached reader (used on macOS `/dev/rdiskN`
    /// to keep the Touch ID authorized `O_RDWR` handle open across write and cold SHA-256 verify).
    fn into_uncached_reader(
        self: Box<Self>,
    ) -> Result<Option<Box<dyn BlockDeviceReader>>, HalError> {
        Ok(None)
    }
}

/// Read-only uncached handle for cold SHA-256 read-back verification.
pub trait BlockDeviceReader: Send {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, HalError>;
}

/// Abstraction over a target block device (physical OS disk or virtual `FileBlockDevice`).
pub trait BlockDevice: Send + Sync {
    fn info(&self) -> DriveInfo;
    fn unmount_all(&self) -> Result<(), HalError>;
    fn open_writer(&self) -> Result<Box<dyn BlockDeviceWriter>, HalError>;
    fn open_uncached_reader(&self) -> Result<Box<dyn BlockDeviceReader>, HalError>;
    fn eject(&self) -> Result<(), HalError>;
}

/// Enumerates block devices on the host OS or in a virtual test harness.
pub trait DriveEnumerator: Send + Sync {
    fn enumerate(&self) -> Result<Vec<DriveInfo>, HalError>;
}
