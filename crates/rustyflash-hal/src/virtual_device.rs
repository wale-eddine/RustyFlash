use crate::types::{
    BlockDevice, BlockDeviceReader, BlockDeviceWriter, BusType, DriveEnumerator, DriveInfo,
    HalError,
};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Deterministic fault injection hooks for automated testing of `FileBlockDevice`.
#[derive(Debug, Clone, Default)]
pub struct FaultInjection {
    /// If set, fail writes with `DeviceDisconnected` once cumulative bytes written exceed this threshold.
    pub fail_write_after_bytes: Option<u64>,
    /// If set, flip 1 bit at this exact byte offset during cold read-back verification.
    pub corrupt_read_byte_at: Option<u64>,
    /// Optional per-chunk write delay (ms) for testing cancellation latency and backpressure.
    pub write_delay_ms: u64,
}

/// File-backed virtual block device used by all automated tests, benchmarks,
/// and GUI Virtual Disk Mode. Never touches host physical storage.
#[derive(Debug, Clone)]
pub struct FileBlockDevice {
    path: PathBuf,
    info: DriveInfo,
    faults: FaultInjection,
    ejected: Arc<AtomicBool>,
}

impl FileBlockDevice {
    /// Create and pre-allocate (sparse) a virtual disk file of `size_bytes`.
    pub fn create(
        path: impl AsRef<Path>,
        display_name: impl Into<String>,
        size_bytes: u64,
    ) -> Result<Self, HalError> {
        let path_buf = path.as_ref().to_path_buf();
        let file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path_buf)?;
        file.set_len(size_bytes)?;

        let id = format!("virtual://{}", path_buf.display());
        let info = DriveInfo {
            id,
            raw_path: path_buf.display().to_string(),
            display_name: display_name.into(),
            size_bytes,
            logical_block_size: 512,
            physical_block_size: 4096,
            bus_type: BusType::Virtual,
            is_removable: true,
            is_system_disk: false,
            is_apfs_synthesized: false,
            is_read_only: false,
            mount_points: Vec::new(),
            partition_count: 0,
        };
        Ok(Self {
            path: path_buf,
            info,
            faults: FaultInjection::default(),
            ejected: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Open an existing file as a virtual block device.
    pub fn open_existing(
        path: impl AsRef<Path>,
        display_name: impl Into<String>,
    ) -> Result<Self, HalError> {
        let path_buf = path.as_ref().to_path_buf();
        let meta = std::fs::metadata(&path_buf)?;
        let size_bytes = meta.len();
        let id = format!("virtual://{}", path_buf.display());
        let info = DriveInfo {
            id,
            raw_path: path_buf.display().to_string(),
            display_name: display_name.into(),
            size_bytes,
            logical_block_size: 512,
            physical_block_size: 4096,
            bus_type: BusType::Virtual,
            is_removable: true,
            is_system_disk: false,
            is_apfs_synthesized: false,
            is_read_only: false,
            mount_points: Vec::new(),
            partition_count: 0,
        };
        Ok(Self {
            path: path_buf,
            info,
            faults: FaultInjection::default(),
            ejected: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn with_faults(mut self, faults: FaultInjection) -> Self {
        self.faults = faults;
        self
    }

    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.info.is_read_only = read_only;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_ejected(&self) -> bool {
        self.ejected.load(Ordering::SeqCst)
    }
}

struct VirtualWriter {
    device_id: String,
    file: File,
    size_bytes: u64,
    faults: FaultInjection,
    bytes_written: u64,
}

impl BlockDeviceWriter for VirtualWriter {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), HalError> {
        if self.faults.write_delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(self.faults.write_delay_ms));
        }
        if let Some(limit) = self.faults.fail_write_after_bytes
            && self.bytes_written >= limit
        {
            return Err(HalError::DeviceDisconnected {
                device: self.device_id.clone(),
                reason: format!("simulated mid-flash disconnect after {limit} bytes"),
            });
        }
        let end = offset.saturating_add(data.len() as u64);
        if end > self.size_bytes {
            return Err(HalError::Io(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                format!(
                    "write beyond virtual device capacity ({end} > {})",
                    self.size_bytes
                ),
            )));
        }
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.write_all(data)?;
        self.bytes_written = self.bytes_written.saturating_add(data.len() as u64);
        Ok(())
    }

    fn sync_and_flush(&mut self) -> Result<(), HalError> {
        self.file.sync_all()?;
        Ok(())
    }
}

struct VirtualReader {
    file: File,
    corrupt_read_byte_at: Option<u64>,
}

impl BlockDeviceReader for VirtualReader {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, HalError> {
        self.file.seek(SeekFrom::Start(offset))?;
        let n = self.file.read(buf)?;
        if let Some(corrupt_off) = self.corrupt_read_byte_at
            && corrupt_off >= offset
            && corrupt_off < offset + n as u64
        {
            let idx = (corrupt_off - offset) as usize;
            buf[idx] ^= 0x01;
        }
        Ok(n)
    }
}

impl BlockDevice for FileBlockDevice {
    fn info(&self) -> DriveInfo {
        self.info.clone()
    }

    fn unmount_all(&self) -> Result<(), HalError> {
        Ok(())
    }

    fn open_writer(&self) -> Result<Box<dyn BlockDeviceWriter>, HalError> {
        if self.info.is_read_only {
            return Err(HalError::ReadOnly(self.info.id.clone()));
        }
        let file = OpenOptions::new().read(true).write(true).open(&self.path)?;
        Ok(Box::new(VirtualWriter {
            device_id: self.info.id.clone(),
            file,
            size_bytes: self.info.size_bytes,
            faults: self.faults.clone(),
            bytes_written: 0,
        }))
    }

    fn open_uncached_reader(&self) -> Result<Box<dyn BlockDeviceReader>, HalError> {
        let file = File::open(&self.path)?;
        Ok(Box::new(VirtualReader {
            file,
            corrupt_read_byte_at: self.faults.corrupt_read_byte_at,
        }))
    }

    fn eject(&self) -> Result<(), HalError> {
        self.ejected.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// Simple in-memory enumerator for tests and GUI Virtual Disk Mode.
pub struct VirtualEnumerator {
    drives: Vec<DriveInfo>,
}

impl VirtualEnumerator {
    pub fn new(drives: Vec<DriveInfo>) -> Self {
        Self { drives }
    }
}

impl DriveEnumerator for VirtualEnumerator {
    fn enumerate(&self) -> Result<Vec<DriveInfo>, HalError> {
        Ok(self.drives.clone())
    }
}
