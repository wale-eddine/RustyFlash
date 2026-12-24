# Spec 04 — Multi-Drive Fan-Out, Fault Isolation & Cancellation

## 1. Zero-Copy `Arc<[u8]>` Fan-Out Scheduler

To flash $N$ target drives simultaneously from a single compressed image without multiplying CPU decompression or RAM usage:
1. A single producer thread reads and decompresses the source stream into 4 MiB chunks, computes the write-pass SHA-256, and wraps each chunk in `Arc<Chunk>` (`offset`, `data: Arc<[u8]>`, `valid_len`).
2. Each target drive runs on its own dedicated worker thread fed by a bounded `sync_channel` (capacity = 4 chunks = 16 MiB backpressure window per drive).
3. Slow targets apply bounded backpressure without unbounded memory growth.

## 2. Per-Drive Fault Isolation

- If Target $k$ fails during unmount, open, write, flush, or read-back verify (e.g., USB unplug or I/O error):
  - Target $k$'s worker transitions to `TargetStage::Failed(reason)`, drops its receiver, and records its error in `TargetFlashResult`.
  - The producer detects a disconnected channel for Target $k$, marks it dead, and **continues streaming** to all remaining healthy targets (`1..=N \setminus \{k\}`).
  - Overall job finishes when all healthy targets complete writing + read-back verification (or if all targets fail).

## 3. Cooperative `< 250 ms` Cancellation

- A lock-free `CancellationToken` (`Arc<AtomicBool>`) is shared across the producer and all target workers.
- Checked before every chunk read, before every block write, and before every read-back verification chunk.
- When cancelled, workers stop immediately, close descriptors cleanly, and emit `TargetStage::Cancelled` well within the `< 250 ms` SLA.

## 4. 30–60 Hz Telemetry Stream

`ProgressEvent` snapshots are emitted at throttled intervals (~25–33 ms, or on every stage transition) carrying:
- Per-drive `stage` (`Preparing`, `Flashing`, `Flushing`, `Verifying`, `Ejecting`, `Completed`, `Failed`, `Cancelled`)
- `bytes_written`, `bytes_verified`, `total_bytes` (optional when streaming unknown-length compressed streams)
- Instantaneous and smoothed throughput (`bytes_per_sec`)
- Aggregate progress fraction (`0.0..=1.0`) and ETA seconds
