use crate::magic::{ImageCompression, detect_compression_from_path};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("ZIP archive contains no payload file entry")]
    EmptyZipArchive,
    #[error("Zstandard decoder error: {0}")]
    Zstd(String),
    #[error("XZ/LZMA decoder error: {0}")]
    Xz(String),
    #[error("Checksum parse error: {0}")]
    ChecksumParse(String),
}

/// Single-pass streaming image reader that decompresses on the fly without
/// writing any temporary files to disk.
pub struct StreamingImage {
    pub compression: ImageCompression,
    pub compressed_size: u64,
    pub known_uncompressed_size: Option<u64>,
    reader: Box<dyn Read + Send>,
}

impl StreamingImage {
    /// Open an image file and wrap it in the appropriate streaming decoder.
    pub fn open(path: &Path) -> Result<Self, FormatError> {
        let metadata = std::fs::metadata(path)?;
        let compressed_size = metadata.len();
        let compression = detect_compression_from_path(path)?;

        match compression {
            ImageCompression::Raw => {
                let file = File::open(path)?;
                Ok(Self {
                    compression,
                    compressed_size,
                    known_uncompressed_size: Some(compressed_size),
                    reader: Box::new(BufReader::with_capacity(256 * 1024, file)),
                })
            }
            ImageCompression::Gzip => {
                let file = File::open(path)?;
                let decoder =
                    flate2::read::MultiGzDecoder::new(BufReader::with_capacity(256 * 1024, file));
                Ok(Self {
                    compression,
                    compressed_size,
                    known_uncompressed_size: None,
                    reader: Box::new(decoder),
                })
            }
            ImageCompression::Xz => {
                let file = File::open(path)?;
                let reader = XzStreamReader::new(BufReader::with_capacity(256 * 1024, file));
                Ok(Self {
                    compression,
                    compressed_size,
                    known_uncompressed_size: None,
                    reader: Box::new(reader),
                })
            }
            ImageCompression::Zstd => {
                let file = File::open(path)?;
                let decoder = ruzstd::decoding::StreamingDecoder::new(BufReader::with_capacity(
                    256 * 1024,
                    file,
                ))
                .map_err(|e| FormatError::Zstd(e.to_string()))?;
                Ok(Self {
                    compression,
                    compressed_size,
                    known_uncompressed_size: None,
                    reader: Box::new(decoder),
                })
            }
            ImageCompression::Bzip2 => {
                let file = File::open(path)?;
                let decoder =
                    bzip2::read::MultiBzDecoder::new(BufReader::with_capacity(256 * 1024, file));
                Ok(Self {
                    compression,
                    compressed_size,
                    known_uncompressed_size: None,
                    reader: Box::new(decoder),
                })
            }
            ImageCompression::Zip => {
                let file = File::open(path)?;
                let mut archive = zip::ZipArchive::new(file)?;
                let mut chosen_index = None;
                let mut chosen_size = 0u64;
                for i in 0..archive.len() {
                    let entry = archive.by_index(i)?;
                    if !entry.is_dir() && entry.size() >= chosen_size {
                        chosen_size = entry.size();
                        chosen_index = Some(i);
                    }
                }
                let index = chosen_index.ok_or(FormatError::EmptyZipArchive)?;
                let zip_reader = ZipEntryStreamReader::new(path, index)?;
                Ok(Self {
                    compression,
                    compressed_size,
                    known_uncompressed_size: Some(chosen_size),
                    reader: Box::new(zip_reader),
                })
            }
        }
    }
}

impl Read for StreamingImage {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf)
    }
}

/// Bridges `lzma_rs::xz_decompress` into a pull-based `std::io::Read` via a
/// bounded pipe on a dedicated background decoder thread (zero temp files).
struct XzStreamReader {
    rx: std::sync::mpsc::Receiver<io::Result<Vec<u8>>>,
    current: Vec<u8>,
    pos: usize,
    eof: bool,
}

impl XzStreamReader {
    fn new<R: Read + Send + 'static>(reader: R) -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel::<io::Result<Vec<u8>>>(4);
        std::thread::spawn(move || {
            let mut buf_reader = io::BufReader::new(reader);
            let mut sink = ChannelWriter {
                tx: tx.clone(),
                buf: Vec::with_capacity(256 * 1024),
            };
            if let Err(err) = lzma_rs::xz_decompress(&mut buf_reader, &mut sink) {
                let _ = tx.send(Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    err.to_string(),
                )));
                return;
            }
            let _ = sink.flush_chunk();
        });
        Self {
            rx,
            current: Vec::new(),
            pos: 0,
            eof: false,
        }
    }
}

struct ChannelWriter {
    tx: std::sync::mpsc::SyncSender<io::Result<Vec<u8>>>,
    buf: Vec<u8>,
}

impl ChannelWriter {
    fn flush_chunk(&mut self) -> io::Result<()> {
        if !self.buf.is_empty() {
            let chunk = std::mem::replace(&mut self.buf, Vec::with_capacity(256 * 1024));
            self.tx
                .send(Ok(chunk))
                .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "receiver dropped"))?;
        }
        Ok(())
    }
}

impl io::Write for ChannelWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        if self.buf.len() >= 256 * 1024 {
            self.flush_chunk()?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_chunk()
    }
}

impl Read for XzStreamReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.eof {
            return Ok(0);
        }
        while self.pos >= self.current.len() {
            match self.rx.recv() {
                Ok(Ok(chunk)) => {
                    self.current = chunk;
                    self.pos = 0;
                }
                Ok(Err(err)) => {
                    self.eof = true;
                    return Err(err);
                }
                Err(_) => {
                    self.eof = true;
                    return Ok(0);
                }
            }
        }
        let avail = &self.current[self.pos..];
        let to_copy = avail.len().min(out.len());
        out[..to_copy].copy_from_slice(&avail[..to_copy]);
        self.pos += to_copy;
        Ok(to_copy)
    }
}

/// Streams a single ZIP archive entry via a bounded channel without holding
/// self-referential `ZipFile<'_>` lifetimes across `Box<dyn Read>`.
struct ZipEntryStreamReader {
    rx: std::sync::mpsc::Receiver<io::Result<Vec<u8>>>,
    current: Vec<u8>,
    pos: usize,
    eof: bool,
}

impl ZipEntryStreamReader {
    fn new(path: &Path, entry_index: usize) -> Result<Self, FormatError> {
        let path_buf = path.to_path_buf();
        // Validate archive & index synchronously first.
        {
            let file = File::open(&path_buf)?;
            let mut archive = zip::ZipArchive::new(file)?;
            let _ = archive.by_index(entry_index)?;
        }
        let (tx, rx) = std::sync::mpsc::sync_channel::<io::Result<Vec<u8>>>(4);
        std::thread::spawn(move || {
            let res = (|| -> io::Result<()> {
                let file = File::open(&path_buf)?;
                let mut archive = zip::ZipArchive::new(file)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                let mut entry = archive
                    .by_index(entry_index)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                let mut buf = vec![0u8; 256 * 1024];
                loop {
                    let n = entry.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    if tx.send(Ok(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Ok(())
            })();
            if let Err(err) = res {
                let _ = tx.send(Err(err));
            }
        });
        Ok(Self {
            rx,
            current: Vec::new(),
            pos: 0,
            eof: false,
        })
    }
}

impl Read for ZipEntryStreamReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.eof {
            return Ok(0);
        }
        while self.pos >= self.current.len() {
            match self.rx.recv() {
                Ok(Ok(chunk)) => {
                    self.current = chunk;
                    self.pos = 0;
                }
                Ok(Err(err)) => {
                    self.eof = true;
                    return Err(err);
                }
                Err(_) => {
                    self.eof = true;
                    return Ok(0);
                }
            }
        }
        let avail = &self.current[self.pos..];
        let to_copy = avail.len().min(out.len());
        out[..to_copy].copy_from_slice(&avail[..to_copy]);
        self.pos += to_copy;
        Ok(to_copy)
    }
}
