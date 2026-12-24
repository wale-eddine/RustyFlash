use crate::safety::{SafetyStatus, evaluate_drive_safety};
use rustyflash_format::{
    FormatError, PersistencePlan, PersistenceStyle, StreamingImage, UnattendConfig,
    plan_linux_persistence,
};
use rustyflash_hal::{BlockDevice, HalError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use thiserror::Error;

/// 4 MiB aligned I/O chunk size per Spec 02.
pub const DEFAULT_CHUNK_SIZE: usize = 4 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum FlashError {
    #[error("format error: {0}")]
    Format(#[from] FormatError),
    #[error("HAL error: {0}")]
    Hal(#[from] HalError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("no target devices specified")]
    NoTargets,
    #[error("target drive {device} blocked by safety policy: {reasons}")]
    BlockedDrive { device: String, reasons: String },
    #[error("read-back verification mismatch on {device}: expected {expected}, got {actual}")]
    VerificationMismatch {
        device: String,
        expected: String,
        actual: String,
    },
    #[error("flash operation cancelled")]
    Cancelled,
}

/// Lock-free cooperative cancellation handle shared across producer and workers.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetStage {
    Preparing,
    Flashing,
    Flushing,
    Verifying,
    Ejecting,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub drive_id: String,
    pub stage: TargetStage,
    pub bytes_written: u64,
    pub bytes_verified: u64,
    pub total_bytes: Option<u64>,
    pub bytes_per_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashOptions {
    pub verify_after_write: bool,
    pub auto_eject: bool,
    pub chunk_size: usize,
    pub unattend: Option<UnattendConfig>,
    pub linux_persistence_mib: u64,
    pub persistence_style: PersistenceStyle,
}

impl Default for FlashOptions {
    fn default() -> Self {
        Self {
            verify_after_write: true,
            auto_eject: false,
            chunk_size: DEFAULT_CHUNK_SIZE,
            unattend: None,
            linux_persistence_mib: 0,
            persistence_style: PersistenceStyle::DebianPersistence,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetFlashResult {
    pub drive_id: String,
    pub display_name: String,
    pub stage: TargetStage,
    pub bytes_written: u64,
    pub bytes_verified: u64,
    pub verified_sha256: Option<String>,
    pub persistence_plan: Option<PersistencePlan>,
    pub ejected: bool,
    pub elapsed_ms: u64,
    pub avg_bytes_per_sec: f64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashJobReport {
    pub source_path: String,
    pub uncompressed_bytes: u64,
    pub source_sha256: String,
    pub source_blake3: String,
    pub elapsed_ms: u64,
    pub cancelled: bool,
    pub targets: Vec<TargetFlashResult>,
}

impl FlashJobReport {
    pub fn all_succeeded(&self) -> bool {
        !self.cancelled
            && !self.targets.is_empty()
            && self
                .targets
                .iter()
                .all(|t| t.stage == TargetStage::Completed)
    }

    pub fn succeeded_count(&self) -> usize {
        self.targets
            .iter()
            .filter(|t| t.stage == TargetStage::Completed)
            .count()
    }
}

enum WorkerMsg {
    Chunk {
        offset: u64,
        data: Arc<[u8]>,
        valid_len: usize,
    },
    Finish {
        expected_sha256: String,
        total_uncompressed_bytes: u64,
    },
}

/// Stream-decompress `image_path` in a single pass and fan out zero-copy
/// `Arc<[u8]>` chunks concurrently to `1..=N` target block devices with
/// per-drive fault isolation, dual flush, and cold read-back SHA-256 verify.
pub fn flash_image_to_targets<F>(
    image_path: &Path,
    targets: Vec<Arc<dyn BlockDevice>>,
    options: FlashOptions,
    cancel: CancellationToken,
    on_progress: F,
) -> Result<FlashJobReport, FlashError>
where
    F: Fn(ProgressEvent) + Send + Sync + 'static,
{
    if targets.is_empty() {
        return Err(FlashError::NoTargets);
    }

    let mut stream = StreamingImage::open(image_path)?;
    let known_total = stream.known_uncompressed_size;
    let chunk_size = options.chunk_size.max(4096);

    // Pre-flight safety evaluation on every target before touching any descriptor.
    for dev in &targets {
        let info = dev.info();
        if let SafetyStatus::Blocked { reasons } =
            evaluate_drive_safety(&info, known_total, Some(image_path))
        {
            return Err(FlashError::BlockedDrive {
                device: info.id,
                reasons: format!("{reasons:?}"),
            });
        }
    }

    let job_start = Instant::now();
    let progress_cb = Arc::new(on_progress);

    // Spawn 1 isolated worker thread per target drive with a bounded 4-chunk channel.
    let mut senders: Vec<Option<mpsc::SyncSender<WorkerMsg>>> = Vec::with_capacity(targets.len());
    let mut handles = Vec::with_capacity(targets.len());

    for dev in targets {
        let (tx, rx) = mpsc::sync_channel::<WorkerMsg>(4);
        senders.push(Some(tx));

        let opts = options.clone();
        let cancel_clone = cancel.clone();
        let cb = Arc::clone(&progress_cb);
        let handle = std::thread::spawn(move || {
            run_target_worker(dev, rx, opts, known_total, cancel_clone, cb)
        });
        handles.push(handle);
    }

    // Producer loop: read & decompress once, hash on the fly, fan out Arc<[u8]>.
    let mut sha256 = Sha256::new();
    let mut blake3_hasher = blake3::Hasher::new();
    let mut offset = 0u64;
    let mut producer_err: Option<FlashError> = None;

    loop {
        if cancel.is_cancelled() {
            break;
        }
        let mut buf = vec![0u8; chunk_size];
        let mut filled = 0usize;
        while filled < chunk_size {
            if cancel.is_cancelled() {
                break;
            }
            match stream.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) => {
                    producer_err = Some(FlashError::Io(e));
                    break;
                }
            }
        }
        if producer_err.is_some() || cancel.is_cancelled() || filled == 0 {
            break;
        }

        let valid_bytes = &buf[..filled];
        sha256.update(valid_bytes);
        blake3_hasher.update(valid_bytes);

        buf.truncate(filled);
        let shared: Arc<[u8]> = Arc::from(buf.into_boxed_slice());

        let mut any_alive = false;
        for slot in &mut senders {
            if let Some(tx) = slot {
                let msg = WorkerMsg::Chunk {
                    offset,
                    data: Arc::clone(&shared),
                    valid_len: filled,
                };
                if tx.send(msg).is_ok() {
                    any_alive = true;
                } else {
                    // Fault isolation: target worker failed/disconnected; drop its sender
                    // and keep streaming to remaining healthy targets.
                    *slot = None;
                }
            }
        }
        offset = offset.saturating_add(filled as u64);
        if !any_alive {
            break;
        }
    }

    let source_sha256 = hex::encode(sha256.finalize());
    let source_blake3 = blake3_hasher.finalize().to_hex().to_string();

    if producer_err.is_none() && !cancel.is_cancelled() {
        for slot in &mut senders {
            if let Some(tx) = slot.take() {
                let _ = tx.send(WorkerMsg::Finish {
                    expected_sha256: source_sha256.clone(),
                    total_uncompressed_bytes: offset,
                });
            }
        }
    } else {
        // Dropping all senders causes workers to exit immediately.
        senders.clear();
    }

    let mut results = Vec::with_capacity(handles.len());
    for handle in handles {
        match handle.join() {
            Ok(res) => results.push(res),
            Err(_) => results.push(TargetFlashResult {
                drive_id: "unknown".into(),
                display_name: "unknown".into(),
                stage: TargetStage::Failed,
                bytes_written: 0,
                bytes_verified: 0,
                verified_sha256: None,
                persistence_plan: None,
                ejected: false,
                elapsed_ms: job_start.elapsed().as_millis() as u64,
                avg_bytes_per_sec: 0.0,
                error: Some("worker thread panicked".into()),
            }),
        }
    }

    if let Some(err) = producer_err {
        return Err(err);
    }

    Ok(FlashJobReport {
        source_path: image_path.display().to_string(),
        uncompressed_bytes: offset,
        source_sha256,
        source_blake3,
        elapsed_ms: job_start.elapsed().as_millis() as u64,
        cancelled: cancel.is_cancelled(),
        targets: results,
    })
}

fn run_target_worker<F>(
    dev: Arc<dyn BlockDevice>,
    rx: mpsc::Receiver<WorkerMsg>,
    opts: FlashOptions,
    known_total: Option<u64>,
    cancel: CancellationToken,
    cb: Arc<F>,
) -> TargetFlashResult
where
    F: Fn(ProgressEvent) + Send + Sync + 'static,
{
    let info = dev.info();
    let start = Instant::now();
    let mut bytes_written = 0u64;
    let mut bytes_verified = 0u64;
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    let emit = |stage: TargetStage,
                written: u64,
                verified: u64,
                total: Option<u64>,
                force: bool,
                last: &mut Instant| {
        if force || last.elapsed() >= Duration::from_millis(25) {
            let elapsed = start.elapsed().as_secs_f64().max(0.001);
            let bps = (written + verified) as f64 / elapsed;
            cb(ProgressEvent {
                drive_id: info.id.clone(),
                stage,
                bytes_written: written,
                bytes_verified: verified,
                total_bytes: total,
                bytes_per_sec: bps,
            });
            *last = Instant::now();
        }
    };

    let make_result = |stage: TargetStage,
                       written: u64,
                       verified: u64,
                       verified_sha256: Option<String>,
                       persistence_plan: Option<PersistencePlan>,
                       ejected: bool,
                       error: Option<String>| {
        let elapsed_ms = start.elapsed().as_millis() as u64;
        let secs = start.elapsed().as_secs_f64().max(0.001);
        TargetFlashResult {
            drive_id: info.id.clone(),
            display_name: info.display_name.clone(),
            stage,
            bytes_written: written,
            bytes_verified: verified,
            verified_sha256,
            persistence_plan,
            ejected,
            elapsed_ms,
            avg_bytes_per_sec: written as f64 / secs,
            error,
        }
    };

    emit(
        TargetStage::Preparing,
        0,
        0,
        known_total,
        true,
        &mut last_emit,
    );

    if let Err(err) = dev.unmount_all() {
        emit(TargetStage::Failed, 0, 0, known_total, true, &mut last_emit);
        return make_result(
            TargetStage::Failed,
            0,
            0,
            None,
            None,
            false,
            Some(format!("unmount failed: {err}")),
        );
    }

    let mut writer = match dev.open_writer() {
        Ok(w) => w,
        Err(err) => {
            emit(TargetStage::Failed, 0, 0, known_total, true, &mut last_emit);
            return make_result(
                TargetStage::Failed,
                0,
                0,
                None,
                None,
                false,
                Some(format!("open failed: {err}")),
            );
        }
    };

    let block_align = (info.physical_block_size as usize).max(512);
    let mut finish_info: Option<(String, u64)> = None;

    for msg in rx {
        if cancel.is_cancelled() {
            emit(
                TargetStage::Cancelled,
                bytes_written,
                0,
                known_total,
                true,
                &mut last_emit,
            );
            return make_result(
                TargetStage::Cancelled,
                bytes_written,
                0,
                None,
                None,
                false,
                Some("cancelled".into()),
            );
        }

        match msg {
            WorkerMsg::Chunk {
                offset,
                data,
                valid_len,
            } => {
                let slice = &data[..valid_len];
                let write_res = if valid_len % block_align == 0 {
                    writer.write_at(offset, slice)
                } else {
                    let padded_len = valid_len.div_ceil(block_align) * block_align;
                    let mut padded = vec![0u8; padded_len];
                    padded[..valid_len].copy_from_slice(slice);
                    writer.write_at(offset, &padded)
                };

                if let Err(err) = write_res {
                    emit(
                        TargetStage::Failed,
                        bytes_written,
                        0,
                        known_total,
                        true,
                        &mut last_emit,
                    );
                    return make_result(
                        TargetStage::Failed,
                        bytes_written,
                        0,
                        None,
                        None,
                        false,
                        Some(format!("write failed at offset {offset}: {err}")),
                    );
                }

                bytes_written = bytes_written.saturating_add(valid_len as u64);
                emit(
                    TargetStage::Flashing,
                    bytes_written,
                    0,
                    known_total,
                    false,
                    &mut last_emit,
                );
            }
            WorkerMsg::Finish {
                expected_sha256,
                total_uncompressed_bytes,
            } => {
                finish_info = Some((expected_sha256, total_uncompressed_bytes));
                break;
            }
        }
    }

    if cancel.is_cancelled() {
        emit(
            TargetStage::Cancelled,
            bytes_written,
            0,
            known_total,
            true,
            &mut last_emit,
        );
        return make_result(
            TargetStage::Cancelled,
            bytes_written,
            0,
            None,
            None,
            false,
            Some("cancelled".into()),
        );
    }

    let Some((expected_sha256, total_uncompressed)) = finish_info else {
        emit(
            TargetStage::Failed,
            bytes_written,
            0,
            known_total,
            true,
            &mut last_emit,
        );
        return make_result(
            TargetStage::Failed,
            bytes_written,
            0,
            None,
            None,
            false,
            Some("producer stream closed unexpectedly".into()),
        );
    };

    // Dual barrier flush before closing writer descriptor.
    emit(
        TargetStage::Flushing,
        bytes_written,
        0,
        Some(total_uncompressed),
        true,
        &mut last_emit,
    );
    if let Err(err) = writer.sync_and_flush() {
        emit(
            TargetStage::Failed,
            bytes_written,
            0,
            Some(total_uncompressed),
            true,
            &mut last_emit,
        );
        return make_result(
            TargetStage::Failed,
            bytes_written,
            0,
            None,
            None,
            false,
            Some(format!("flush failed: {err}")),
        );
    }

    // Cold uncached read-back SHA-256 verification.
    // On macOS, `writer.into_uncached_reader()` keeps the single Touch ID authorized O_RDWR
    // `/dev/rdiskN` handle open across Write and Verify (zero second prompt, zero EBUSY race).
    let mut verified_sha256 = None;
    if opts.verify_after_write {
        emit(
            TargetStage::Verifying,
            bytes_written,
            0,
            Some(total_uncompressed),
            true,
            &mut last_emit,
        );
        let mut reader = match writer.into_uncached_reader() {
            Ok(Some(r)) => r,
            Ok(None) => match dev.open_uncached_reader() {
                Ok(r) => r,
                Err(err) => {
                    emit(
                        TargetStage::Failed,
                        bytes_written,
                        0,
                        Some(total_uncompressed),
                        true,
                        &mut last_emit,
                    );
                    return make_result(
                        TargetStage::Failed,
                        bytes_written,
                        0,
                        None,
                        None,
                        false,
                        Some(format!("verify open failed: {err}")),
                    );
                }
            },
            Err(err) => {
                emit(
                    TargetStage::Failed,
                    bytes_written,
                    0,
                    Some(total_uncompressed),
                    true,
                    &mut last_emit,
                );
                return make_result(
                    TargetStage::Failed,
                    bytes_written,
                    0,
                    None,
                    None,
                    false,
                    Some(format!("verify open failed: {err}")),
                );
            }
        };

        let mut verify_hasher = Sha256::new();
        // Use a 1 MiB sector-aligned buffer so raw character devices (/dev/rdiskN,
        // Windows FILE_FLAG_NO_BUFFERING) never fail with EINVAL on unaligned tail reads.
        let verify_buf_size = (1024 * 1024usize).div_ceil(block_align) * block_align;
        let mut vbuf = vec![0u8; verify_buf_size];
        let mut v_offset = 0u64;
        while v_offset < total_uncompressed {
            if cancel.is_cancelled() {
                drop(reader);
                emit(
                    TargetStage::Cancelled,
                    bytes_written,
                    bytes_verified,
                    Some(total_uncompressed),
                    true,
                    &mut last_emit,
                );
                return make_result(
                    TargetStage::Cancelled,
                    bytes_written,
                    bytes_verified,
                    None,
                    None,
                    false,
                    Some("cancelled during verify".into()),
                );
            }
            let remaining = (total_uncompressed - v_offset) as usize;
            let raw_to_read = remaining.min(vbuf.len());
            let aligned_to_read = (raw_to_read.div_ceil(block_align) * block_align).min(vbuf.len());
            match reader.read_at(v_offset, &mut vbuf[..aligned_to_read]) {
                Ok(0) => {
                    drop(reader);
                    emit(
                        TargetStage::Failed,
                        bytes_written,
                        bytes_verified,
                        Some(total_uncompressed),
                        true,
                        &mut last_emit,
                    );
                    return make_result(
                        TargetStage::Failed,
                        bytes_written,
                        bytes_verified,
                        None,
                        None,
                        false,
                        Some("unexpected EOF during read-back verification".into()),
                    );
                }
                Ok(n) => {
                    let valid_n = n.min(remaining);
                    verify_hasher.update(&vbuf[..valid_n]);
                    v_offset += valid_n as u64;
                    bytes_verified = v_offset;
                    emit(
                        TargetStage::Verifying,
                        bytes_written,
                        bytes_verified,
                        Some(total_uncompressed),
                        false,
                        &mut last_emit,
                    );
                }
                Err(err) => {
                    drop(reader);
                    emit(
                        TargetStage::Failed,
                        bytes_written,
                        bytes_verified,
                        Some(total_uncompressed),
                        true,
                        &mut last_emit,
                    );
                    return make_result(
                        TargetStage::Failed,
                        bytes_written,
                        bytes_verified,
                        None,
                        None,
                        false,
                        Some(format!("verify read failed at offset {v_offset}: {err}")),
                    );
                }
            }
        }
        // Release raw read handle before auto-eject runs.
        drop(reader);

        let actual_sha256 = hex::encode(verify_hasher.finalize());
        if actual_sha256 != expected_sha256 {
            let err_msg = FlashError::VerificationMismatch {
                device: info.id.clone(),
                expected: expected_sha256,
                actual: actual_sha256,
            }
            .to_string();
            emit(
                TargetStage::Failed,
                bytes_written,
                bytes_verified,
                Some(total_uncompressed),
                true,
                &mut last_emit,
            );
            return make_result(
                TargetStage::Failed,
                bytes_written,
                bytes_verified,
                None,
                None,
                false,
                Some(err_msg),
            );
        }
        verified_sha256 = Some(actual_sha256);
    } else {
        // Release raw write handle before auto-eject runs when verification is disabled.
        drop(writer);
    }

    let persistence_plan = plan_linux_persistence(
        total_uncompressed,
        info.size_bytes,
        opts.linux_persistence_mib,
        opts.persistence_style,
    );

    let mut ejected = false;
    if opts.auto_eject {
        emit(
            TargetStage::Ejecting,
            bytes_written,
            bytes_verified,
            Some(total_uncompressed),
            true,
            &mut last_emit,
        );
        if dev.eject().is_ok() {
            ejected = true;
        }
    }

    emit(
        TargetStage::Completed,
        bytes_written,
        bytes_verified,
        Some(total_uncompressed),
        true,
        &mut last_emit,
    );
    make_result(
        TargetStage::Completed,
        bytes_written,
        bytes_verified,
        verified_sha256,
        persistence_plan,
        ejected,
        None,
    )
}
