use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Maximum lifetime of a `plan_flash` confirmation token (120 seconds).
pub const TOKEN_TTL: Duration = Duration::from_secs(120);

#[derive(Debug, Clone)]
pub struct PlanConfirmation {
    pub image_sha256: String,
    pub drive_id: String,
    pub drive_size_bytes: u64,
    pub issued_at: Instant,
}

#[derive(Default)]
pub struct ConfirmTokenStore {
    inner: Mutex<HashMap<String, PlanConfirmation>>,
}

impl ConfirmTokenStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Issue a single-use confirmation token bound to `(image_sha256, drive_id, drive_size_bytes)`.
    pub fn issue(&self, image_sha256: &str, drive_id: &str, drive_size_bytes: u64) -> String {
        let now = Instant::now();
        let mut hasher = Sha256::new();
        hasher.update(image_sha256.as_bytes());
        hasher.update(b"|");
        hasher.update(drive_id.as_bytes());
        hasher.update(b"|");
        hasher.update(drive_size_bytes.to_le_bytes());
        hasher.update(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_le_bytes(),
        );
        let token = hex::encode(hasher.finalize())[..32].to_string();

        let mut map = self.inner.lock().unwrap();
        map.retain(|_, v| v.issued_at.elapsed() <= TOKEN_TTL);
        map.insert(
            token.clone(),
            PlanConfirmation {
                image_sha256: image_sha256.to_string(),
                drive_id: drive_id.to_string(),
                drive_size_bytes,
                issued_at: now,
            },
        );
        token
    }

    /// Validate and atomically consume a confirmation token.
    pub fn consume(
        &self,
        token: &str,
        expected_image_sha256: &str,
        expected_drive_id: &str,
        expected_size_bytes: u64,
    ) -> Result<(), String> {
        let mut map = self.inner.lock().unwrap();
        let Some(entry) = map.remove(token) else {
            return Err("invalid or already-consumed confirm_token; call plan_flash first".into());
        };
        if entry.issued_at.elapsed() > TOKEN_TTL {
            return Err("confirm_token expired (TTL 120s); call plan_flash again".into());
        }
        if entry.image_sha256 != expected_image_sha256
            || entry.drive_id != expected_drive_id
            || entry.drive_size_bytes != expected_size_bytes
        {
            return Err(
                "confirm_token does not match target drive ID, size, or image SHA-256".into(),
            );
        }
        Ok(())
    }
}
