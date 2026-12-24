use crate::stream::FormatError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksumEntry {
    pub sha256: String,
    pub file_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksumVerification {
    pub file_name: String,
    pub actual_sha256: String,
    pub expected_sha256: Option<String>,
    pub matched: bool,
}

/// Parse a GNU coreutils `SHA256SUMS` text manifest into structured entries.
pub fn parse_sha256sums(contents: &str) -> Vec<ChecksumEntry> {
    let mut entries = Vec::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(rest) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let file_name = rest.trim().trim_start_matches('*').to_string();
        if !file_name.is_empty() {
            entries.push(ChecksumEntry {
                sha256: hash.to_ascii_lowercase(),
                file_name,
            });
        }
    }
    entries
}

/// Compute the SHA-256 hex digest of a file on disk using streaming reads.
pub fn compute_file_sha256(path: &Path) -> Result<String, FormatError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Verify a file against either an explicit expected SHA-256 hex string or a
/// `SHA256SUMS` manifest file.
pub fn verify_file_checksum(
    path: &Path,
    expected_sha256: Option<&str>,
    sha256sums_path: Option<&Path>,
) -> Result<ChecksumVerification, FormatError> {
    let actual = compute_file_sha256(path)?;
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());

    let expected = if let Some(exp) = expected_sha256 {
        Some(exp.trim().to_ascii_lowercase())
    } else if let Some(sums_path) = sha256sums_path {
        let text = std::fs::read_to_string(sums_path)?;
        let entries = parse_sha256sums(&text);
        entries
            .into_iter()
            .find(|e| {
                e.file_name == file_name
                    || Path::new(&e.file_name)
                        .file_name()
                        .map(|n| n.to_string_lossy() == file_name)
                        .unwrap_or(false)
            })
            .map(|e| e.sha256)
    } else {
        None
    };

    let matched = expected
        .as_deref()
        .map(|exp| exp == actual)
        .unwrap_or(false);

    Ok(ChecksumVerification {
        file_name,
        actual_sha256: actual,
        expected_sha256: expected,
        matched,
    })
}
