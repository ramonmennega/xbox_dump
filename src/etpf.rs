//! ETPF texture index: the first chunk of an RDS5 (`.ttpf`) store.
//!
//! Layout as in `tools/ttpf.py` (`parse_etpf`): "ETPF", u32 version, u32 record
//! count, u32 descriptor area size, then one 16-byte descriptor per record, then
//! one u64 name hash per record (MurmurHash3_x64_128 h1, seed 0, lowercase name).

pub const ETPF_MAGIC: [u8; 4] = *b"ETPF";
pub const MAX_ETPF_TEXTURES: u32 = 131_072;

#[allow(dead_code)] // kept for the probes and the title bar
#[derive(Debug, Clone)]
pub struct EtpfTextureDescriptor {
    pub index: usize,
    pub raw: [u32; 4],
    pub width: u32,
    pub height: u32,
    pub packed_mips: u32,
    pub non_tail_mips: u32,
    pub mip_count: u32,
    pub dxgi_format: u32,
    pub depth_or_slices: u32,
    pub dimension: u32,
    pub mode: u32,
    pub page: u32,
    pub virtual_base: u64,
    pub stream_meta: u32,
    pub is_unmapped: bool,
    pub name_hash: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct EtpfIndex {
    pub version: u32,
    pub descriptor_area_size: u32,
    pub descriptors: Vec<EtpfTextureDescriptor>,
}

impl EtpfTextureDescriptor {
    /// Decodes one 16-byte descriptor (the four u32 words a, b, c, d) and its name hash.
    pub fn from_raw(index: usize, raw: [u32; 4], name_hash: u64) -> Self {
        let [a, b, c, _] = raw;
        let packed_mips = a >> 28;
        let non_tail_mips = b & 7;
        let page = c & 0x1F_FFFF;
        Self {
            index,
            raw,
            width: (a & 0x3FFF) + 1,
            height: ((a >> 14) & 0x3FFF) + 1,
            packed_mips,
            non_tail_mips,
            mip_count: packed_mips + non_tail_mips,
            dxgi_format: (b >> 3) & 0x7F,
            depth_or_slices: ((b >> 10) & 0x7FF) + 1,
            dimension: (b >> 21) & 3,
            mode: b >> 23,
            page,
            virtual_base: u64::from(page) * 4096,
            stream_meta: c >> 21,
            is_unmapped: page == 0 || page == 0x1F_FFFF,
            name_hash,
        }
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// Parses the decoded ETPF chunk (chunk 0 of the store).
pub fn parse_etpf(meta: &[u8]) -> Result<EtpfIndex, String> {
    if meta.len() < 16 || meta[0..4] != ETPF_MAGIC {
        return Err("first chunk is not ETPF".to_owned());
    }
    let version = u32_at(meta, 4);
    let count = u32_at(meta, 8);
    let descriptor_area_size = u32_at(meta, 12);
    if count > MAX_ETPF_TEXTURES {
        return Err(format!("ETPF record count too large: {count}"));
    }
    let count = count as usize;
    let hashes = 16 + count * 16;
    if meta.len() < hashes + count * 8 {
        return Err(format!("ETPF chunk too short for {count} records ({} bytes)", meta.len()));
    }
    let mut descriptors = Vec::with_capacity(count);
    for i in 0..count {
        let at = 16 + i * 16;
        let raw = [u32_at(meta, at), u32_at(meta, at + 4), u32_at(meta, at + 8), u32_at(meta, at + 12)];
        let hash = u64::from_le_bytes(meta[hashes + i * 8..hashes + i * 8 + 8].try_into().unwrap());
        descriptors.push(EtpfTextureDescriptor::from_raw(i, raw, hash));
    }
    Ok(EtpfIndex { version, descriptor_area_size, descriptors })
}

/// For every mapped record, its span: from its `virtual_base` to the next greater
/// mapped `virtual_base`, or to the end of the virtual stream. Unmapped records get `None`.
pub fn record_spans(descriptors: &[EtpfTextureDescriptor], virtual_size: u64) -> Vec<Option<(u64, u64)>> {
    let mut bases: Vec<u64> = descriptors.iter().filter(|d| !d.is_unmapped).map(|d| d.virtual_base).collect();
    bases.sort_unstable();
    bases.dedup();
    descriptors
        .iter()
        .map(|d| {
            if d.is_unmapped {
                return None;
            }
            let i = bases.binary_search(&d.virtual_base).ok()?;
            Some((d.virtual_base, bases.get(i + 1).copied().unwrap_or(virtual_size)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_record_1_of_ttdb_graphics() {
        // span_index.csv: descriptor_a 1007C03F, descriptor_b 012000E0, id 0000000D -> RGBA8 64x32, mode 2, page 13.
        let mut meta = Vec::new();
        meta.extend_from_slice(b"ETPF");
        for v in [634u32, 1, 16, 0x1007_C03F, 0x0120_00E0, 0x0000_000D, 0] {
            meta.extend_from_slice(&v.to_le_bytes());
        }
        meta.extend_from_slice(&0x0074_FB2A_5C06_4239u64.to_le_bytes());
        let idx = parse_etpf(&meta).unwrap();
        let d = &idx.descriptors[0];
        assert_eq!((d.width, d.height, d.dxgi_format, d.mode, d.page), (64, 32, 28, 2, 13));
        assert_eq!((d.packed_mips, d.non_tail_mips, d.depth_or_slices), (1, 0, 1));
        assert_eq!(d.name_hash, 0x0074_FB2A_5C06_4239);
    }
}
