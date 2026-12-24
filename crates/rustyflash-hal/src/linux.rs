use crate::types::{
    BlockDevice, BlockDeviceReader, BlockDeviceWriter, BusType, DriveEnumerator, DriveInfo,
    HalError,
};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

const BLKRRPART: libc::c_ulong = 0x125F;
const BLKFLSBUF: libc::c_ulong = 0x1261;

pub struct LinuxEnumerator;

impl DriveEnumerator for LinuxEnumerator {
    fn enumerate(&self) -> Result<Vec<DriveInfo>, HalError> {
        let mut drives = Vec::new();
        let Ok(entries) = std::fs::read_dir("/sys/block") else {
            return Ok(drives);
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("dm-") {
                continue;
            }
            let base = entry.path();
            let sectors: u64 = read_trimmed(&base.join("size"))
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let removable = read_trimmed(&base.join("removable")).as_deref() == Some("1");
            let ro = read_trimmed(&base.join("ro")).as_deref() == Some("1");
            let model = read_trimmed(&base.join("device/model")).unwrap_or_else(|| name.clone());
            let bus_type = if name.starts_with("nvme") {
                BusType::Nvme
            } else if name.starts_with("mmcblk") {
                BusType::SdCard
            } else if removable {
                BusType::Usb
            } else {
                BusType::Sata
            };
            let dev_path = format!("/dev/{name}");
            drives.push(DriveInfo {
                id: dev_path.clone(),
                raw_path: dev_path,
                display_name: model,
                size_bytes: sectors.saturating_mul(512),
                logical_block_size: 512,
                physical_block_size: 4096,
                bus_type,
                is_removable: removable,
                is_system_disk: !removable,
                is_apfs_synthesized: false,
                is_read_only: ro,
                mount_points: Vec::new(),
                partition_count: 1,
            });
        }
        Ok(drives)
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

pub struct LinuxBlockDevice {
    info: DriveInfo,
}

impl LinuxBlockDevice {
    pub fn new(info: DriveInfo) -> Self {
        Self { info }
    }
}

struct LinuxWriter {
    device_id: String,
    file: File,
}

impl BlockDeviceWriter for LinuxWriter {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), HalError> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.write_all(data)?;
        Ok(())
    }

    fn sync_and_flush(&mut self) -> Result<(), HalError> {
        self.file.sync_all()?;
        let fd = self.file.as_raw_fd();
        // SAFETY: `fd` is a valid block device descriptor; `BLKFLSBUF` takes no pointer args.
        let rc = unsafe { libc::ioctl(fd, BLKFLSBUF) };
        if rc == -1 {
            return Err(HalError::FlushFailed {
                device: self.device_id.clone(),
                reason: std::io::Error::last_os_error().to_string(),
            });
        }
        // SAFETY: `fd` is a valid block device descriptor; `BLKRRPART` re-reads partition table.
        let _ = unsafe { libc::ioctl(fd, BLKRRPART) };
        Ok(())
    }
}

struct LinuxReader {
    file: File,
}

impl BlockDeviceReader for LinuxReader {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, HalError> {
        self.file.seek(SeekFrom::Start(offset))?;
        Ok(self.file.read(buf)?)
    }
}

impl BlockDevice for LinuxBlockDevice {
    fn info(&self) -> DriveInfo {
        self.info.clone()
    }

    fn unmount_all(&self) -> Result<(), HalError> {
        let Ok(mounts) = std::fs::read_to_string("/proc/mounts") else {
            return Ok(());
        };
        for line in mounts.lines() {
            let mut parts = line.split_whitespace();
            let Some(dev) = parts.next() else { continue };
            let Some(mp) = parts.next() else { continue };
            if dev == self.info.id || dev.starts_with(&self.info.id) {
                let out = std::process::Command::new("umount")
                    .arg(mp)
                    .output()
                    .map_err(HalError::Io)?;
                if !out.status.success() {
                    return Err(HalError::UnmountFailed {
                        device: self.info.id.clone(),
                        reason: String::from_utf8_lossy(&out.stderr).trim().to_string(),
                    });
                }
            }
        }
        Ok(())
    }

    fn open_writer(&self) -> Result<Box<dyn BlockDeviceWriter>, HalError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.info.raw_path)?;
        Ok(Box::new(LinuxWriter {
            device_id: self.info.id.clone(),
            file,
        }))
    }

    fn open_uncached_reader(&self) -> Result<Box<dyn BlockDeviceReader>, HalError> {
        let file = File::open(&self.info.raw_path)?;
        Ok(Box::new(LinuxReader { file }))
    }

    fn eject(&self) -> Result<(), HalError> {
        let out = std::process::Command::new("eject")
            .arg(&self.info.id)
            .output()
            .map_err(HalError::Io)?;
        if !out.status.success() {
            return Err(HalError::UnmountFailed {
                device: self.info.id.clone(),
                reason: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            });
        }
        Ok(())
    }
}
