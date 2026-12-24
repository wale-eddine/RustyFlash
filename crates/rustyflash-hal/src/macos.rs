use crate::types::{
    BlockDevice, BlockDeviceReader, BlockDeviceWriter, BusType, DriveEnumerator, DriveInfo,
    HalError,
};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};

/// macOS `DKIOCSYNCHRONIZECACHE` ioctl request code (`_IO('d', 22)` from `<sys/disk.h>`).
const DKIOCSYNCHRONIZECACHE: libc::c_ulong = 0x2000_6416;

/// Enumerate physical and external disks on macOS via `diskutil list` + `diskutil info`.
pub struct MacOsEnumerator;

impl DriveEnumerator for MacOsEnumerator {
    fn enumerate(&self) -> Result<Vec<DriveInfo>, HalError> {
        let output = Command::new("/usr/sbin/diskutil")
            .arg("list")
            .output()
            .map_err(HalError::Io)?;
        if !output.status.success() {
            return Ok(Vec::new());
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let disk_ids = parse_diskutil_list_headers(&stdout);
        let mut drives = Vec::new();
        for disk_id in disk_ids {
            if let Ok(info) = query_diskutil_info(&disk_id) {
                drives.push(info);
            }
        }
        Ok(drives)
    }
}

/// Parse whole-disk paths like `/dev/disk0`, `/dev/disk4` from `diskutil list`.
pub fn parse_diskutil_list_headers(output: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("/dev/disk")
            && let Some(num) = rest.split_whitespace().next()
            && !num.contains('s')
            && num.chars().all(|c| c.is_ascii_digit())
        {
            ids.push(format!("/dev/disk{num}"));
        }
    }
    ids
}

fn query_diskutil_info(disk_path: &str) -> Result<DriveInfo, HalError> {
    let output = Command::new("/usr/sbin/diskutil")
        .args(["info", disk_path])
        .output()
        .map_err(HalError::Io)?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(parse_diskutil_info_text(disk_path, &text))
}

/// Pure parser for `diskutil info /dev/diskN` output (unit-testable offline).
pub fn parse_diskutil_info_text(disk_path: &str, text: &str) -> DriveInfo {
    let mut display_name = disk_path.to_string();
    let mut size_bytes = 0u64;
    let mut logical_block_size = 512u32;
    let mut bus_type = BusType::Unknown;
    let mut is_removable = false;
    let mut is_system_disk = false;
    let mut is_apfs_synthesized = false;
    let mut is_read_only = false;
    let mut mount_points = Vec::new();

    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "Device / Media Name" => {
                if !val.is_empty() {
                    display_name = val.to_string();
                }
            }
            "Disk Size" => {
                if let Some(bytes) = extract_bytes_from_diskutil(val) {
                    size_bytes = bytes;
                }
            }
            "Device Block Size" => {
                if let Some(num) = val.split_whitespace().next().and_then(|s| s.parse().ok()) {
                    logical_block_size = num;
                }
            }
            "Protocol" => {
                let lower = val.to_ascii_lowercase();
                bus_type = if lower.contains("usb") {
                    BusType::Usb
                } else if lower.contains("sd") || lower.contains("secure digital") {
                    BusType::SdCard
                } else if lower.contains("thunderbolt") {
                    BusType::Thunderbolt
                } else if lower.contains("apple fabric") {
                    BusType::AppleFabric
                } else if lower.contains("nvme") || lower.contains("pci") {
                    BusType::Nvme
                } else if lower.contains("sata") {
                    BusType::Sata
                } else {
                    BusType::Unknown
                };
            }
            "Removable Media" => {
                is_removable =
                    val.eq_ignore_ascii_case("Removable") || val.eq_ignore_ascii_case("Yes");
            }
            "Device Location" => {
                if val.eq_ignore_ascii_case("Internal") {
                    is_system_disk = true;
                }
            }
            "Virtual" => {
                if val.eq_ignore_ascii_case("Yes") {
                    is_apfs_synthesized = true;
                }
            }
            "Content (IOContent)" => {
                if val.contains("Apple_APFS") && is_apfs_synthesized {
                    is_system_disk = true;
                }
            }
            "Read-Only Media" => {
                is_read_only = val.eq_ignore_ascii_case("Yes");
            }
            "Mount Point" if !val.is_empty() => {
                if val == "/" || val.starts_with("/System") {
                    is_system_disk = true;
                }
                mount_points.push(val.to_string());
            }
            _ => {}
        }
    }

    if disk_path == "/dev/disk0" {
        is_system_disk = true;
    }

    let raw_path = disk_path.replace("/dev/disk", "/dev/rdisk");
    DriveInfo {
        id: disk_path.to_string(),
        raw_path,
        display_name,
        size_bytes,
        logical_block_size,
        physical_block_size: logical_block_size.max(4096),
        bus_type,
        is_removable,
        is_system_disk,
        is_apfs_synthesized,
        is_read_only,
        mount_points,
        partition_count: 1,
    }
}

fn extract_bytes_from_diskutil(val: &str) -> Option<u64> {
    // Format: "500.1 GB (500107862016 Bytes) (exactly 976773168 512-Byte-Units)"
    let start = val.find('(')?;
    let rest = &val[start + 1..];
    let num_str = rest.split_whitespace().next()?;
    num_str.parse::<u64>().ok()
}

/// Physical macOS raw block device implementing the single-handle boot contract:
/// 1. `/usr/sbin/diskutil unmountDisk force /dev/diskN`
/// 2. Open `/dev/rdiskN` (`O_RDWR`), falling back to `/usr/libexec/authopen` (native Touch ID)
///    over `SCM_RIGHTS` FD passing when unprivileged.
/// 3. Sector-aligned writes + dual barrier flush (`F_FULLFSYNC` + `DKIOCSYNCHRONIZECACHE` + `fsync`)
/// 4. Keep the same authorized `O_RDWR` raw handle open across Cold SHA-256 read-back verify
///    (`F_NOCACHE` + seek to 0), avoiding a second Touch ID prompt and any `diskarbitrationd` race.
/// 5. Drop handle, then `/usr/sbin/diskutil eject /dev/diskN` if Auto-Eject is enabled.
pub struct MacOsBlockDevice {
    info: DriveInfo,
}

impl MacOsBlockDevice {
    pub fn new(info: DriveInfo) -> Self {
        Self { info }
    }
}

fn is_unsupported_raw_ioctl_err(err: &std::io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(libc::ENOTTY) | Some(libc::ENOTSUP) | Some(libc::EINVAL) | Some(libc::EOPNOTSUPP)
    )
}

fn disable_cache(fd: libc::c_int, device: &str) -> Result<(), HalError> {
    // SAFETY: `fd` is a live open file descriptor owned by `File`; `F_NOCACHE` with
    // integer argument `1` is a documented macOS `fcntl(2)` command with no pointer args.
    let rc = unsafe { libc::fcntl(fd, libc::F_NOCACHE, 1) };
    if rc == -1 {
        let err = std::io::Error::last_os_error();
        // Raw character devices (/dev/rdiskN) inherently bypass the buffer cache and
        // may return ENOTTY/EINVAL/ENOTSUP for F_NOCACHE on modern macOS.
        if !is_unsupported_raw_ioctl_err(&err) {
            return Err(HalError::FlushFailed {
                device: device.to_string(),
                reason: format!("fcntl(F_NOCACHE) failed: {err}"),
            });
        }
    }
    Ok(())
}

/// Receive a single file descriptor over a Unix domain socket via `SCM_RIGHTS`.
/// Returns `Ok(None)` if the peer closed the socket without sending an FD (e.g., user cancelled).
fn recv_fd(sock: &UnixStream) -> Result<Option<RawFd>, std::io::Error> {
    // macOS/BSD requires a non-empty iovec payload to receive ancillary SCM_RIGHTS data.
    let mut dummy = [0u8; 4];
    let mut iov = libc::iovec {
        iov_base: dummy.as_mut_ptr().cast(),
        iov_len: dummy.len(),
    };

    // Properly aligned control buffer large enough for CMSG_SPACE(size_of::<RawFd>()).
    #[repr(C)]
    struct AlignedCmsg {
        _align: [libc::cmsghdr; 0],
        bytes: [u8; 128],
    }
    let mut cmsg_buf = AlignedCmsg {
        _align: [],
        bytes: [0u8; 128],
    };

    // SAFETY: `CMSG_SPACE` is a pure size calculation macro/fn on macOS.
    let cmsg_space = unsafe { libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as u32) } as usize;
    debug_assert!(cmsg_space <= cmsg_buf.bytes.len());

    // SAFETY: `msghdr` is a plain C struct; zero-initialization sets all optional fields to null/0.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = cmsg_buf.bytes.as_mut_ptr().cast();
    msg.msg_controllen = cmsg_space as libc::socklen_t;

    // SAFETY: `sock` is a valid connected Unix stream FD, `msg.msg_iov` points to `dummy`,
    // and `msg.msg_control` points to `cmsg_buf.bytes` of length `cmsg_space`.
    let n = unsafe { libc::recvmsg(sock.as_raw_fd(), &mut msg, 0) };
    if n < 0 {
        return Err(std::io::Error::last_os_error());
    }
    if n == 0 && msg.msg_controllen == 0 {
        return Ok(None);
    }

    // SAFETY: `CMSG_FIRSTHDR` and `CMSG_NXTHDR` walk the kernel-populated control buffer inside `msg`.
    unsafe {
        let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
        while !cmsg.is_null() {
            if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                let data_ptr = libc::CMSG_DATA(cmsg) as *const RawFd;
                let fd = std::ptr::read_unaligned(data_ptr);
                return Ok(Some(fd));
            }
            cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
        }
    }
    Ok(None)
}

/// Minimal FFI bindings to macOS `Security.framework` for GUI Touch ID / SecurityAgent
/// pre-authorization (`AuthorizationCreate` -> `AuthorizationCopyRights` -> `AuthorizationMakeExternalForm`),
/// zero external crate dependencies.
mod security_ffi {
    use std::ffi::c_void;

    pub type OSStatus = i32;
    pub type AuthorizationRef = *mut c_void;
    pub type AuthorizationFlags = u32;

    pub const ERR_AUTHORIZATION_SUCCESS: OSStatus = 0;
    pub const ERR_AUTHORIZATION_CANCELED: OSStatus = -60006;

    pub const K_AUTHORIZATION_FLAG_INTERACTION_ALLOWED: AuthorizationFlags = 1 << 0;
    pub const K_AUTHORIZATION_FLAG_EXTEND_RIGHTS: AuthorizationFlags = 1 << 1;
    pub const K_AUTHORIZATION_FLAG_PRE_AUTHORIZE: AuthorizationFlags = 1 << 4;

    #[repr(C)]
    pub struct AuthorizationItem {
        pub name: *const libc::c_char,
        pub value_length: usize,
        pub value: *mut c_void,
        pub flags: u32,
    }

    #[repr(C)]
    pub struct AuthorizationItemSet {
        pub count: u32,
        pub items: *mut AuthorizationItem,
    }

    #[repr(C)]
    pub struct AuthorizationExternalForm {
        pub bytes: [u8; 32],
    }

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        pub fn AuthorizationCreate(
            rights: *const AuthorizationItemSet,
            environment: *const AuthorizationItemSet,
            flags: AuthorizationFlags,
            authorization: *mut AuthorizationRef,
        ) -> OSStatus;

        pub fn AuthorizationCopyRights(
            authorization: AuthorizationRef,
            rights: *const AuthorizationItemSet,
            environment: *const AuthorizationItemSet,
            flags: AuthorizationFlags,
            authorized_rights: *mut *mut AuthorizationItemSet,
        ) -> OSStatus;

        pub fn AuthorizationMakeExternalForm(
            authorization: AuthorizationRef,
            ext_form: *mut AuthorizationExternalForm,
        ) -> OSStatus;

        pub fn AuthorizationFree(
            authorization: AuthorizationRef,
            flags: AuthorizationFlags,
        ) -> OSStatus;
    }
}

/// RAII guard for a `Security.framework` `AuthorizationRef`.
/// Kept alive until after `/usr/libexec/authopen` exits so macOS does not invalidate the
/// 32-byte external form before `authopen` redeems it.
struct OwnedAuthRef(security_ffi::AuthorizationRef);

impl Drop for OwnedAuthRef {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was successfully allocated by `AuthorizationCreate` and is freed
            // exactly once on drop with flags `0` (`kAuthorizationFlagDefaults`).
            unsafe {
                let _ = security_ffi::AuthorizationFree(self.0, 0);
            }
        }
    }
}

/// Pre-authorize `sys.openfile.readwrite.<raw_path>` via macOS `Security.framework`, popping
/// the native Touch ID / SecurityAgent GUI dialog and returning `(OwnedAuthRef, ext_form_bytes)`.
fn preauthorize_raw_disk(raw_path: &str) -> Result<(OwnedAuthRef, [u8; 32]), HalError> {
    let mut raw_auth: security_ffi::AuthorizationRef = std::ptr::null_mut();
    // SAFETY: All pointers are null except `raw_auth`, which is a valid stack out-pointer.
    let create_status = unsafe {
        security_ffi::AuthorizationCreate(std::ptr::null(), std::ptr::null(), 0, &mut raw_auth)
    };
    if create_status != security_ffi::ERR_AUTHORIZATION_SUCCESS || raw_auth.is_null() {
        return Err(HalError::Io(std::io::Error::other(format!(
            "Security.framework AuthorizationCreate failed (OSStatus {create_status})"
        ))));
    }
    let auth = OwnedAuthRef(raw_auth);

    let right_name = std::ffi::CString::new(format!("sys.openfile.readwrite.{raw_path}"))
        .map_err(|e| HalError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, e)))?;
    let mut right_item = security_ffi::AuthorizationItem {
        name: right_name.as_ptr(),
        value_length: 0,
        value: std::ptr::null_mut(),
        flags: 0,
    };
    let rights = security_ffi::AuthorizationItemSet {
        count: 1,
        items: &mut right_item,
    };

    let prompt_bytes =
        b"RustyFlash needs permission to flash and verify the selected removable drive.";
    let mut env_item = security_ffi::AuthorizationItem {
        name: c"prompt".as_ptr(),
        value_length: prompt_bytes.len(),
        value: prompt_bytes.as_ptr().cast_mut().cast(),
        flags: 0,
    };
    let environment = security_ffi::AuthorizationItemSet {
        count: 1,
        items: &mut env_item,
    };

    let flags = security_ffi::K_AUTHORIZATION_FLAG_INTERACTION_ALLOWED
        | security_ffi::K_AUTHORIZATION_FLAG_EXTEND_RIGHTS
        | security_ffi::K_AUTHORIZATION_FLAG_PRE_AUTHORIZE;

    // SAFETY: `auth.0` is a valid `AuthorizationRef`; `rights` and `environment` point to
    // stack-allocated `AuthorizationItem` structs whose `right_name`, `c"prompt"`, and
    // `prompt_bytes` buffers remain live for the duration of the synchronous call.
    let copy_status = unsafe {
        security_ffi::AuthorizationCopyRights(
            auth.0,
            &rights,
            &environment,
            flags,
            std::ptr::null_mut(),
        )
    };
    if copy_status == security_ffi::ERR_AUTHORIZATION_CANCELED {
        return Err(HalError::AuthCancelled);
    }
    if copy_status != security_ffi::ERR_AUTHORIZATION_SUCCESS {
        return Err(HalError::Io(std::io::Error::other(format!(
            "Security.framework AuthorizationCopyRights failed (OSStatus {copy_status})"
        ))));
    }

    let mut ext_form = security_ffi::AuthorizationExternalForm { bytes: [0u8; 32] };
    // SAFETY: `auth.0` is a valid `AuthorizationRef` and `ext_form` is a valid 32-byte out-struct.
    let ext_status = unsafe { security_ffi::AuthorizationMakeExternalForm(auth.0, &mut ext_form) };
    if ext_status != security_ffi::ERR_AUTHORIZATION_SUCCESS {
        return Err(HalError::Io(std::io::Error::other(format!(
            "Security.framework AuthorizationMakeExternalForm failed (OSStatus {ext_status})"
        ))));
    }

    Ok((auth, ext_form.bytes))
}

/// Open a raw `/dev/rdiskN` device via Apple's `/usr/libexec/authopen -extauth`, pre-authorizing
/// through `Security.framework` (native Touch ID / SecurityAgent GUI dialog, never Terminal TTY)
/// and receiving the authorized `O_RDWR` FD over `SCM_RIGHTS`.
fn open_with_authopen(raw_path: &str) -> Result<File, HalError> {
    let (_auth_ref, ext_form_bytes) = preauthorize_raw_disk(raw_path)?;

    let (parent_sock, child_sock) = UnixStream::pair().map_err(HalError::Io)?;
    let child_fd: OwnedFd = child_sock.into();
    let flags_str = libc::O_RDWR.to_string();

    let mut child = {
        let mut cmd = Command::new("/usr/libexec/authopen");
        cmd.args(["-stdoutpipe", "-extauth", "-o", &flags_str, raw_path])
            .stdin(Stdio::piped())
            .stdout(Stdio::from(child_fd))
            .stderr(Stdio::piped());
        cmd.spawn().map_err(HalError::Io)?
        // `cmd` (and its copy of `child_fd`) is dropped immediately here so `recv_fd`
        // receives EOF instead of hanging if `authopen` exits without sending an FD.
    };

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&ext_form_bytes).map_err(HalError::Io)?;
        stdin.flush().map_err(HalError::Io)?;
        // Drop `stdin` immediately so `authopen -extauth` sees EOF after the 32-byte external form.
    }

    let fd_res = recv_fd(&parent_sock);
    drop(parent_sock);
    let output = child.wait_with_output().map_err(HalError::Io)?;
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    // `_auth_ref` drops here (calling `AuthorizationFree`) strictly after `authopen` finishes.

    match fd_res {
        Ok(Some(fd)) if fd >= 0 => {
            // SAFETY: `fd` is a freshly received open file descriptor owned exclusively by
            // this process from `SCM_RIGHTS` via `/usr/libexec/authopen`.
            let file = unsafe { File::from_raw_fd(fd) };
            Ok(file)
        }
        Ok(_) => {
            let lower = stderr.to_ascii_lowercase();
            if lower.contains("operation not permitted") || lower.contains("eperm") {
                Err(HalError::FullDiskAccessRequired(raw_path.to_string()))
            } else if lower.contains("cancel")
                || lower.contains("-60006")
                || lower.contains("authorization")
                || stderr.is_empty()
            {
                Err(HalError::AuthCancelled)
            } else {
                Err(HalError::Io(std::io::Error::other(format!(
                    "authopen failed for {raw_path}: {stderr}"
                ))))
            }
        }
        Err(err) => {
            if !stderr.is_empty() {
                let lower = stderr.to_ascii_lowercase();
                if lower.contains("operation not permitted") {
                    return Err(HalError::FullDiskAccessRequired(raw_path.to_string()));
                }
                if lower.contains("cancel") || lower.contains("-60006") {
                    return Err(HalError::AuthCancelled);
                }
                return Err(HalError::Io(std::io::Error::other(format!(
                    "authopen failed ({err}): {stderr}"
                ))));
            }
            Err(HalError::Io(err))
        }
    }
}

struct MacOsWriter {
    device_id: String,
    raw_path: String,
    file: File,
}

impl BlockDeviceWriter for MacOsWriter {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), HalError> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.write_all(data)?;
        Ok(())
    }

    fn sync_and_flush(&mut self) -> Result<(), HalError> {
        let fd = self.file.as_raw_fd();
        // SAFETY: `fd` is a valid writable raw device descriptor; `F_FULLFSYNC` takes no extra args.
        let rc_fsync = unsafe { libc::fcntl(fd, libc::F_FULLFSYNC) };
        if rc_fsync == -1 {
            let err = std::io::Error::last_os_error();
            if !is_unsupported_raw_ioctl_err(&err) {
                return Err(HalError::FlushFailed {
                    device: self.device_id.clone(),
                    reason: format!("fcntl(F_FULLFSYNC) failed: {err}"),
                });
            }
        }
        // SAFETY: `fd` is a valid raw disk descriptor; `DKIOCSYNCHRONIZECACHE` is a void `_IO` ioctl.
        let rc_ioctl = unsafe { libc::ioctl(fd, DKIOCSYNCHRONIZECACHE) };
        if rc_ioctl == -1 {
            let err = std::io::Error::last_os_error();
            // Some USB mass-storage bridges do not implement SCSI SYNCHRONIZE CACHE
            // and return ENOTTY/ENOTSUP/EINVAL; treat those as non-fatal after F_FULLFSYNC/fsync.
            if !is_unsupported_raw_ioctl_err(&err) {
                return Err(HalError::FlushFailed {
                    device: self.device_id.clone(),
                    reason: format!("ioctl(DKIOCSYNCHRONIZECACHE) failed: {err}"),
                });
            }
        }
        if let Err(err) = self.file.sync_all()
            && !is_unsupported_raw_ioctl_err(&err)
        {
            return Err(HalError::FlushFailed {
                device: self.device_id.clone(),
                reason: format!("fsync failed: {err}"),
            });
        }
        Ok(())
    }

    fn into_uncached_reader(
        mut self: Box<Self>,
    ) -> Result<Option<Box<dyn BlockDeviceReader>>, HalError> {
        // Keep the single authorized O_RDWR /dev/rdiskN handle open across Cold SHA-256 verify:
        // re-apply F_NOCACHE, rewind to byte 0, and read back directly without closing the FD
        // (1 Touch ID tap total, zero diskarbitrationd EBUSY race).
        disable_cache(self.file.as_raw_fd(), &self.raw_path)?;
        self.file.seek(SeekFrom::Start(0))?;
        Ok(Some(Box::new(MacOsReader { file: self.file })))
    }
}

struct MacOsReader {
    file: File,
}

impl BlockDeviceReader for MacOsReader {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, HalError> {
        self.file.seek(SeekFrom::Start(offset))?;
        Ok(self.file.read(buf)?)
    }
}

fn combine_diskutil_output(out: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    match (stderr.is_empty(), stdout.is_empty()) {
        (false, true) => stderr,
        (true, false) => stdout,
        (false, false) => format!("{stderr} ({stdout})"),
        (true, true) => format!("diskutil exited with status {:?}", out.status.code()),
    }
}

impl BlockDevice for MacOsBlockDevice {
    fn info(&self) -> DriveInfo {
        self.info.clone()
    }

    fn unmount_all(&self) -> Result<(), HalError> {
        let out = Command::new("/usr/sbin/diskutil")
            .args(["unmountDisk", "force", &self.info.id])
            .output()
            .map_err(HalError::Io)?;
        if !out.status.success() {
            return Err(HalError::UnmountFailed {
                device: self.info.id.clone(),
                reason: combine_diskutil_output(&out),
            });
        }
        Ok(())
    }

    fn open_writer(&self) -> Result<Box<dyn BlockDeviceWriter>, HalError> {
        // Right after `diskutil unmountDisk force`, macOS may briefly return EBUSY
        // while releasing volume handles. Retry up to 10x with 250ms backoff.
        let mut last_err: Option<std::io::Error> = None;
        for attempt in 0..10 {
            match OpenOptions::new()
                .read(true)
                .write(true)
                .open(&self.info.raw_path)
            {
                Ok(file) => {
                    disable_cache(file.as_raw_fd(), &self.info.raw_path)?;
                    return Ok(Box::new(MacOsWriter {
                        device_id: self.info.id.clone(),
                        raw_path: self.info.raw_path.clone(),
                        file,
                    }));
                }
                Err(e) => {
                    let raw_os = e.raw_os_error();
                    let is_perm = e.kind() == std::io::ErrorKind::PermissionDenied
                        || raw_os == Some(libc::EACCES)
                        || raw_os == Some(libc::EPERM);
                    if is_perm {
                        if !crate::is_elevated() {
                            // Unprivileged user: request an authorized O_RDWR FD via Apple's
                            // `/usr/libexec/authopen` (triggers native Touch ID / password sheet).
                            let file = open_with_authopen(&self.info.raw_path)?;
                            disable_cache(file.as_raw_fd(), &self.info.raw_path)?;
                            return Ok(Box::new(MacOsWriter {
                                device_id: self.info.id.clone(),
                                raw_path: self.info.raw_path.clone(),
                                file,
                            }));
                        }
                        if raw_os == Some(libc::EPERM) {
                            return Err(HalError::FullDiskAccessRequired(
                                self.info.raw_path.clone(),
                            ));
                        }
                        return Err(HalError::PermissionDenied(self.info.raw_path.clone()));
                    }
                    let is_transient = raw_os == Some(libc::EBUSY)
                        || raw_os == Some(libc::EAGAIN)
                        || e.kind() == std::io::ErrorKind::WouldBlock;
                    last_err = Some(e);
                    if is_transient && attempt + 1 < 10 {
                        let _ = self.unmount_all();
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }
                    break;
                }
            }
        }
        Err(HalError::Io(last_err.unwrap_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::ResourceBusy,
                format!("timed out opening {} for writing", self.info.raw_path),
            )
        })))
    }

    fn open_uncached_reader(&self) -> Result<Box<dyn BlockDeviceReader>, HalError> {
        // Fallback path when opening a read-only handle directly (without single-handle transition).
        let _ = self.unmount_all();

        let mut last_err: Option<std::io::Error> = None;
        for attempt in 0..10 {
            match File::open(&self.info.raw_path) {
                Ok(file) => {
                    disable_cache(file.as_raw_fd(), &self.info.raw_path)?;
                    return Ok(Box::new(MacOsReader { file }));
                }
                Err(e) => {
                    let raw_os = e.raw_os_error();
                    if raw_os == Some(libc::EPERM) {
                        return Err(HalError::FullDiskAccessRequired(self.info.raw_path.clone()));
                    }
                    if e.kind() == std::io::ErrorKind::PermissionDenied {
                        return Err(HalError::PermissionDenied(self.info.raw_path.clone()));
                    }
                    let is_transient = raw_os == Some(libc::EBUSY)
                        || raw_os == Some(libc::EAGAIN)
                        || e.kind() == std::io::ErrorKind::WouldBlock;
                    last_err = Some(e);
                    if is_transient && attempt + 1 < 10 {
                        let _ = self.unmount_all();
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }
                    break;
                }
            }
        }
        Err(HalError::Io(last_err.unwrap_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::ResourceBusy,
                format!("timed out opening {} for verification", self.info.raw_path),
            )
        })))
    }

    fn eject(&self) -> Result<(), HalError> {
        let out = Command::new("/usr/sbin/diskutil")
            .args(["eject", &self.info.id])
            .output()
            .map_err(HalError::Io)?;
        if !out.status.success() {
            return Err(HalError::UnmountFailed {
                device: self.info.id.clone(),
                reason: combine_diskutil_output(&out),
            });
        }
        Ok(())
    }
}
