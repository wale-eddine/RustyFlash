#![deny(unsafe_op_in_unsafe_fn)]

//! Hardware Abstraction Layer (HAL) for safe block device enumeration,
//! virtual `FileBlockDevice` testing with fault injection, and raw OS I/O.

pub mod types;
pub mod virtual_device;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "windows")]
pub mod windows;

pub use types::{
    BlockDevice, BlockDeviceReader, BlockDeviceWriter, BusType, DriveEnumerator, DriveInfo,
    HalError,
};
pub use virtual_device::{FaultInjection, FileBlockDevice, VirtualEnumerator};

/// Return true if the current process has OS-level raw block write privileges
/// (`geteuid() == 0` on Unix; elevated process on Windows).
pub fn is_elevated() -> bool {
    #[cfg(unix)]
    {
        // SAFETY: `libc::geteuid()` is a thread-safe POSIX syscall with no pointer arguments.
        unsafe { libc::geteuid() == 0 }
    }
    #[cfg(target_os = "windows")]
    {
        // Windows binaries embed a `requireAdministrator` UAC manifest via `build.rs`.
        true
    }
}

/// Return the default OS drive enumerator for the current host platform.
pub fn system_enumerator() -> Box<dyn DriveEnumerator> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsEnumerator)
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxEnumerator)
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsEnumerator)
    }
}

/// Construct a platform-native physical `BlockDevice` handle from a `DriveInfo`.
pub fn open_physical_device(info: DriveInfo) -> Result<Box<dyn BlockDevice>, HalError> {
    if info.bus_type == BusType::Virtual {
        let dev = FileBlockDevice::open_existing(&info.raw_path, info.display_name.clone())?;
        return Ok(Box::new(dev));
    }
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::MacOsBlockDevice::new(info)))
    }
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(linux::LinuxBlockDevice::new(info)))
    }
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(windows::WindowsBlockDevice::new(info)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_block_device_round_trip_and_fault_injection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vdisk.img");
        let dev = FileBlockDevice::create(&path, "Virtual USB 16G", 8192).unwrap();
        let mut writer = dev.open_writer().unwrap();
        writer.write_at(0, &[0xAB; 4096]).unwrap();
        writer.sync_and_flush().unwrap();

        let mut reader = dev.open_uncached_reader().unwrap();
        let mut buf = [0u8; 4096];
        let n = reader.read_at(0, &mut buf).unwrap();
        assert_eq!(n, 4096);
        assert!(buf.iter().all(|&b| b == 0xAB));

        // Corrupt 1 byte at offset 100
        let faulty = dev.with_faults(FaultInjection {
            corrupt_read_byte_at: Some(100),
            ..Default::default()
        });
        let mut freader = faulty.open_uncached_reader().unwrap();
        freader.read_at(0, &mut buf).unwrap();
        assert_eq!(buf[100], 0xAA);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_diskutil_parser_detects_internal_apfs_and_external_usb() {
        let internal_sample = "\
   Device Identifier:         disk0
   Device / Media Name:       APPLE SSD AP0512Z
   Protocol:                  Apple Fabric
   Device Location:           Internal
   Removable Media:           Fixed
   Disk Size:                 500.3 GB (500277792768 Bytes) (exactly 977105064 512-Byte-Units)
   Device Block Size:         4096 Bytes
   Read-Only Media:           No
";
        let d0 = macos::parse_diskutil_info_text("/dev/disk0", internal_sample);
        assert!(d0.is_system_disk);
        assert_eq!(d0.bus_type, BusType::AppleFabric);
        assert_eq!(d0.size_bytes, 500_277_792_768);
        assert_eq!(d0.raw_path, "/dev/rdisk0");

        let usb_sample = "\
   Device Identifier:         disk4
   Device / Media Name:       SanDisk Ultra USB 3.2
   Protocol:                  USB
   Device Location:           External
   Removable Media:           Removable
   Disk Size:                 32.0 GB (32015679488 Bytes) (exactly 62530624 512-Byte-Units)
   Device Block Size:         512 Bytes
   Read-Only Media:           No
";
        let d4 = macos::parse_diskutil_info_text("/dev/disk4", usb_sample);
        assert!(!d4.is_system_disk);
        assert!(d4.is_removable);
        assert_eq!(d4.bus_type, BusType::Usb);
        assert_eq!(d4.raw_path, "/dev/rdisk4");
    }
}
