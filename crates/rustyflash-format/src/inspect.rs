use crate::magic::ImageCompression;
use crate::stream::{FormatError, StreamingImage};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartitionTableKind {
    Mbr,
    Gpt,
    HybridMbrGpt,
    Iso9660,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MbrPartition {
    pub index: u8,
    pub bootable: bool,
    pub partition_type: u8,
    pub start_lba: u32,
    pub sector_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageInspection {
    pub path: String,
    pub file_name: String,
    pub compression: ImageCompression,
    pub compressed_size: u64,
    pub known_uncompressed_size: Option<u64>,
    pub partition_table: PartitionTableKind,
    pub has_mbr_signature: bool,
    pub has_gpt_header: bool,
    pub has_iso9660: bool,
    pub has_el_torito: bool,
    pub volume_label: Option<String>,
    pub mbr_partitions: Vec<MbrPartition>,
    pub bootable: bool,
}

/// Inspect the leading 64 KiB of an image stream (raw or compressed) to extract
/// partition table, ISO-9660 / El Torito, and bootability metadata.
pub fn inspect_image(path: &Path) -> Result<ImageInspection, FormatError> {
    let mut stream = StreamingImage::open(path)?;
    let mut header = vec![0u8; 64 * 1024];
    let mut filled = 0usize;
    while filled < header.len() {
        let n = stream.read(&mut header[filled..])?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    let slice = &header[..filled];

    let has_mbr_signature = slice.len() >= 512 && slice[510] == 0x55 && slice[511] == 0xAA;
    let mut mbr_partitions = Vec::new();
    let mut any_bootable_mbr = false;
    if has_mbr_signature {
        for idx in 0..4usize {
            let off = 446 + idx * 16;
            let status = slice[off];
            let ptype = slice[off + 4];
            let start_lba = u32::from_le_bytes([
                slice[off + 8],
                slice[off + 9],
                slice[off + 10],
                slice[off + 11],
            ]);
            let sector_count = u32::from_le_bytes([
                slice[off + 12],
                slice[off + 13],
                slice[off + 14],
                slice[off + 15],
            ]);
            if ptype != 0 && sector_count > 0 {
                let bootable = status == 0x80;
                if bootable {
                    any_bootable_mbr = true;
                }
                mbr_partitions.push(MbrPartition {
                    index: (idx + 1) as u8,
                    bootable,
                    partition_type: ptype,
                    start_lba,
                    sector_count,
                });
            }
        }
    }

    let has_gpt_header = slice.len() >= 520 && &slice[512..520] == b"EFI PART";

    // ISO-9660 Primary Volume Descriptor sits at sector 16 (byte offset 32768).
    let has_iso9660 =
        slice.len() >= 32768 + 6 && slice[32768] == 0x01 && &slice[32769..32774] == b"CD001";

    let volume_label = if has_iso9660 && slice.len() >= 32768 + 72 {
        let raw = &slice[32768 + 40..32768 + 72];
        let label = String::from_utf8_lossy(raw).trim().to_string();
        if label.is_empty() { None } else { Some(label) }
    } else {
        None
    };

    // El Torito Boot Record Volume Descriptor at sector 17 (offset 34816).
    let has_el_torito = slice.len() >= 34816 + 30
        && slice[34816] == 0x00
        && &slice[34817..34822] == b"CD001"
        && &slice[34823..34846] == b"EL TORITO SPECIFICATION";

    let partition_table = match (has_mbr_signature, has_gpt_header, has_iso9660) {
        (true, true, _) => PartitionTableKind::HybridMbrGpt,
        (false, true, _) => PartitionTableKind::Gpt,
        (true, false, _) => PartitionTableKind::Mbr,
        (false, false, true) => PartitionTableKind::Iso9660,
        (false, false, false) => PartitionTableKind::Unknown,
    };

    let bootable = any_bootable_mbr || has_gpt_header || has_el_torito;
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());

    Ok(ImageInspection {
        path: path.display().to_string(),
        file_name,
        compression: stream.compression,
        compressed_size: stream.compressed_size,
        known_uncompressed_size: stream.known_uncompressed_size,
        partition_table,
        has_mbr_signature,
        has_gpt_header,
        has_iso9660,
        has_el_torito,
        volume_label,
        mbr_partitions,
        bootable,
    })
}
