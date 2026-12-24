use serde::{Deserialize, Serialize};

pub const PERSISTENCE_CONF_CONTENT: &str = "/ union\n";
const ONE_MIB: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersistenceStyle {
    CasperRw,
    DebianPersistence,
}

impl PersistenceStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::CasperRw => "casper-rw",
            Self::DebianPersistence => "persistence",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistencePlan {
    pub label: String,
    pub filesystem: String,
    pub start_offset_bytes: u64,
    pub size_bytes: u64,
    pub start_lba: u64,
    pub sector_count: u64,
    pub persistence_conf: Option<String>,
}

/// Compute an aligned Linux Live persistence partition in the unallocated tail
/// space after a raw hybrid ISO image. Returns `None` if persistence is 0 or
/// does not fit.
pub fn plan_linux_persistence(
    image_size_bytes: u64,
    target_size_bytes: u64,
    requested_mib: u64,
    style: PersistenceStyle,
) -> Option<PersistencePlan> {
    if requested_mib == 0 {
        return None;
    }
    // Align start offset up to a 1 MiB boundary after the image payload.
    let start_offset_bytes = image_size_bytes.div_ceil(ONE_MIB) * ONE_MIB;
    let requested_bytes = requested_mib.saturating_mul(ONE_MIB);
    if start_offset_bytes.checked_add(requested_bytes)? > target_size_bytes {
        return None;
    }
    let persistence_conf = match style {
        PersistenceStyle::DebianPersistence => Some(PERSISTENCE_CONF_CONTENT.to_string()),
        PersistenceStyle::CasperRw => None,
    };
    Some(PersistencePlan {
        label: style.label().to_string(),
        filesystem: "ext4".to_string(),
        start_offset_bytes,
        size_bytes: requested_bytes,
        start_lba: start_offset_bytes / 512,
        sector_count: requested_bytes / 512,
        persistence_conf,
    })
}
