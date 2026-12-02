use std::fmt;
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum TtpfError {
    Io {
        path: String,
        source: std::io::Error,
    },
    TruncatedHeader {
        size: u64,
    },
    UnknownMagic {
        magic: [u8; 4],
        ascii: String,
    },
    OutOfBounds {
        offset: u64,
        len: u64,
        file_len: u64,
    },
    Unsupported(&'static str),
}

impl fmt::Display for TtpfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "failed to read TTPF file {path}: {source}"),
            Self::TruncatedHeader { size } => {
                write!(f, "file is smaller than minimum TTPF header size ({size} bytes)")
            }
            Self::UnknownMagic { magic, ascii } => {
                write!(f, "unrecognized TTPF magic bytes: {magic:02X?} ({ascii:?})")
            }
            Self::OutOfBounds {
                offset,
                len,
                file_len,
            } => write!(
                f,
                "span out of bounds: offset={offset}, len={len}, file_len={file_len}"
            ),
            Self::Unsupported(msg) => write!(f, "unsupported or unverified TTPF feature: {msg}"),
        }
    }
}

impl std::error::Error for TtpfError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TtpfPayloadKind {
    Texture,
    Mesh,
    Material,
    Shader,
    DataTable,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct TtpfEntry {
    pub index: usize,
    pub id: u64,
    pub kind: TtpfPayloadKind,
    pub offset: u64,
    pub size: u64,
    pub alignment: u32,
    pub compressed: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct TtpfFile {
    pub path: PathBuf,
    pub file_size: u64,
    pub magic: [u8; 4],
    pub version_raw: u32,
    pub header_sample: Vec<u8>,
    pub entries: Vec<TtpfEntry>,
    pub unknown_spans: Vec<(u64, u64)>,
}

impl TtpfFile {
    /// Read-only inspection and entry extraction for a `.ttpf` file.
    /// Does not guess undocumented header fields; records unparsed spans explicitly.
    pub fn parse_read_only(path: &Path) -> Result<Self, TtpfError> {
        let file = File::open(path).map_err(|source| TtpfError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let file_size = file
            .metadata()
            .map_err(|source| TtpfError::Io {
                path: path.display().to_string(),
                source,
            })?
            .len();

        if file_size < 16 {
            return Err(TtpfError::TruncatedHeader { size: file_size });
        }

        let mut reader = BufReader::new(file);
        let sample_len = file_size.min(256) as usize;
        let mut header_sample = vec![0u8; sample_len];
        reader.read_exact(&mut header_sample).map_err(|source| TtpfError::Io {
            path: path.display().to_string(),
            source,
        })?;

        let magic: [u8; 4] = [
            header_sample[0],
            header_sample[1],
            header_sample[2],
            header_sample[3],
        ];
        let version_raw = u32::from_le_bytes([
            header_sample[4],
            header_sample[5],
            header_sample[6],
            header_sample[7],
        ]);

        // Until your dump's exact magic and table layout are confirmed from binary inspection,
        // treat unparsed bytes past the first 16 bytes as documented unknown spans.
        let mut unknown_spans = Vec::new();
        if file_size > 16 {
            unknown_spans.push((16, file_size - 16));
        }

        Ok(Self {
            path: path.to_path_buf(),
            file_size,
            magic,
            version_raw,
            header_sample,
            entries: Vec::new(),
            unknown_spans,
        })
    }

    /// Safely reads a byte slice from the file after verifying bounds.
    pub fn read_span(&self, offset: u64, len: u64) -> Result<Vec<u8>, TtpfError> {
        let end = offset.checked_add(len).ok_or(TtpfError::OutOfBounds {
            offset,
            len,
            file_len: self.file_size,
        })?;
        if end > self.file_size {
            return Err(TtpfError::OutOfBounds {
                offset,
                len,
                file_len: self.file_size,
            });
        }

        let file = File::open(&self.path).map_err(|source| TtpfError::Io {
            path: self.path.display().to_string(),
            source,
        })?;
        let mut reader = BufReader::new(file);
        reader.seek(SeekFrom::Start(offset)).map_err(|source| TtpfError::Io {
            path: self.path.display().to_string(),
            source,
        })?;

        let len_usize = usize::try_from(len)
            .map_err(|_| TtpfError::Unsupported("span larger than addressable memory"))?;
        let mut buf = vec![0u8; len_usize];
        reader.read_exact(&mut buf).map_err(|source| TtpfError::Io {
            path: self.path.display().to_string(),
            source,
        })?;
        Ok(buf)
    }

    /// Exports intermediate files (raw blobs and a binary report) into `out_dir`
    /// without ever touching the source game dump.
    pub fn export_intermediate(&self, out_dir: &Path) -> Result<PathBuf, TtpfError> {
        let stem = self
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("ttpf_asset");
        let target_dir = out_dir.join(stem);
        fs::create_dir_all(&target_dir).map_err(|source| TtpfError::Io {
            path: target_dir.display().to_string(),
            source,
        })?;

        let report_path = target_dir.join("inspection_report.txt");
        let ascii_magic: String = self
            .magic
            .iter()
            .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
            .collect();

        let mut report = String::new();
        report.push_str(&format!("File: {}\n", self.path.display()));
        report.push_str(&format!("Size: {} bytes (0x{:X})\n", self.file_size, self.file_size));
        report.push_str(&format!("Magic: {:02X?} ({ascii_magic})\n", self.magic));
        report.push_str(&format!(
            "Version (u32 LE): {} (0x{:08X})\n",
            self.version_raw, self.version_raw
        ));
        report.push_str(&format!("Entries parsed: {}\n", self.entries.len()));
        report.push_str("Unknown spans (offset, length):\n");
        for (off, len) in &self.unknown_spans {
            report.push_str(&format!(
                "  - offset=0x{:X} ({}), len=0x{:X} ({})\n",
                off, off, len, len
            ));
        }
        report.push_str("\nHeader hex sample:\n");
        for (i, chunk) in self.header_sample.chunks(16).enumerate() {
            let hex: String = chunk.iter().map(|b| format!("{b:02X} ")).collect();
            report.push_str(&format!("  {:04X}: {hex}\n", i * 16));
        }

        fs::write(&report_path, report).map_err(|source| TtpfError::Io {
            path: report_path.display().to_string(),
            source,
        })?;

        for entry in &self.entries {
            let ext = match entry.kind {
                TtpfPayloadKind::Texture => "bin.tex",
                TtpfPayloadKind::Mesh => "bin.mesh",
                TtpfPayloadKind::Material => "bin.mat",
                TtpfPayloadKind::Shader => "bin.cso",
                TtpfPayloadKind::DataTable => "bin.tbl",
                TtpfPayloadKind::Unknown => "bin.raw",
            };
            let blob_path =
                target_dir.join(format!("entry_{:04}_{:016X}.{ext}", entry.index, entry.id));
            fs::write(&blob_path, &entry.data).map_err(|source| TtpfError::Io {
                path: blob_path.display().to_string(),
                source,
            })?;
        }

        Ok(report_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!("ttpf_mod_{label}_{}_{nanos}.ttpf", std::process::id()))
    }

    #[test]
    fn rejects_truncated_header() {
        let path = unique_temp_path("short");
        {
            let mut f = File::create(&path).expect("create");
            f.write_all(&[0x01, 0x02, 0x03]).expect("write");
        }
        let err = TtpfFile::parse_read_only(&path).unwrap_err();
        let _ = fs::remove_file(&path);
        assert!(matches!(err, TtpfError::TruncatedHeader { size: 3 }));
    }

    #[test]
    fn rejects_out_of_bounds_span() {
        let path = unique_temp_path("span");
        {
            let mut f = File::create(&path).expect("create");
            f.write_all(&[0u8; 32]).expect("write");
        }
        let parsed = TtpfFile::parse_read_only(&path).expect("parse");
        let err = parsed.read_span(24, 16).unwrap_err();
        let _ = fs::remove_file(&path);
        assert!(matches!(err, TtpfError::OutOfBounds { .. }));
    }
}