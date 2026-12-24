use rustyflash_core::{
    CancellationToken, EvaluatedDrive, FlashJobReport, FlashOptions, ProgressEvent, TargetStage,
    evaluate_drive_safety, flash_image_to_targets,
};
use rustyflash_format::{
    ImageInspection, PersistenceStyle, UnattendConfig, compute_file_sha256,
    generate_autounattend_xml, inspect_image,
};
use rustyflash_hal::{
    BlockDevice, BusType, FileBlockDevice, is_elevated, open_physical_device, system_enumerator,
};
use rustyflash_mcp::ipc::{ActiveJobSnapshot, publish_snapshot};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppStatus {
    Ready,
    Flashing,
    Verifying,
    Complete,
    Error,
}

impl AppStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "READY",
            Self::Flashing => "FLASHING",
            Self::Verifying => "VERIFYING",
            Self::Complete => "VERIFIED",
            Self::Error => "ATTENTION",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DriveRow {
    pub evaluated: EvaluatedDrive,
    pub selected: bool,
}

#[derive(Debug, Clone)]
pub struct PowerDrawerState {
    pub expanded: bool,
    pub verify_after_write: bool,
    pub auto_eject: bool,
    pub enable_unattend: bool,
    pub unattend: UnattendConfig,
    pub show_unattend_modal: bool,
    pub linux_persistence_mib: u64,
    pub persistence_style: PersistenceStyle,
}

impl Default for PowerDrawerState {
    fn default() -> Self {
        Self {
            expanded: false,
            verify_after_write: true,
            auto_eject: true,
            enable_unattend: false,
            unattend: UnattendConfig::default(),
            show_unattend_modal: false,
            linux_persistence_mib: 0,
            persistence_style: PersistenceStyle::DebianPersistence,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LiveTelemetry {
    pub active: bool,
    pub status: AppStatus,
    pub current_mbps: f64,
    pub peak_mbps: f64,
    pub flash_progress: f32,
    pub verify_progress: f32,
    pub sparkline: VecDeque<f64>,
    pub last_report: Option<FlashJobReport>,
    pub last_error: Option<String>,
    pub status_detail: Option<String>,
    pub failed_drives: HashMap<String, String>,
    pub per_drive: Vec<ProgressEvent>,
}

impl Default for LiveTelemetry {
    fn default() -> Self {
        Self {
            active: false,
            status: AppStatus::Ready,
            current_mbps: 0.0,
            peak_mbps: 0.0,
            flash_progress: 0.0,
            verify_progress: 0.0,
            sparkline: VecDeque::from(vec![0.0; 36]),
            last_report: None,
            last_error: None,
            status_detail: None,
            failed_drives: HashMap::new(),
            per_drive: Vec::new(),
        }
    }
}

pub struct AppViewModel {
    pub theme: ThemeMode,
    pub virtual_disk_mode: bool,
    pub mcp_connected: bool,
    pub show_locked_drives: bool,
    pub show_safety_sheet: bool,
    pub source_image: Option<ImageInspection>,
    pub source_sha256: Option<String>,
    pub drives: Vec<DriveRow>,
    pub virtual_devices: Vec<Arc<FileBlockDevice>>,
    pub power: PowerDrawerState,
    pub telemetry: Arc<Mutex<LiveTelemetry>>,
    pub cancel_token: CancellationToken,
    pub status_message: String,
    virtual_counter: usize,
}

impl Default for AppViewModel {
    fn default() -> Self {
        Self::new()
    }
}

impl AppViewModel {
    pub fn new() -> Self {
        let mut vm = Self {
            theme: ThemeMode::Dark,
            // Default OFF so plugged-in removable USB/SD drives appear immediately
            // (internal/OS disks remain hard-locked under Locked System Drives).
            virtual_disk_mode: false,
            mcp_connected: true,
            show_locked_drives: false,
            show_safety_sheet: false,
            source_image: None,
            source_sha256: None,
            drives: Vec::new(),
            virtual_devices: Vec::new(),
            power: PowerDrawerState::default(),
            telemetry: Arc::new(Mutex::new(LiveTelemetry::default())),
            cancel_token: CancellationToken::new(),
            status_message: "Select an OS image and target drive(s) to begin.".into(),
            virtual_counter: 0,
        };
        vm.refresh_host_drives();
        vm
    }

    pub fn toggle_theme(&mut self) {
        self.theme = self.theme.toggle();
    }

    pub fn toggle_virtual_mode(&mut self) {
        self.virtual_disk_mode = !self.virtual_disk_mode;
        self.refresh_host_drives();
    }

    pub fn refresh_host_drives(&mut self) {
        let req_bytes = self
            .source_image
            .as_ref()
            .and_then(|s| s.known_uncompressed_size);
        let src_path = self.source_image.as_ref().map(|s| PathBuf::from(&s.path));

        let mut rows = Vec::new();
        for vdev in &self.virtual_devices {
            let info = vdev.info();
            let safety = evaluate_drive_safety(&info, req_bytes, src_path.as_deref());
            let prev_selected = self
                .drives
                .iter()
                .find(|d| d.evaluated.drive.id == info.id)
                .map(|d| d.selected)
                .unwrap_or(true);
            rows.push(DriveRow {
                evaluated: EvaluatedDrive {
                    drive: info,
                    safety,
                },
                selected: prev_selected,
            });
        }

        if let Ok(host_drives) = system_enumerator().enumerate() {
            for drive in host_drives {
                let safety = evaluate_drive_safety(&drive, req_bytes, src_path.as_deref());
                let prev_selected = self
                    .drives
                    .iter()
                    .find(|d| d.evaluated.drive.id == drive.id)
                    .map(|d| d.selected)
                    .unwrap_or(false);
                rows.push(DriveRow {
                    evaluated: EvaluatedDrive { drive, safety },
                    selected: prev_selected,
                });
            }
        }
        self.drives = rows;
    }

    pub fn add_virtual_disk(&mut self, size_mib: u64) -> anyhow::Result<String> {
        self.virtual_counter += 1;
        let idx = self.virtual_counter;
        let dir = std::env::temp_dir().join("rustyflash-virtual-disks");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("virtual_usb_{idx}.img"));
        let dev = Arc::new(FileBlockDevice::create(
            &path,
            format!("Virtual USB #{idx} ({size_mib} MiB)"),
            size_mib.saturating_mul(1024 * 1024),
        )?);
        let id = dev.info().id;
        self.virtual_devices.push(dev);
        self.refresh_host_drives();
        self.status_message = format!("Added safe virtual disk #{idx} ({size_mib} MiB).");
        Ok(id)
    }

    pub fn select_image(&mut self, path: &Path) -> anyhow::Result<()> {
        let info = inspect_image(path)?;
        let sha256 = compute_file_sha256(path)?;
        self.status_message = format!(
            "Loaded {} ({}, {:?})",
            info.file_name,
            info.compression.label(),
            info.partition_table
        );
        self.source_image = Some(info);
        self.source_sha256 = Some(sha256);
        self.refresh_host_drives();
        Ok(())
    }

    pub fn toggle_drive_selection(&mut self, drive_id: &str) {
        if let Some(row) = self
            .drives
            .iter_mut()
            .find(|r| r.evaluated.drive.id == drive_id)
            && row.evaluated.safety.is_eligible()
        {
            row.selected = !row.selected;
        }
    }

    pub fn selected_eligible_drives(&self) -> Vec<&DriveRow> {
        self.drives
            .iter()
            .filter(|r| r.selected && r.evaluated.safety.is_eligible())
            .collect()
    }

    pub fn has_selected_physical_drive(&self) -> bool {
        self.selected_eligible_drives()
            .iter()
            .any(|r| r.evaluated.drive.bus_type != BusType::Virtual)
    }

    pub fn needs_macos_elevation(&self) -> bool {
        cfg!(target_os = "macos") && !is_elevated() && self.has_selected_physical_drive()
    }

    pub fn eligible_drives(&self) -> Vec<&DriveRow> {
        self.drives
            .iter()
            .filter(|r| {
                r.evaluated.safety.is_eligible()
                    && (!self.virtual_disk_mode || r.evaluated.drive.bus_type == BusType::Virtual)
            })
            .collect()
    }

    pub fn blocked_drives(&self) -> Vec<&DriveRow> {
        self.drives
            .iter()
            .filter(|r| r.evaluated.safety.is_blocked())
            .collect()
    }

    pub fn unattend_preview_xml(&self) -> String {
        generate_autounattend_xml(&self.power.unattend)
    }

    pub fn request_flash(&mut self) -> Result<bool, String> {
        if self.source_image.is_none() {
            return Err("Select a source OS image first.".into());
        }
        let selected = self.selected_eligible_drives();
        if selected.is_empty() {
            return Err("Select at least one eligible target drive.".into());
        }
        if self.has_selected_physical_drive() && !self.show_safety_sheet {
            self.show_safety_sheet = true;
            return Ok(false);
        }
        self.show_safety_sheet = false;
        self.launch_flash_job()?;
        Ok(true)
    }

    pub fn confirm_and_flash(&mut self) -> Result<(), String> {
        self.show_safety_sheet = false;
        self.launch_flash_job()
    }

    fn launch_flash_job(&mut self) -> Result<(), String> {
        let Some(ref src) = self.source_image else {
            return Err("No source image selected.".into());
        };
        let image_path = PathBuf::from(&src.path);
        let src_file_name = src.file_name.clone();

        let selected_rows: Vec<DriveRow> = self
            .selected_eligible_drives()
            .into_iter()
            .cloned()
            .collect();
        if selected_rows.is_empty() {
            return Err("No eligible target drives selected.".into());
        }

        let options = FlashOptions {
            verify_after_write: self.power.verify_after_write,
            auto_eject: self.power.auto_eject,
            unattend: self
                .power
                .enable_unattend
                .then(|| self.power.unattend.clone()),
            linux_persistence_mib: self.power.linux_persistence_mib,
            persistence_style: self.power.persistence_style,
            ..Default::default()
        };

        // Run directly in-process for both virtual and physical targets.
        // On macOS, `MacOsBlockDevice::open_writer` uses `/usr/libexec/authopen` (native Touch ID)
        // to receive an authorized `O_RDWR` FD and keeps it open across Write + Cold SHA-256 Verify.
        let mut targets: Vec<Arc<dyn BlockDevice>> = Vec::new();
        for row in &selected_rows {
            let id = &row.evaluated.drive.id;
            if let Some(vdev) = self.virtual_devices.iter().find(|v| v.info().id == *id) {
                targets.push(Arc::clone(vdev) as Arc<dyn BlockDevice>);
            } else {
                let phys =
                    open_physical_device(row.evaluated.drive.clone()).map_err(|e| e.to_string())?;
                targets.push(Arc::from(phys));
            }
        }

        self.cancel_token = CancellationToken::new();
        let cancel = self.cancel_token.clone();
        let telemetry = Arc::clone(&self.telemetry);
        let needs_touch_id = self.needs_macos_elevation();
        {
            let mut t = telemetry.lock().unwrap();
            t.active = true;
            t.status = AppStatus::Flashing;
            t.current_mbps = 0.0;
            t.peak_mbps = 0.0;
            t.flash_progress = 0.0;
            t.verify_progress = 0.0;
            t.sparkline = VecDeque::from(vec![0.0; 36]);
            t.last_error = None;
            t.status_detail = Some(if needs_touch_id {
                format!("Authorizing Touch ID & flashing {}...", src_file_name)
            } else {
                format!(
                    "Flashing {} to {} target(s)...",
                    src_file_name,
                    targets.len()
                )
            });
            t.failed_drives.clear();
            t.last_report = None;
            t.per_drive.clear();
        }
        self.status_message = format!(
            "Flashing {} to {} target(s)...",
            src_file_name,
            targets.len()
        );

        let verify_enabled = options.verify_after_write;
        let cb_telemetry = Arc::clone(&telemetry);
        std::thread::spawn(move || {
            let res = flash_image_to_targets(&image_path, targets, options, cancel, move |ev| {
                let mut t = cb_telemetry.lock().unwrap();
                let mbps = ev.bytes_per_sec / (1024.0 * 1024.0);
                t.current_mbps = mbps;
                if mbps > t.peak_mbps {
                    t.peak_mbps = mbps;
                }
                if t.sparkline.len() >= 36 {
                    t.sparkline.pop_front();
                }
                t.sparkline.push_back(mbps);
                if let Some(total) = ev.total_bytes
                    && total > 0
                {
                    match ev.stage {
                        TargetStage::Preparing => {
                            t.status = AppStatus::Flashing;
                            t.status_detail = Some(format!("Preparing {}...", ev.drive_id));
                        }
                        TargetStage::Flashing | TargetStage::Flushing => {
                            t.status = AppStatus::Flashing;
                            t.flash_progress =
                                (ev.bytes_written as f32 / total as f32).clamp(0.0, 1.0);
                            t.status_detail =
                                Some(format!("Flashing {} ({:.1} MB/s)...", ev.drive_id, mbps));
                        }
                        TargetStage::Verifying => {
                            t.status = AppStatus::Verifying;
                            t.flash_progress = 1.0;
                            t.verify_progress =
                                (ev.bytes_verified as f32 / total as f32).clamp(0.0, 1.0);
                            t.status_detail =
                                Some(format!("Verifying {} ({:.1} MB/s)...", ev.drive_id, mbps));
                        }
                        TargetStage::Ejecting => {
                            t.status_detail = Some(format!("Ejecting {}...", ev.drive_id));
                        }
                        _ => {}
                    }
                }
                if let Some(existing) = t.per_drive.iter_mut().find(|p| p.drive_id == ev.drive_id) {
                    *existing = ev;
                } else {
                    t.per_drive.push(ev);
                }
            });

            let mut t = telemetry.lock().unwrap();
            t.active = false;
            match res {
                Ok(report) => apply_flash_report(&mut t, report, verify_enabled),
                Err(err) => {
                    let msg = err.to_string();
                    t.status = AppStatus::Error;
                    t.last_error = Some(msg.clone());
                    t.status_detail = Some(format!("Error: {msg}"));
                    publish_snapshot(&ActiveJobSnapshot {
                        active: false,
                        stage: "failed".into(),
                        last_error: Some(msg),
                        ..Default::default()
                    });
                }
            }
        });

        Ok(())
    }

    pub fn cancel_flash(&mut self) {
        self.cancel_token.cancel();
        self.status_message = "Cancellation requested...".into();
    }

    pub fn eject_all(&mut self) {
        let mut virtual_count = 0usize;
        for vdev in &self.virtual_devices {
            if vdev.eject().is_ok() {
                virtual_count += 1;
            }
        }
        let mut phys_count = 0usize;
        for row in self.selected_eligible_drives() {
            if row.evaluated.drive.bus_type != BusType::Virtual
                && let Ok(dev) = open_physical_device(row.evaluated.drive.clone())
                && dev.eject().is_ok()
            {
                phys_count += 1;
            }
        }
        self.status_message =
            format!("Ejected {virtual_count} virtual and {phys_count} physical target(s).");
    }
}

/// Apply a completed `FlashJobReport` to `LiveTelemetry` without faking 100% progress on failure.
fn apply_flash_report(t: &mut LiveTelemetry, report: FlashJobReport, verify_enabled: bool) {
    if report.all_succeeded() {
        t.flash_progress = 1.0;
        t.verify_progress = if verify_enabled { 1.0 } else { 0.0 };
        t.status = AppStatus::Complete;
        t.last_error = None;
        t.failed_drives.clear();
        t.status_detail = Some(format!(
            "Verified {} target(s) ({}) — SHA-256 {}",
            report.succeeded_count(),
            format_bytes(report.uncompressed_bytes),
            &report.source_sha256[..report.source_sha256.len().min(12)]
        ));
    } else {
        t.status = AppStatus::Error;
        t.failed_drives.clear();

        let mut first_error: Option<String> = None;
        let mut min_write_frac = 1.0f32;
        let mut min_verify_frac = 1.0f32;
        let denom = report.uncompressed_bytes.max(1) as f32;

        for target in &report.targets {
            let wf = (target.bytes_written as f32 / denom).clamp(0.0, 1.0);
            if wf < min_write_frac {
                min_write_frac = wf;
            }
            let vf = (target.bytes_verified as f32 / denom).clamp(0.0, 1.0);
            if vf < min_verify_frac {
                min_verify_frac = vf;
            }
            if target.stage != TargetStage::Completed {
                let reason = target
                    .error
                    .clone()
                    .unwrap_or_else(|| format!("target ended in {:?}", target.stage));
                if first_error.is_none() {
                    first_error = Some(format!("{}: {}", target.drive_id, reason));
                }
                t.failed_drives.insert(target.drive_id.clone(), reason);
            }
        }

        // Preserve true progress; never jump to 100% when a write fails early.
        if report.uncompressed_bytes > 0 {
            t.flash_progress = min_write_frac;
            t.verify_progress = if verify_enabled { min_verify_frac } else { 0.0 };
        }
        let summary_err = first_error.unwrap_or_else(|| {
            if report.cancelled {
                "Flash operation cancelled.".to_string()
            } else {
                "One or more target drives failed.".to_string()
            }
        });
        t.last_error = Some(summary_err.clone());
        t.status_detail = Some(format!("Failed: {summary_err}"));
    }

    publish_snapshot(&ActiveJobSnapshot {
        active: false,
        source_path: Some(report.source_path.clone()),
        targets: report.targets.iter().map(|x| x.drive_id.clone()).collect(),
        stage: if report.all_succeeded() {
            "completed".into()
        } else {
            "failed".into()
        },
        bytes_written: report.uncompressed_bytes,
        bytes_verified: report
            .targets
            .first()
            .map(|x| x.bytes_verified)
            .unwrap_or(0),
        last_sha256: Some(report.source_sha256.clone()),
        last_error: t.last_error.clone(),
    });
    t.last_report = Some(report);
}

/// Detect whether an error message indicates macOS TCC `EPERM` (Full Disk Access required).
pub fn is_full_disk_access_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("full disk access")
        || lower.contains("operation not permitted")
        || lower.contains("os error 1)")
}

/// Open macOS System Settings -> Privacy & Security -> Full Disk Access.
pub fn open_macos_privacy_settings() {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
            .spawn();
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const KIB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyflash_core::TargetFlashResult;
    use rustyflash_hal::DriveInfo;

    #[test]
    fn view_model_virtual_disk_and_theme_toggles() {
        let mut vm = AppViewModel::new();
        assert_eq!(vm.theme, ThemeMode::Dark);
        assert!(
            !vm.virtual_disk_mode,
            "Virtual Disk Mode should default to OFF on launch"
        );
        vm.toggle_theme();
        assert_eq!(vm.theme, ThemeMode::Light);

        let id = vm.add_virtual_disk(16).unwrap();
        assert!(
            vm.eligible_drives()
                .iter()
                .any(|d| d.evaluated.drive.id == id)
        );
        assert!(vm.unattend_preview_xml().contains("BypassTPMCheck"));
    }

    #[test]
    fn view_model_enforces_safety_sheet_for_physical_drive_and_blocks_system_disk() {
        let mut vm = AppViewModel::new();
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/generated/golden_boot.img");
        if !fixture.exists() {
            return;
        }
        vm.select_image(&fixture).unwrap();

        let sys_drive = DriveInfo {
            id: "/dev/disk0".into(),
            raw_path: "/dev/rdisk0".into(),
            display_name: "Apple Internal SSD".into(),
            size_bytes: 512 * 1024 * 1024 * 1024,
            logical_block_size: 4096,
            physical_block_size: 4096,
            bus_type: BusType::AppleFabric,
            is_removable: false,
            is_system_disk: true,
            is_apfs_synthesized: false,
            is_read_only: false,
            mount_points: vec!["/".into()],
            partition_count: 3,
        };
        let usb_drive = DriveInfo {
            id: "/dev/disk9".into(),
            raw_path: "/dev/rdisk9".into(),
            display_name: "External USB 32G".into(),
            size_bytes: 32 * 1024 * 1024 * 1024,
            logical_block_size: 512,
            physical_block_size: 4096,
            bus_type: BusType::Usb,
            is_removable: true,
            is_system_disk: false,
            is_apfs_synthesized: false,
            is_read_only: false,
            mount_points: vec![],
            partition_count: 1,
        };

        vm.drives = vec![
            DriveRow {
                evaluated: EvaluatedDrive {
                    safety: evaluate_drive_safety(&sys_drive, None, None),
                    drive: sys_drive,
                },
                selected: false,
            },
            DriveRow {
                evaluated: EvaluatedDrive {
                    safety: evaluate_drive_safety(&usb_drive, None, None),
                    drive: usb_drive,
                },
                selected: false,
            },
        ];

        // Default Virtual Disk Mode OFF exposes the eligible physical USB drive immediately
        assert_eq!(vm.eligible_drives().len(), 1);

        // Switching Virtual Disk Mode ON hides physical USB drives
        vm.virtual_disk_mode = true;
        assert!(vm.eligible_drives().is_empty());

        // Switching back OFF exposes it again
        vm.virtual_disk_mode = false;
        assert_eq!(vm.eligible_drives().len(), 1);

        // Attempting to select blocked system drive must be ignored
        vm.toggle_drive_selection("/dev/disk0");
        assert!(vm.selected_eligible_drives().is_empty());

        // Selecting physical USB must trigger high-friction safety confirmation sheet
        vm.toggle_drive_selection("/dev/disk9");
        let started = vm.request_flash().unwrap();
        assert!(!started);
        assert!(vm.show_safety_sheet);
    }

    #[test]
    fn failed_report_preserves_true_progress_and_records_drive_error() {
        let mut tel = LiveTelemetry::default();
        let report = FlashJobReport {
            source_path: "/tmp/os.iso".into(),
            uncompressed_bytes: 1000,
            source_sha256: "deadbeef".into(),
            source_blake3: "cafebabe".into(),
            elapsed_ms: 500,
            cancelled: false,
            targets: vec![TargetFlashResult {
                drive_id: "/dev/disk4".into(),
                display_name: "USB Drive".into(),
                stage: TargetStage::Failed,
                bytes_written: 250,
                bytes_verified: 0,
                verified_sha256: None,
                persistence_plan: None,
                ejected: false,
                elapsed_ms: 500,
                avg_bytes_per_sec: 500.0,
                error: Some("Permission denied: /dev/rdisk4".into()),
            }],
        };
        apply_flash_report(&mut tel, report, true);
        assert_eq!(tel.status, AppStatus::Error);
        assert!((tel.flash_progress - 0.25).abs() < 0.001);
        assert_eq!(tel.verify_progress, 0.0);
        assert!(
            tel.last_error
                .as_deref()
                .unwrap()
                .contains("Permission denied")
        );
        assert!(tel.failed_drives.contains_key("/dev/disk4"));
    }

    #[test]
    fn detects_macos_full_disk_access_errors() {
        assert!(is_full_disk_access_error(
            "/dev/disk4: open failed: macOS blocked raw disk access on /dev/rdisk4 (Full Disk Access required)"
        ));
        assert!(is_full_disk_access_error(
            "Operation not permitted (os error 1)"
        ));
        assert!(!is_full_disk_access_error(
            "Authorization cancelled by user"
        ));
    }

    #[test]
    fn view_model_end_to_end_virtual_flash_completes_and_verifies() {
        let mut vm = AppViewModel::new();
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/generated/golden_boot.img.zst");
        if !fixture.exists() {
            return;
        }
        vm.select_image(&fixture).unwrap();
        vm.add_virtual_disk(8).unwrap();
        let started = vm.request_flash().unwrap();
        assert!(started);

        for _ in 0..200 {
            if !vm.telemetry.lock().unwrap().active {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }

        let t = vm.telemetry.lock().unwrap();
        assert_eq!(t.status, AppStatus::Complete);
        assert!(t.last_report.as_ref().unwrap().all_succeeded());
    }
}
