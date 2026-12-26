use crate::types::{
    BlockDevice, BlockDeviceReader, BlockDeviceWriter, BusType, DriveEnumerator, DriveInfo,
    HalError,
};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_BEGIN, FILE_FLAG_NO_BUFFERING,
    FILE_FLAG_WRITE_THROUGH, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FlushFileBuffers, GetLogicalDriveStringsW, OPEN_EXISTING, ReadFile,
    SetFilePointerEx, WriteFile,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    DISK_GEOMETRY_EX, FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
    IOCTL_STORAGE_EJECT_MEDIA, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY, StorageDeviceProperty, VOLUME_DISK_EXTENTS,
};

// STORAGE_BUS_TYPE values from Windows SDK (winioctl.h / ntddstor.h)
const BUS_TYPE_SCSI: u32 = 1;
const BUS_TYPE_USB: u32 = 7;
const BUS_TYPE_SATA: u32 = 11;
const BUS_TYPE_SD: u32 = 12;
const BUS_TYPE_MMC: u32 = 13;
const BUS_TYPE_VIRTUAL: u32 = 14;

// Win32 generic access rights (winnt.h). Unlike FILE_GENERIC_WRITE, GENERIC_WRITE does not
// set FILE_APPEND_DATA directly, which NtCreateFile rejects with os error 87 under
// FILE_FLAG_NO_BUFFERING.
const WIN32_GENERIC_READ: u32 = 0x8000_0000;
const WIN32_GENERIC_WRITE: u32 = 0x4000_0000;

/// 4096-byte aligned page for Win32 `FILE_FLAG_NO_BUFFERING` raw disk I/O.
#[repr(align(4096))]
#[derive(Clone, Copy)]
struct AlignedPage([u8; 4096]);

fn pages_as_bytes_mut(pages: &mut [AlignedPage]) -> &mut [u8] {
    // SAFETY: `AlignedPage` is a 4096-byte aligned `[u8; 4096]` with no padding.
    unsafe {
        std::slice::from_raw_parts_mut(pages.as_mut_ptr().cast::<u8>(), pages.len() * 4096)
    }
}
const BUS_TYPE_NVME: u32 = 17;
// CTL_CODE(IOCTL_VOLUME_BASE (0x56), 0, METHOD_BUFFERED, FILE_ANY_ACCESS)
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;

/// RAII wrapper around a Win32 `HANDLE` that closes cleanly on drop.
struct OwnedHandle(HANDLE);

// SAFETY: Win32 file/volume handles are opaque kernel identifiers safe to move across threads
// when not concurrently mutated without synchronization.
unsafe impl Send for OwnedHandle {}

impl OwnedHandle {
    fn open(path: &str, access: u32, share: u32, flags: u32) -> Result<Self, HalError> {
        let wide = to_wide_null(path);
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 buffer for the duration of `CreateFileW`.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                access,
                share,
                null(),
                OPEN_EXISTING,
                flags,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            // SAFETY: `GetLastError` reads the calling thread's Win32 error code with no side effects.
            let code = unsafe { GetLastError() };
            if code == ERROR_ACCESS_DENIED {
                return Err(HalError::PermissionDenied(path.to_string()));
            }
            return Err(HalError::Io(std::io::Error::from_raw_os_error(code as i32)));
        }
        Ok(Self(handle))
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE && !self.0.is_null() {
            // SAFETY: `self.0` is an exclusively owned valid Win32 handle.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Map physical disk number -> list of mounted volume drive letters (e.g. `"E:\\"`).
fn map_volumes_to_physical_disks() -> (HashMap<u32, Vec<String>>, Option<u32>) {
    let mut map: HashMap<u32, Vec<String>> = HashMap::new();
    let mut system_disk_num: Option<u32> = None;

    let system_drive_letter = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_string())
        .to_ascii_uppercase();

    let mut buf = vec![0u16; 512];
    // SAFETY: `buf` is a writable UTF-16 buffer of `buf.len()` elements.
    let len = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
    if len == 0 || len > buf.len() {
        return (map, None);
    }

    for slice in buf[..len].split(|&c| c == 0) {
        if slice.is_empty() {
            continue;
        }
        let root = String::from_utf16_lossy(slice);
        let letter_prefix = root.trim_end_matches('\\').to_ascii_uppercase();
        let vol_path = format!(r"\\.\{letter_prefix}");

        let Ok(handle) = OwnedHandle::open(
            &vol_path,
            0, // metadata query requires no read/write lock
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_ATTRIBUTE_NORMAL,
        ) else {
            continue;
        };

        let mut extents_buf = vec![0u8; 1024];
        let mut bytes_returned = 0u32;
        // SAFETY: `handle` is valid, `extents_buf` is writable for `extents_buf.len()` bytes.
        let ok = unsafe {
            DeviceIoControl(
                handle.raw(),
                IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
                null(),
                0,
                extents_buf.as_mut_ptr().cast(),
                extents_buf.len() as u32,
                &mut bytes_returned,
                null_mut(),
            )
        };
        if ok != 0 && (bytes_returned as usize) >= std::mem::size_of::<VOLUME_DISK_EXTENTS>() {
            // SAFETY: Buffer is at least `size_of::<VOLUME_DISK_EXTENTS>()` bytes; read unaligned.
            let extents = unsafe {
                std::ptr::read_unaligned(extents_buf.as_ptr().cast::<VOLUME_DISK_EXTENTS>())
            };
            if extents.NumberOfDiskExtents >= 1 {
                let disk_num = extents.Extents[0].DiskNumber;
                map.entry(disk_num).or_default().push(root.clone());
                if letter_prefix == system_drive_letter {
                    system_disk_num = Some(disk_num);
                }
            }
        }
    }

    (map, system_disk_num)
}

fn query_storage_descriptor(handle: &OwnedHandle) -> Option<(String, BusType, bool)> {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut out_buf = vec![0u8; 1024];
    let mut returned = 0u32;

    // SAFETY: `handle` is valid; `query` and `out_buf` are valid for their byte lengths.
    let ok = unsafe {
        DeviceIoControl(
            handle.raw(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&query as *const STORAGE_PROPERTY_QUERY).cast(),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            out_buf.as_mut_ptr().cast(),
            out_buf.len() as u32,
            &mut returned,
            null_mut(),
        )
    };
    if ok == 0 || (returned as usize) < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return None;
    }

    // SAFETY: `out_buf` has at least `size_of::<STORAGE_DEVICE_DESCRIPTOR>()` bytes.
    let desc =
        unsafe { std::ptr::read_unaligned(out_buf.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>()) };

    let vendor = read_cstr_at(&out_buf, desc.VendorIdOffset as usize);
    let product = read_cstr_at(&out_buf, desc.ProductIdOffset as usize);
    let name = format!("{} {}", vendor.trim(), product.trim())
        .trim()
        .to_string();

    let bus = match desc.BusType as u32 {
        BUS_TYPE_USB => BusType::Usb,
        BUS_TYPE_SD | BUS_TYPE_MMC => BusType::SdCard,
        BUS_TYPE_NVME => BusType::Nvme,
        BUS_TYPE_SATA | BUS_TYPE_SCSI => BusType::Sata,
        BUS_TYPE_VIRTUAL => BusType::Virtual,
        _ => BusType::Unknown,
    };

    let removable = desc.RemovableMedia != 0 || matches!(bus, BusType::Usb | BusType::SdCard);
    Some((name, bus, removable))
}

fn read_cstr_at(buf: &[u8], offset: usize) -> String {
    if offset == 0 || offset >= buf.len() {
        return String::new();
    }
    let slice = &buf[offset..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).to_string()
}

fn query_drive_geometry(handle: &OwnedHandle) -> Option<(u64, u32)> {
    let mut geom = std::mem::MaybeUninit::<DISK_GEOMETRY_EX>::zeroed();
    let mut returned = 0u32;

    // SAFETY: `handle` is valid; `geom` is a writable `DISK_GEOMETRY_EX` struct.
    let ok = unsafe {
        DeviceIoControl(
            handle.raw(),
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            null(),
            0,
            geom.as_mut_ptr().cast(),
            std::mem::size_of::<DISK_GEOMETRY_EX>() as u32,
            &mut returned,
            null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    // SAFETY: `DeviceIoControl` succeeded and initialized `geom`.
    let geom = unsafe { geom.assume_init() };
    let size_bytes = geom.DiskSize.max(0) as u64;
    let sector_size = geom.Geometry.BytesPerSector.max(512);
    Some((size_bytes, sector_size))
}

/// Windows physical drive enumerator using `IOCTL_STORAGE_QUERY_PROPERTY`,
/// `IOCTL_DISK_GET_DRIVE_GEOMETRY_EX`, and `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS`.
pub struct WindowsEnumerator;

impl DriveEnumerator for WindowsEnumerator {
    fn enumerate(&self) -> Result<Vec<DriveInfo>, HalError> {
        let (vol_map, system_disk_num) = map_volumes_to_physical_disks();
        let mut drives = Vec::new();

        for disk_num in 0..64u32 {
            let path = format!(r"\\.\PhysicalDrive{disk_num}");
            let Ok(handle) = OwnedHandle::open(
                &path,
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                FILE_ATTRIBUTE_NORMAL,
            ) else {
                continue;
            };

            let Some((size_bytes, sector_size)) = query_drive_geometry(&handle) else {
                continue;
            };
            let (raw_name, bus_type, is_removable) = query_storage_descriptor(&handle)
                .unwrap_or_else(|| (format!("PhysicalDrive{disk_num}"), BusType::Unknown, false));

            let display_name = if raw_name.is_empty() {
                format!("PhysicalDrive{disk_num}")
            } else {
                raw_name
            };
            let mount_points = vol_map.get(&disk_num).cloned().unwrap_or_default();

            // Unconditionally hard-block `%SystemDrive%` physical disk and internal non-removable disks.
            let is_system_disk = system_disk_num == Some(disk_num)
                || disk_num == 0 && !is_removable
                || !is_removable;

            drives.push(DriveInfo {
                id: path.clone(),
                raw_path: path,
                display_name,
                size_bytes,
                logical_block_size: sector_size,
                physical_block_size: sector_size.max(4096),
                bus_type,
                is_removable,
                is_system_disk,
                is_apfs_synthesized: false,
                is_read_only: false,
                partition_count: mount_points.len().max(1) as u32,
                mount_points,
            });
        }

        Ok(drives)
    }
}

/// Lock and dismount every mounted volume on a physical disk, returning the open
/// volume handles so Windows holds the exclusive lock until flashing finishes.
fn lock_and_dismount_volumes(
    mount_points: &[String],
    device_id: &str,
) -> Result<Vec<OwnedHandle>, HalError> {
    let mut locked = Vec::new();
    for mp in mount_points {
        let letter = mp.trim_end_matches('\\');
        if letter.is_empty() {
            continue;
        }
        let vol_path = format!(r"\\.\{letter}");
        let handle = OwnedHandle::open(
            &vol_path,
            WIN32_GENERIC_READ | FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_ATTRIBUTE_NORMAL,
        )?;

        let mut lock_ok = false;
        for attempt in 0..10u32 {
            let mut returned = 0u32;
            // SAFETY: `handle` is an open volume handle; `FSCTL_LOCK_VOLUME` takes no buffers.
            let ok = unsafe {
                DeviceIoControl(
                    handle.raw(),
                    FSCTL_LOCK_VOLUME,
                    null(),
                    0,
                    null_mut(),
                    0,
                    &mut returned,
                    null_mut(),
                )
            };
            if ok != 0 {
                lock_ok = true;
                break;
            }
            if attempt < 9 {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        if !lock_ok {
            return Err(HalError::UnmountFailed {
                device: device_id.to_string(),
                reason: format!("FSCTL_LOCK_VOLUME failed on {vol_path} after 10 attempts"),
            });
        }

        let mut returned = 0u32;
        // SAFETY: `handle` is locked; `FSCTL_DISMOUNT_VOLUME` takes no buffers.
        let dismount_ok = unsafe {
            DeviceIoControl(
                handle.raw(),
                FSCTL_DISMOUNT_VOLUME,
                null(),
                0,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            )
        };
        if dismount_ok == 0 {
            return Err(HalError::UnmountFailed {
                device: device_id.to_string(),
                reason: format!("FSCTL_DISMOUNT_VOLUME failed on {vol_path}"),
            });
        }

        locked.push(handle);
    }
    Ok(locked)
}

pub struct WindowsBlockDevice {
    info: DriveInfo,
}

impl WindowsBlockDevice {
    pub fn new(info: DriveInfo) -> Self {
        Self { info }
    }
}

struct WindowsWriter {
    device_id: String,
    sector_size: usize,
    handle: OwnedHandle,
    bounce: Vec<AlignedPage>,
    /// Held open for the entire write pass so Explorer cannot remount the volume mid-flash.
    _locked_volumes: Vec<OwnedHandle>,
}

impl BlockDeviceWriter for WindowsWriter {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), HalError> {
        if data.is_empty() {
            return Ok(());
        }
        let mut new_pos = 0i64;
        // SAFETY: `handle` is valid; `SetFilePointerEx` seeks to sector-aligned `offset`.
        let seek_ok =
            unsafe { SetFilePointerEx(self.handle.raw(), offset as i64, &mut new_pos, FILE_BEGIN) };
        if seek_ok == 0 {
            return Err(HalError::Io(std::io::Error::last_os_error()));
        }

        // `FILE_FLAG_NO_BUFFERING` requires both a sector-aligned pointer and sector-multiple length.
        let padded_len = data.len().div_ceil(self.sector_size) * self.sector_size;
        let pages_needed = padded_len.div_ceil(4096);
        if self.bounce.len() < pages_needed {
            self.bounce.resize(pages_needed, AlignedPage([0u8; 4096]));
        }
        let raw = pages_as_bytes_mut(&mut self.bounce[..pages_needed]);
        raw[..data.len()].copy_from_slice(data);
        raw[data.len()..padded_len].fill(0);

        let mut written = 0usize;
        while written < padded_len {
            let mut chunk_written = 0u32;
            let remaining = &raw[written..padded_len];
            let to_write = u32::try_from(remaining.len()).unwrap_or(u32::MAX);
            // SAFETY: `handle` is valid and `remaining` is sector-aligned for `to_write` bytes.
            let ok = unsafe {
                WriteFile(
                    self.handle.raw(),
                    remaining.as_ptr(),
                    to_write,
                    &mut chunk_written,
                    null_mut(),
                )
            };
            if ok == 0 {
                return Err(HalError::Io(std::io::Error::last_os_error()));
            }
            if chunk_written == 0 {
                return Err(HalError::Io(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "WriteFile wrote 0 bytes to Windows PhysicalDrive",
                )));
            }
            written += chunk_written as usize;
        }
        Ok(())
    }

    fn sync_and_flush(&mut self) -> Result<(), HalError> {
        // SAFETY: `handle` is a valid writable `PhysicalDriveN` handle.
        let ok = unsafe { FlushFileBuffers(self.handle.raw()) };
        if ok == 0 {
            return Err(HalError::FlushFailed {
                device: self.device_id.clone(),
                reason: std::io::Error::last_os_error().to_string(),
            });
        }
        Ok(())
    }
}

struct WindowsReader {
    sector_size: usize,
    handle: OwnedHandle,
    bounce: Vec<AlignedPage>,
}

impl BlockDeviceReader for WindowsReader {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, HalError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut new_pos = 0i64;
        // SAFETY: `handle` is valid; `SetFilePointerEx` seeks to sector-aligned `offset`.
        let seek_ok =
            unsafe { SetFilePointerEx(self.handle.raw(), offset as i64, &mut new_pos, FILE_BEGIN) };
        if seek_ok == 0 {
            return Err(HalError::Io(std::io::Error::last_os_error()));
        }

        // `FILE_FLAG_NO_BUFFERING` requires both a sector-aligned pointer and sector-multiple length.
        let aligned_len = buf.len().div_ceil(self.sector_size) * self.sector_size;
        let pages_needed = aligned_len.div_ceil(4096);
        if self.bounce.len() < pages_needed {
            self.bounce.resize(pages_needed, AlignedPage([0u8; 4096]));
        }
        let raw = pages_as_bytes_mut(&mut self.bounce[..pages_needed]);
        let to_read = u32::try_from(aligned_len).unwrap_or(u32::MAX);
        let mut bytes_read = 0u32;
        // SAFETY: `handle` is valid and `raw` is 4096-byte aligned for `to_read` bytes.
        let ok = unsafe {
            ReadFile(
                self.handle.raw(),
                raw.as_mut_ptr(),
                to_read,
                &mut bytes_read,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(HalError::Io(std::io::Error::last_os_error()));
        }
        let copied = (bytes_read as usize).min(buf.len());
        buf[..copied].copy_from_slice(&raw[..copied]);
        Ok(copied)
    }
}

impl BlockDevice for WindowsBlockDevice {
    fn info(&self) -> DriveInfo {
        self.info.clone()
    }

    fn unmount_all(&self) -> Result<(), HalError> {
        // Volume locking & dismounting is held across the writer lifetime inside `open_writer`.
        Ok(())
    }

    fn open_writer(&self) -> Result<Box<dyn BlockDeviceWriter>, HalError> {
        let locked_volumes = lock_and_dismount_volumes(&self.info.mount_points, &self.info.id)?;
        let handle = OwnedHandle::open(
            &self.info.raw_path,
            WIN32_GENERIC_READ | FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH,
        )?;
        Ok(Box::new(WindowsWriter {
            device_id: self.info.id.clone(),
            sector_size: (self.info.logical_block_size as usize).max(512),
            handle,
            bounce: Vec::new(),
            _locked_volumes: locked_volumes,
        }))
    }

    fn open_uncached_reader(&self) -> Result<Box<dyn BlockDeviceReader>, HalError> {
        let mut last_err = None;
        for attempt in 0..10u32 {
            match OwnedHandle::open(
                &self.info.raw_path,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                FILE_FLAG_NO_BUFFERING,
            ) {
                Ok(handle) => {
                    return Ok(Box::new(WindowsReader {
                        sector_size: (self.info.logical_block_size as usize).max(512),
                        handle,
                        bounce: Vec::new(),
                    }));
                }
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 9 {
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| {
            HalError::Io(std::io::Error::other(
                "failed to open Windows PhysicalDrive for uncached read-back",
            ))
        }))
    }

    fn eject(&self) -> Result<(), HalError> {
        let handle = OwnedHandle::open(
            &self.info.raw_path,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_ATTRIBUTE_NORMAL,
        )?;
        let mut returned = 0u32;
        // SAFETY: `handle` is valid; `IOCTL_STORAGE_EJECT_MEDIA` takes no buffers.
        let _ = unsafe {
            DeviceIoControl(
                handle.raw(),
                IOCTL_STORAGE_EJECT_MEDIA,
                null(),
                0,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            )
        };
        Ok(())
    }
}
