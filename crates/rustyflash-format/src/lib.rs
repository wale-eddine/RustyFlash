#![forbid(unsafe_code)]

//! Clean-room image format detection, streaming decompression, partition/ISO
//! inspection, Windows 11 `autounattend.xml` generation, and Linux persistence
//! layout helpers.

pub mod checksum;
pub mod inspect;
pub mod magic;
pub mod persistence;
pub mod stream;
pub mod unattend;

pub use checksum::{
    ChecksumEntry, ChecksumVerification, compute_file_sha256, parse_sha256sums,
    verify_file_checksum,
};
pub use inspect::{ImageInspection, MbrPartition, PartitionTableKind, inspect_image};
pub use magic::{ImageCompression, detect_compression, detect_compression_from_path};
pub use persistence::{
    PERSISTENCE_CONF_CONTENT, PersistencePlan, PersistenceStyle, plan_linux_persistence,
};
pub use stream::{FormatError, StreamingImage};
pub use unattend::{UnattendConfig, escape_xml, generate_autounattend_xml};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/generated")
    }

    #[test]
    fn magic_bytes_detect_all_formats() {
        assert_eq!(
            detect_compression(&[0x1F, 0x8B, 0x08]),
            ImageCompression::Gzip
        );
        assert_eq!(
            detect_compression(&[0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00]),
            ImageCompression::Xz
        );
        assert_eq!(
            detect_compression(&[0x28, 0xB5, 0x2F, 0xFD]),
            ImageCompression::Zstd
        );
        assert_eq!(
            detect_compression(&[0x42, 0x5A, 0x68]),
            ImageCompression::Bzip2
        );
        assert_eq!(
            detect_compression(&[0x50, 0x4B, 0x03, 0x04]),
            ImageCompression::Zip
        );
        assert_eq!(
            detect_compression(&[0x00, 0x01, 0x02, 0x03]),
            ImageCompression::Raw
        );
    }

    #[test]
    fn unattend_xml_matches_golden_and_escapes_special_chars() {
        let xml = generate_autounattend_xml(&UnattendConfig::default());
        let golden_path = fixture_dir().join("golden_autounattend.xml");
        if golden_path.exists() {
            let golden = std::fs::read_to_string(&golden_path).unwrap();
            assert_eq!(xml, golden);
        }

        let tricky = UnattendConfig {
            local_username: Some("a<b&c>\"'d".to_string()),
            ..UnattendConfig::default()
        };
        let escaped_xml = generate_autounattend_xml(&tricky);
        assert!(escaped_xml.contains("<Name>a&lt;b&amp;c&gt;&quot;&apos;d</Name>"));
    }

    #[test]
    fn linux_persistence_layout_aligns_to_1mib() {
        let plan = plan_linux_persistence(
            4 * 1024 * 1024 + 123,
            16 * 1024 * 1024,
            4,
            PersistenceStyle::DebianPersistence,
        )
        .expect("should fit");
        assert_eq!(plan.start_offset_bytes, 5 * 1024 * 1024);
        assert_eq!(plan.size_bytes, 4 * 1024 * 1024);
        assert_eq!(plan.label, "persistence");
        assert_eq!(plan.persistence_conf.as_deref(), Some("/ union\n"));

        assert!(
            plan_linux_persistence(
                4 * 1024 * 1024,
                6 * 1024 * 1024,
                4,
                PersistenceStyle::CasperRw
            )
            .is_none()
        );
    }

    #[test]
    fn inspect_golden_image_detects_hybrid_mbr_gpt_and_iso() {
        let img = fixture_dir().join("golden_boot.img");
        if !img.exists() {
            return;
        }
        let info = inspect_image(&img).unwrap();
        assert_eq!(info.compression, ImageCompression::Raw);
        assert_eq!(info.partition_table, PartitionTableKind::HybridMbrGpt);
        assert!(info.has_mbr_signature);
        assert!(info.has_gpt_header);
        assert!(info.has_iso9660);
        assert!(info.has_el_torito);
        assert!(info.bootable);
        assert_eq!(info.volume_label.as_deref(), Some("RUSTYFLASH_SYNTH_OS"));
    }

    #[test]
    fn sha256sums_verifies_golden_image() {
        let dir = fixture_dir();
        let img = dir.join("golden_boot.img");
        let sums = dir.join("SHA256SUMS");
        if !img.exists() || !sums.exists() {
            return;
        }
        let res = verify_file_checksum(&img, None, Some(&sums)).unwrap();
        assert!(res.matched);
        assert_eq!(
            res.expected_sha256.as_deref(),
            Some(res.actual_sha256.as_str())
        );
    }
}
