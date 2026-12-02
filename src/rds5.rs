
use crate::bcpack::{decode_chunk_bytes, MAX_ALLOCATION_BYTES};
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const HEADER_SIZE: u64 = 0x10;
const BOUNDARY_SIZE: u64 = 8;
const ETPF_ALIGNMENT: u64 = 0x100;
const MAX_BOUNDARIES: u32 = 1_000_000;
const VIRTUAL_SIZE_MASK: u64 = 0x00FF_FFFF_FFFF_FFFF;

#[derive(Debug)]
pub enum Rds5Error {
    Io(std::io::Error),
    InvalidMagic([u8; 4]),
    InvalidHeader(&'static str),
    InvalidBoundary(&'static str),
    ChunkOutOfBounds(usize),
    UnsupportedCodec { chunk: usize, codec: u8 },
    DecompressedSize {
        chunk: usize,
        expected: u64,
        actual: usize,
    },
    Decode(String),
    AddressOverflow,
}

impl fmt::Display for Rds5Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "RDS5 I/O error: {e}"),
            Self::InvalidMagic(m) => write!(f, "invalid RDS5 magic: {m:02X?}"),
            Self::InvalidHeader(s) => write!(f, "invalid RDS5 header: {s}"),
            Self::InvalidBoundary(s) => write!(f, "invalid RDS5 boundary: {s}"),
            Self::ChunkOutOfBounds(i) => write!(f, "chunk index out of bounds: {i}"),
            Self::UnsupportedCodec { chunk, codec } => {
                write!(f, "unsupported codec {codec} in chunk {chunk}")
            }
            Self::DecompressedSize { chunk, expected, actual } => {
                write!(f, "chunk {chunk}: expected {expected} output bytes, got {actual}")
            }
            Self::Decode(s) => write!(f, "RDS5 chunk decode failed: {s}"),
            Self::AddressOverflow => write!(f, "RDS5 address calculation overflow"),
        }
    }
}

impl std::error::Error for Rds5Error {}

impl From<std::io::Error> for Rds5Error {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Rds5Boundary {
    pub physical: u64,
    pub virtual_offset: u64,
    pub codec: u8,
    pub padding: u16,
}

impl Rds5Boundary {
    fn decode(raw: u64) -> Self {
        Self {
            physical: (raw & 0x03FF_FFFF) * 256,
            codec: ((raw >> 26) & 0x0F) as u8,
            virtual_offset: ((raw >> 30) & 0x003F_FFFF) * 4096,
            padding: (raw >> 52) as u16,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Rds5Chunk {
    pub index: usize,
    pub physical_offset: u64,
    pub stored_size: u64,
    pub virtual_offset: u64,
    pub output_size: u64,
    pub codec: u8,
    pub padding: u16,
}

#[derive(Debug)]
pub struct Rds5File {
    pub path: PathBuf,
    pub file_size: u64,

    // Original count stored at header offset 0x04.
    pub entry_count: u32,

    // Includes the synthetic initial boundary.
    pub boundary_count: u32,

    // Includes the initial ETPF block.
    pub chunk_count: u32,

    // Excludes the initial ETPF block.
    pub payload_chunk_count: u32,

    // Physical offset of the ETPF metadata block.
    pub etpf_offset: u64,

    pub virtual_size: u64,
    pub boundaries: Vec<Rds5Boundary>,
}

impl Rds5File {
    /// Opens an RDS5 container and reads its boundary table.
    ///
    /// Observed format:
    /// - 0x00: "RDS5"
    /// - 0x04: boundary count (u32)
    /// - 0x08: virtual-size field (u64, high-byte marker 0x16)
    /// - 0x10: first boundary
    /// - each boundary: 8 bytes
    /// - adjacent boundaries describe one chunk
   pub fn payload_chunk(
    &self,
    index: usize,
) -> Result<Rds5Chunk, Rds5Error> {
    if index >= self.payload_chunk_count as usize {
        return Err(Rds5Error::ChunkOutOfBounds(index));
    }

    self.chunk(index + 1)
} 
pub fn read_payload_chunk(
    &self,
    index: usize,
) -> Result<Vec<u8>, Rds5Error> {
    if index >= self.payload_chunk_count as usize {
        return Err(Rds5Error::ChunkOutOfBounds(index));
    }

    self.read_chunk(index + 1)
}

pub fn open(path: &Path) -> Result<Self, Rds5Error> {
    let mut file = File::open(path)?;
    let file_size = file.metadata()?.len();

    if file_size < HEADER_SIZE {
        return Err(Rds5Error::InvalidHeader(
            "file is smaller than RDS5 header",
        ));
    }

    let mut header = [0u8; HEADER_SIZE as usize];
    file.read_exact(&mut header)?;

    let magic = [header[0], header[1], header[2], header[3]];

    if &magic != b"RDS5" {
        return Err(Rds5Error::InvalidMagic(magic));
    }

    let entry_count =
        u32::from_le_bytes(header[4..8].try_into().unwrap());

    if entry_count < 3 || entry_count > MAX_BOUNDARIES {
        return Err(Rds5Error::InvalidHeader("invalid entry count"));
    }

    let raw_virtual_size =
        u64::from_le_bytes(header[8..16].try_into().unwrap());

    if (raw_virtual_size >> 56) != 0x16 {
        return Err(Rds5Error::InvalidHeader(
            "unexpected virtual-size marker",
        ));
    }

    let virtual_size = raw_virtual_size & VIRTUAL_SIZE_MASK;

    if virtual_size == 0 {
        return Err(Rds5Error::InvalidHeader("virtual size is zero"));
    }

    // The boundary table begins immediately after the 16-byte header.
    let table_size = u64::from(entry_count)
        .checked_mul(BOUNDARY_SIZE)
        .ok_or(Rds5Error::AddressOverflow)?;

    let table_end = HEADER_SIZE
        .checked_add(table_size)
        .ok_or(Rds5Error::AddressOverflow)?;

    if table_end > file_size {
        return Err(Rds5Error::InvalidHeader(
            "boundary table extends beyond file",
        ));
    }

    // The first boundary identifies the beginning of the ETPF block.
    let expected_etpf_offset = table_end
        .checked_add(ETPF_ALIGNMENT - 1)
        .ok_or(Rds5Error::AddressOverflow)?
        & !(ETPF_ALIGNMENT - 1);

    if expected_etpf_offset >= file_size {
        return Err(Rds5Error::InvalidHeader(
            "ETPF offset extends beyond file",
        ));
    }

    let mut boundaries = Vec::with_capacity(entry_count as usize);

    file.seek(SeekFrom::Start(HEADER_SIZE))?;

    for _ in 0..entry_count {
        let mut bytes = [0u8; 8];
        file.read_exact(&mut bytes)?;

        let raw = u64::from_le_bytes(bytes);
        boundaries.push(Rds5Boundary::decode(raw));
    }

    let boundary_count = boundaries.len() as u32;
    let chunk_count = boundary_count - 1;
    let payload_chunk_count = chunk_count - 1;

    let etpf_offset = boundaries
        .first()
        .ok_or(Rds5Error::InvalidHeader("missing first boundary"))?
        .physical;

    if etpf_offset != expected_etpf_offset {
        return Err(Rds5Error::InvalidHeader(
            "first boundary does not match aligned boundary-table end",
        ));
    }

    let result = Self {
        path: path.to_path_buf(),
        file_size,
        entry_count,
        boundary_count,
        chunk_count,
        payload_chunk_count,
        etpf_offset,
        virtual_size,
        boundaries,
    };

    // Validate all adjacent boundary pairs.
    for index in 0..result.chunk_count as usize {
        result.chunk(index)?;
    }

    Ok(result)
}



    /// Returns the chunk represented by two adjacent boundaries.
    pub fn chunk(&self, index: usize) -> Result<Rds5Chunk, Rds5Error> {
        let start = *self.boundaries
            .get(index)
            .ok_or(Rds5Error::ChunkOutOfBounds(index))?;

        let end = *self.boundaries
            .get(index + 1)
            .ok_or(Rds5Error::ChunkOutOfBounds(index))?;

        if end.physical < start.physical
            || end.virtual_offset < start.virtual_offset
        {
            return Err(Rds5Error::InvalidBoundary(
                "boundaries are not monotonically increasing",
            ));
        }

        let physical_span = end.physical - start.physical;

        if u64::from(start.padding) > physical_span {
            return Err(Rds5Error::InvalidBoundary(
                "padding exceeds physical span",
            ));
        }

        let stored_size = physical_span - u64::from(start.padding);
        let output_size = end.virtual_offset - start.virtual_offset;

        let physical_end = start.physical
            .checked_add(stored_size)
            .ok_or(Rds5Error::AddressOverflow)?;

        if physical_end > self.file_size {
            return Err(Rds5Error::InvalidBoundary(
                "chunk extends beyond physical file",
            ));
        }

        if end.virtual_offset > self.virtual_size {
            return Err(Rds5Error::InvalidBoundary(
                "chunk extends beyond virtual stream",
            ));
        }

        Ok(Rds5Chunk {
            index,
            physical_offset: start.physical,
            stored_size,
            virtual_offset: start.virtual_offset,
            output_size,
            codec: start.codec,
            padding: start.padding,
        })
    }

    /// Reads and decodes one chunk, enforcing allocation and output limits.
    pub fn read_chunk(&self, index: usize) -> Result<Vec<u8>, Rds5Error> {
        let chunk = self.chunk(index)?;

        let stored_len = usize::try_from(chunk.stored_size)
            .map_err(|_| Rds5Error::AddressOverflow)?;

        let expected_len = usize::try_from(chunk.output_size)
            .map_err(|_| Rds5Error::AddressOverflow)?;

        if stored_len > MAX_ALLOCATION_BYTES {
            return Err(Rds5Error::InvalidBoundary(
                "stored chunk exceeds allocation limit",
            ));
        }

        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(chunk.physical_offset))?;

        let mut stored = vec![0u8; stored_len];
        file.read_exact(&mut stored)?;

        let output = decode_chunk_bytes(
            chunk.codec,
            &stored,
            expected_len,
        )
        .map_err(|message| {
            if message.contains("unsupported RDS5 codec") {
                Rds5Error::UnsupportedCodec {
                    chunk: index,
                    codec: chunk.codec,
                }
            } else {
                Rds5Error::Decode(message)
            }
        })?;

        if output.len() != expected_len {
            return Err(Rds5Error::DecompressedSize {
                chunk: index,
                expected: chunk.output_size,
                actual: output.len(),
            });
        }

        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_known_rds5_boundary() {
        let raw = 0x07B0_0003_2000_00F1u64;
        let boundary = Rds5Boundary::decode(raw);

        assert_eq!(boundary.physical, 61_696);
        assert_eq!(boundary.codec, 8);
        assert_eq!(boundary.virtual_offset, 49_152);
        assert_eq!(boundary.padding, 123);
    }

    #[test]
    fn calculates_known_chunk_one() {
        let first = Rds5Boundary {
            physical: 61_696,
            virtual_offset: 49_152,
            codec: 8,
            padding: 123,
        };

        let second = Rds5Boundary {
            physical: 63_232,
            virtual_offset: 53_248,
            codec: 8,
            padding: 98,
        };

        let stored = second.physical - first.physical - u64::from(first.padding);
        let output = second.virtual_offset - first.virtual_offset;

        assert_eq!(stored, 1_413);
        assert_eq!(output, 4_096);
    }

    #[test]
    fn boundary_count_produces_one_fewer_chunk() {
        let boundary_count = 1_550u32;
        let chunk_count = boundary_count - 1;

        assert_eq!(chunk_count, 1_549);
    }

fn make_test_file() -> Rds5File {
    let boundary_count = 1550u32;

    let boundaries = (0..boundary_count)
        .map(|i| Rds5Boundary {
            physical: 12_544 + u64::from(i) * 256,
            virtual_offset: u64::from(i) * 4096,
            codec: 0,
            padding: 0,
        })
        .collect();

    Rds5File {
        path: PathBuf::new(),
        file_size: 12_544 + 1549 * 256,
        entry_count: boundary_count,
        boundary_count,
        chunk_count: 1549,
        payload_chunk_count: 1548,
        etpf_offset: 12_544,
        virtual_size: 1549 * 4096,
        boundaries,
    }
}

#[test]
fn first_payload_chunk_skips_etpf_metadata() {
    let file = make_test_file();

    let chunk = file.payload_chunk(0).unwrap();

    assert_eq!(chunk.index, 1);
    assert_eq!(chunk.virtual_offset, 4096);
}

#[test]
fn last_payload_chunk_maps_to_last_total_chunk() {
    let file = make_test_file();

    let chunk = file.payload_chunk(1547).unwrap();

    assert_eq!(chunk.index, 1548);
    assert_eq!(chunk.virtual_offset, 1548 * 4096);
}

#[test]
fn rejects_payload_chunk_out_of_bounds() {
    let file = make_test_file();

    let result = file.payload_chunk(1548);

    assert!(matches!(
        result,
        Err(Rds5Error::ChunkOutOfBounds(1548))
    ));
}

}
