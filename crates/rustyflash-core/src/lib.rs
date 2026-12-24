#![forbid(unsafe_code)]

//! Core streaming flash pipeline, drive safety evaluator, checksum verification,
//! and zero-copy multi-drive fan-out scheduler.

pub mod pipeline;
pub mod safety;

pub use pipeline::{
    CancellationToken, DEFAULT_CHUNK_SIZE, FlashError, FlashJobReport, FlashOptions, ProgressEvent,
    TargetFlashResult, TargetStage, flash_image_to_targets,
};
pub use safety::{
    BlockReason, EvaluatedDrive, LARGE_DRIVE_WARNING_BYTES, SafetyStatus, SoftWarning,
    evaluate_drive_safety,
};

#[cfg(test)]
mod tests {
    use super::*;
    use rustyflash_hal::{BusType, DriveInfo, FaultInjection, FileBlockDevice};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Instant;

    fn fixture_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/generated")
    }

    #[test]
    fn safety_evaluator_enforces_hard_blocks_and_soft_warnings() {
        let base_usb = DriveInfo {
            id: "/dev/disk4".into(),
            raw_path: "/dev/rdisk4".into(),
            display_name: "USB Drive".into(),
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
        assert!(evaluate_drive_safety(&base_usb, Some(4 * 1024 * 1024), None).is_eligible());

        // Hard block: system drive
        let mut sys = base_usb.clone();
        sys.is_system_disk = true;
        assert!(evaluate_drive_safety(&sys, None, None).is_blocked());

        // Hard block: APFS synthesized
        let mut apfs = base_usb.clone();
        apfs.is_apfs_synthesized = true;
        assert!(evaluate_drive_safety(&apfs, None, None).is_blocked());

        // Hard block: internal non-removable NVMe
        let mut nvme = base_usb.clone();
        nvme.bus_type = BusType::Nvme;
        nvme.is_removable = false;
        assert!(evaluate_drive_safety(&nvme, None, None).is_blocked());

        // Hard block: read-only
        let mut ro = base_usb.clone();
        ro.is_read_only = true;
        assert!(evaluate_drive_safety(&ro, None, None).is_blocked());

        // Hard block: undersized
        assert!(evaluate_drive_safety(&base_usb, Some(64 * 1024 * 1024 * 1024), None).is_blocked());

        // Soft warnings: >= 256 GiB & multi-partition
        let mut large = base_usb.clone();
        large.size_bytes = 512 * 1024 * 1024 * 1024;
        large.partition_count = 3;
        match evaluate_drive_safety(&large, None, None) {
            SafetyStatus::Eligible { warnings } => {
                assert!(
                    warnings
                        .iter()
                        .any(|w| matches!(w, SoftWarning::LargeDrive { .. }))
                );
                assert!(
                    warnings
                        .iter()
                        .any(|w| matches!(w, SoftWarning::MultiPartition { count: 3 }))
                );
            }
            SafetyStatus::Blocked { .. } => panic!("expected eligible with warnings"),
        }
    }

    #[test]
    fn all_five_compression_formats_flash_identical_verified_bytes() {
        let dir = fixture_dir();
        let raw_path = dir.join("golden_boot.img");
        if !raw_path.exists() {
            return;
        }
        let expected_raw = std::fs::read(&raw_path).unwrap();
        let variants = [
            "golden_boot.img",
            "golden_boot.img.gz",
            "golden_boot.img.xz",
            "golden_boot.img.zst",
            "golden_boot.img.bz2",
            "golden_boot.img.zip",
        ];

        let tmp = tempfile::tempdir().unwrap();
        let mut baseline_sha: Option<String> = None;

        for name in variants {
            let src = dir.join(name);
            let target_path = tmp.path().join(format!("out_{name}.bin"));
            let dev = Arc::new(
                FileBlockDevice::create(&target_path, format!("Virtual {name}"), 8 * 1024 * 1024)
                    .unwrap(),
            );
            let report = flash_image_to_targets(
                &src,
                vec![dev],
                FlashOptions {
                    verify_after_write: true,
                    auto_eject: true,
                    ..Default::default()
                },
                CancellationToken::new(),
                |_| {},
            )
            .unwrap();

            assert!(report.all_succeeded(), "variant {name} failed: {report:?}");
            assert_eq!(report.uncompressed_bytes, expected_raw.len() as u64);
            assert_eq!(
                report.targets[0].verified_sha256.as_deref(),
                Some(report.source_sha256.as_str())
            );
            assert!(report.targets[0].ejected);

            if let Some(ref base) = baseline_sha {
                assert_eq!(base, &report.source_sha256, "SHA-256 mismatch for {name}");
            } else {
                baseline_sha = Some(report.source_sha256.clone());
            }

            let flashed = std::fs::read(&target_path).unwrap();
            assert_eq!(&flashed[..expected_raw.len()], expected_raw.as_slice());
        }
    }

    #[test]
    fn three_target_fanout_isolates_mid_flash_disconnect_on_target_two() {
        let dir = fixture_dir();
        let src = dir.join("golden_boot.img.zst");
        if !src.exists() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let t1 = Arc::new(
            FileBlockDevice::create(tmp.path().join("t1.img"), "Target 1", 8 * 1024 * 1024)
                .unwrap(),
        );
        let t2 = Arc::new(
            FileBlockDevice::create(
                tmp.path().join("t2.img"),
                "Target 2 (Faulty)",
                8 * 1024 * 1024,
            )
            .unwrap()
            .with_faults(FaultInjection {
                fail_write_after_bytes: Some(512 * 1024),
                ..Default::default()
            }),
        );
        let t3 = Arc::new(
            FileBlockDevice::create(tmp.path().join("t3.img"), "Target 3", 8 * 1024 * 1024)
                .unwrap(),
        );

        let report = flash_image_to_targets(
            &src,
            vec![t1, t2, t3],
            FlashOptions {
                chunk_size: 256 * 1024,
                verify_after_write: true,
                ..Default::default()
            },
            CancellationToken::new(),
            |_| {},
        )
        .unwrap();

        assert_eq!(report.succeeded_count(), 2);
        assert_eq!(report.targets[0].stage, TargetStage::Completed);
        assert_eq!(report.targets[1].stage, TargetStage::Failed);
        assert_eq!(report.targets[2].stage, TargetStage::Completed);
    }

    #[test]
    fn single_byte_corruption_caught_by_readback_verification() {
        let dir = fixture_dir();
        let src = dir.join("golden_boot.img");
        if !src.exists() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let faulty = Arc::new(
            FileBlockDevice::create(
                tmp.path().join("corrupt.img"),
                "Corrupt USB",
                8 * 1024 * 1024,
            )
            .unwrap()
            .with_faults(FaultInjection {
                corrupt_read_byte_at: Some(1_048_576 + 7),
                ..Default::default()
            }),
        );

        let report = flash_image_to_targets(
            &src,
            vec![faulty],
            FlashOptions::default(),
            CancellationToken::new(),
            |_| {},
        )
        .unwrap();

        assert!(!report.all_succeeded());
        assert_eq!(report.targets[0].stage, TargetStage::Failed);
        assert!(
            report.targets[0]
                .error
                .as_deref()
                .unwrap_or("")
                .contains("read-back verification mismatch")
        );
    }

    #[test]
    fn cooperative_cancellation_completes_under_250ms() {
        let dir = fixture_dir();
        let src = dir.join("golden_boot.img");
        if !src.exists() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let slow = Arc::new(
            FileBlockDevice::create(tmp.path().join("slow.img"), "Slow USB", 8 * 1024 * 1024)
                .unwrap()
                .with_faults(FaultInjection {
                    write_delay_ms: 15,
                    ..Default::default()
                }),
        );
        let cancel = CancellationToken::new();
        let cancel_trigger = cancel.clone();
        let trigger_time = Arc::new(std::sync::Mutex::new(None::<Instant>));
        let trigger_clone = Arc::clone(&trigger_time);

        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            *trigger_clone.lock().unwrap() = Some(Instant::now());
            cancel_trigger.cancel();
        });

        let report = flash_image_to_targets(
            &src,
            vec![slow],
            FlashOptions {
                chunk_size: 64 * 1024,
                verify_after_write: true,
                ..Default::default()
            },
            cancel,
            |_| {},
        )
        .unwrap();

        let elapsed_since_cancel = trigger_time
            .lock()
            .unwrap()
            .map(|t| t.elapsed().as_millis())
            .unwrap_or(0);
        assert!(report.cancelled);
        assert!(
            elapsed_since_cancel < 250,
            "cancellation took {elapsed_since_cancel} ms (>= 250 ms SLA)"
        );
    }

    #[test]
    fn non_sector_aligned_image_flashes_and_verifies_exact_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let src_path = tmp.path().join("unaligned.iso");
        // 1_123_457 bytes is neither 1 MiB nor 4 KiB nor 512 B aligned.
        let payload: Vec<u8> = (0..1_123_457usize)
            .map(|i| ((i * 31 + 17) & 0xFF) as u8)
            .collect();
        std::fs::write(&src_path, &payload).unwrap();

        let target_path = tmp.path().join("target_usb.img");
        let dev = Arc::new(
            FileBlockDevice::create(&target_path, "Virtual USB", 4 * 1024 * 1024).unwrap(),
        );

        let report = flash_image_to_targets(
            &src_path,
            vec![dev],
            FlashOptions {
                verify_after_write: true,
                auto_eject: true,
                ..Default::default()
            },
            CancellationToken::new(),
            |_| {},
        )
        .unwrap();

        assert!(
            report.all_succeeded(),
            "unaligned ISO flash/verify failed: {report:?}"
        );
        assert_eq!(report.uncompressed_bytes, payload.len() as u64);
        assert_eq!(
            report.targets[0].verified_sha256.as_deref(),
            Some(report.source_sha256.as_str())
        );
        assert_eq!(report.targets[0].bytes_verified, payload.len() as u64);
    }
}
