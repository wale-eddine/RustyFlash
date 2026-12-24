use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Detected container or compression format of an OS image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageCompression {
    Raw,
    Gzip,
    Xz,
    Zstd,
    Bzip2,
    Zip,
}

impl ImageCompression {
    pub fn label(self) -> &'static str {
        match self {
            Self::Raw => "RAW",
            Self::Gzip => "GZIP",
            Self::Xz => "XZ",
            Self::Zstd => "ZSTD",
            Self::Bzip2 => "BZIP2",
            Self::Zip => "ZIP",
        }
    }

    pub fn is_compressed(self) -> bool {
        !matches!(self, Self::Raw)
    }
}

/// Detect compression format strictly from leading magic bytes.
pub fn detect_compression(header: &[u8]) -> ImageCompression {
    if header.len() >= 6 && header[..6] == [0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00] {
        ImageCompression::Xz
    } else if header.len() >= 4 && header[..4] == [0x28, 0xB5, 0x2F, 0xFD] {
        ImageCompression::Zstd
    } else if header.len() >= 4
        && (header[..4] == [0x50, 0x4B, 0x03, 0x04] || header[..4] == [0x50, 0x4B, 0x05, 0x06])
    {
        ImageCompression::Zip
    } else if header.len() >= 3 && header[..3] == [0x42, 0x5A, 0x68] {
        ImageCompression::Bzip2
    } else if header.len() >= 2 && header[..2] == [0x1F, 0x8B] {
        ImageCompression::Gzip
    } else {
        ImageCompression::Raw
    }
}

/// Sniff the first 16 bytes of a file to determine its compression format.
pub fn detect_compression_from_path(path: &Path) -> std::io::Result<ImageCompression> {
    let mut file = File::open(path)?;
    let mut header = [0u8; 16];
    let n = file.read(&mut header)?;
    Ok(detect_compression(&header[..n]))
}
