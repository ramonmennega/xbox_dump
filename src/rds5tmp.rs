use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const RDS5_MAGIC: [u8; 4] = *b"RDS5";
pub const MAX_RDS5_ENTRIES: u32 = 262_144;
pub const MAX_VIRTUAL_SPACE_BYTES: u64 = 4 * 1024 * 1024 * 1024; // 4 GiB sanity cap

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rds5Chunk {
    pub index: usize,
    pub physical_start: u64,
    pub physical_end: u64,
    pub virtual_start: u64,
    pub virtual_end: u64,
    pub codec: u8,
    pub padding: u16,
}

impl Rds5Chunk {
    pub fn packed_len(&self) -> Result<u64, String> {
        self.physical_end
            .checked_sub(self.physical_start)
            .ok_or_else(|| format!("chunk {} has inverted physical range", self.index))
    }

    pub fn virtual_len(&self) -> Result<u64, String> {
        self.virtual_end
            .checked_sub(self.virtual_start)
            .ok_or_else(|| format!("chunk {} has inverted virtual range", self.index))
    }
}

#[derive(Debug, Clone)]
pub struct Rds5Header {
    pub entry_count: u32,
    pub virtual_size: u64,
    pub first_virtual_page: u32,
    pub etpf_offset: u64,
}

#[derive(Debug, Clone)]
pub struct Rds5Container {
    pub header: Rds5Header,
    pub chunks: Vec<Rds5Chunk>,
}

pub fn align_up(value: u64, align: u64) -> Result<u64, String> {
    if align == 0 || !align.is_power_of_two() {
        return Err(format!("invalid alignment: {align}"));
    }
    let rem = value % align;
    if rem == 0 {
        Ok(value)
    } else {
        value
            .checked_add(align - rem)
            .ok_or_else(|| format!("alignment overflow for value={value}, align={align}"))
    }
}

pub fn parse_rds5(path: &Path) -> Result<Rds5Container, String> {
    let mut file = File::open(path)
        .map_err(|e| format!("failed to open RDS5 file {}: {e}", path.display()))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("failed to read metadata for {}: {e}", path.display()))?
        .len();

    if file_len < 0x18 {
        return Err(format!("RDS5 file too small for header: {file_len} bytes"));
    }

    let mut hdr_buf = [0u8; 0x18];
    file.read_exact(&mut hdr_buf)
        .map_err(|e| format!("failed reading RDS5 header: {e}"))?;

    if hdr_buf[0..4] != RDS5_MAGIC {
        return Err(format!("invalid RDS5 magic: {:02X?}", &hdr_buf[0..4]));
    }

    let entry_count = u32::from_le_bytes(hdr_buf[0x04..0x08].try_into().unwrap());
    if entry_count < 3 || entry_count > MAX_RDS5_ENTRIES {
        return Err(format!("invalid RDS5 entry_count: {entry_count}"));
    }

    let raw_vsize = u64::from_le_bytes(hdr_buf[0x08..0x10].try_into().unwrap());
    let high_byte = (raw_vsize >> 56) as u8;
    if high_byte != 0x16 {
        return Err(format!(
            "unexpected RDS5 virtual-size high byte: 0x{high_byte:02X} (expected 0x16)"
        ));
    }
    let virtual_size = raw_vsize & 0x00ff_ffff_ffff_ffff;
    if virtual_size == 0 || virtual_size > MAX_VIRTUAL_SPACE_BYTES {
        return Err(format!("invalid RDS5 virtual_size: {virtual_size}"));
    }

    let first_virtual_page = u32::from_le_bytes(hdr_buf[0x10..0x14].try_into().unwrap());

    let table_entries = (entry_count - 1) as u64; // includes final sentinel
    let table_bytes = table_entries
        .checked_mul(8)
        .ok_or_else(|| "RDS5 chunk table byte length overflow".to_owned())?;
    let table_end = 0x18u64
        .checked_add(table_bytes)
        .ok_or_else(|| "RDS5 chunk table end overflow".to_owned())?;

    if table_end > file_len {
        return Err(format!(
            "RDS5 chunk table exceeds file length ({table_end} > {file_len})"
        ));
    }

    let etpf_offset = align_up(table_end, 0x100)?;
    if etpf_offset > file_len {
        return Err(format!(
            "aligned ETPF offset 0x{etpf_offset:X} exceeds file length {file_len}"
        ));
    }

    file.seek(SeekFrom::Start(0x18))
        .map_err(|e| format!("failed seeking to RDS5 chunk table: {e}"))?;
    let mut raw_table = vec![0u8; table_bytes as usize];
    file.read_exact(&mut raw_table)
        .map_err(|e| format!("failed reading RDS5 chunk table: {e}"))?;

    let mut raw_values = Vec::with_capacity(table_entries as usize);
    for i in 0..(table_entries as usize) {
        let start = i * 8;
        raw_values.push(u64::from_le_bytes(
            raw_table[start..start + 8].try_into().unwrap(),
        ));
    }

    let chunk_count = (entry_count - 2) as usize;
    let mut chunks = Vec::with_capacity(chunk_count);
    let mut prev_phys_end = 0u64;
    let mut prev_virt_end = u64::from(first_virtual_page) * 4096;

    for idx in 0..chunk_count {
        let cur = raw_values[idx];
        let nxt = raw_values[idx + 1];

        let physical_start = (cur & 0x03ff_ffff) * 256;
        let virtual_start = ((cur >> 30) & 0x003f_ffff) * 4096;
        let codec = ((cur >> 26) & 0x0f) as u8;
        let padding = (cur >> 52) as u16;

        let physical_end = (nxt & 0x03ff_ffff) * 256;
        let virtual_end = ((nxt >> 30) & 0x003f_ffff) * 4096;

        if idx == 0 && virtual_start != u64::from(first_virtual_page) * 4096 {
            return Err(format!(
                "first chunk virtual_start 0x{virtual_start:X} mismatches first_virtual_page {}",
                first_virtual_page
            ));
        }

        if physical_start < prev_phys_end || physical_end <= physical_start {
            return Err(format!(
                "invalid physical span on chunk {idx}: 0x{physical_start:X}..0x{physical_end:X} (prev_end=0x{prev_phys_end:X})"
            ));
        }
        if physical_end > file_len {
            return Err(format!(
                "chunk {idx} physical_end 0x{physical_end:X} exceeds file_len {file_len}"
            ));
        }
        if virtual_start < prev_virt_end || virtual_end <= virtual_start {
            return Err(format!(
                "invalid virtual span on chunk {idx}: 0x{virtual_start:X}..0x{virtual_end:X} (prev_end=0x{prev_virt_end:X})"
            ));
        }
        if virtual_end > virtual_size {
            return Err(format!(
                "chunk {idx} virtual_end 0x{virtual_end:X} exceeds virtual_size 0x{virtual_size:X}"
            ));
        }

        prev_phys_end = physical_end;
        prev_virt_end = virtual_end;

        chunks.push(Rds5Chunk {
            index: idx,
            physical_start,
            physical_end,
            virtual_start,
            virtual_end,
            codec,
            padding,
        });
    }

    Ok(Rds5Container {
        header: Rds5Header {
            entry_count,
            virtual_size,
            first_virtual_page,
            etpf_offset,
        },
        chunks,
    })
}