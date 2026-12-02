use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const ETPF_MAGIC: [u8; 4] = *b"ETPF";
pub const EXPECTED_ETPF_VERSION: u32 = 634;
pub const MAX_ETPF_TEXTURES: u32 = 131_072;
pub const MAX_TEXTURE_DIM: u32 = 16_384;

#[derive(Debug, Clone)]
pub struct EtpfTextureDescriptor {
    pub index: usize,
    pub width: u32,
    pub height: u32,
    pub packed_mips: u32,
    pub non_tail_mips: u32,
    pub mip_count: u32,
    pub dxgi_format: u32,
    pub depth_or_slices: u32,
    pub dimension: u32,
    pub mode: u32,
    pub virtual_base: u64,
    pub stream_meta: u32,
    pub stream_extra: u32,
    pub is_unmapped: bool,
}

#[derive(Debug, Clone)]
pub struct MappedTextureAllocation {
    pub descriptor: EtpfTextureDescriptor,
    pub virtual_start: u64,
    pub virtual_end: u64,
}

#[derive(Debug, Clone)]
pub struct EtpfIndex {
    pub version: u32,
    pub texture_count: u32,
    pub descriptor_area_size: u32,
    pub descriptors: Vec<EtpfTextureDescriptor>,
}

pub fn parse_etpf_index(
    path: &Path,
    etpf_offset: u64,
    file_len: u64,
) -> Result<EtpfIndex, String> {
    let hdr_end = etpf_offset
        .checked_add(16)
        .ok_or_else(|| "ETPF header offset overflow".to_owned())?;
    if hdr_end > file_len {
        return Err("ETPF header exceeds file length".to_owned());
    }

    let mut file = File::open(path)
        .map_err(|e| format!("failed opening {} for ETPF index: {e}", path.display()))?;
    file.seek(SeekFrom::Start(etpf_offset))
        .map_err(|e| format!("failed seeking to ETPF offset 0x{etpf_offset:X}: {e}"))?;

    let mut hdr = [0u8; 16];
    file.read_exact(&mut hdr)
        .map_err(|e| format!("failed reading ETPF header: {e}"))?;

    if hdr[0..4] != ETPF_MAGIC {
        return Err(format!("invalid ETPF magic: {:02X?}", &hdr[0..4]));
    }

    let version = u32::from_le_bytes(hdr[0x04..0x08].try_into().unwrap());
    if version != EXPECTED_ETPF_VERSION {
        return Err(format!(
            "unsupported ETPF version {version} (expected {EXPECTED_ETPF_VERSION})"
        ));
    }

    let texture_count = u32::from_le_bytes(hdr[0x08..0x0c].try_into().unwrap());
    let descriptor_area_size = u32::from_le_bytes(hdr[0x0c..0x10].try_into().unwrap());

    if texture_count > MAX_ETPF_TEXTURES {
        return Err(format!("ETPF texture_count too large: {texture_count}"));
    }

    let required_bytes = u64::from(texture_count)
        .checked_mul(16)
        .ok_or_else(|| "ETPF descriptor table size overflow".to_owned())?;

    if u64::from(descriptor_area_size) < required_bytes {
        return Err(format!(
            "ETPF descriptor_area_size ({descriptor_area_size}) smaller than {texture_count} * 16 ({required_bytes})"
        ));
    }

    let desc_start = hdr_end;
    let desc_end = desc_start
        .checked_add(u64::from(descriptor_area_size))
        .ok_or_else(|| "ETPF descriptor area end overflow".to_owned())?;
    if desc_end > file_len {
        return Err(format!(
            "ETPF descriptor area 0x{desc_start:X}..0x{desc_end:X} exceeds file_len {file_len}"
        ));
    }

    file.seek(SeekFrom::Start(desc_start))
        .map_err(|e| format!("failed seeking to ETPF descriptors: {e}"))?;
    let mut raw_descs = vec![0u8; (texture_count as usize) * 16];
    file.read_exact(&mut raw_descs)
        .map_err(|e| format!("failed reading ETPF descriptors: {e}"))?;

    let mut descriptors = Vec::with_capacity(texture_count as usize);
    for i in 0..(texture_count as usize) {
        let base = i * 16;
        let a = u32::from_le_bytes(raw_descs[base..base + 4].try_into().unwrap());
        let b = u32::from_le_bytes(raw_descs[base + 4..base + 8].try_into().unwrap());
        let c = u32::from_le_bytes(raw_descs[base + 8..base + 12].try_into().unwrap());
        let d = u32::from_le_bytes(raw_descs[base + 12..base + 16].try_into().unwrap());

        let width = (a & 0x3fff) + 1;
        let height = ((a >> 14) & 0x3fff) + 1;
        let packed_mips = a >> 28;

        let non_tail_mips = b & 0x7;
        let mip_count = packed_mips + non_tail_mips;
        let dxgi_format = (b >> 3) & 0x7f;
        let depth_or_slices = ((b >> 10) & 0x7ff) + 1;
        let dimension = (b >> 21) & 0x3;
        let mode = b >> 23;

        let vpage = c & 0x1f_ffff;
        let virtual_base = u64::from(vpage) * 4096;
        let stream_meta = c >> 21;
        let stream_extra = d;

        let is_unmapped = virtual_base == 0 || vpage == 0x1f_ffff;

        descriptors.push(EtpfTextureDescriptor {
            index: i,
            width,
            height,
            packed_mips,
            non_tail_mips,
            mip_count,
            dxgi_format,
            depth_or_slices,
            dimension,
            mode,
            virtual_base,
            stream_meta,
            stream_extra,
            is_unmapped,
        });
    }

    Ok(EtpfIndex {
        version,
        texture_count,
        descriptor_area_size,
        descriptors,
    })
}

/// Resolves virtual spans from each mapped descriptor's `virtual_base` to the next
/// greater mapped `virtual_base`, or to `rds5_virtual_size` for the final span.
pub fn resolve_mapped_allocations(
    descriptors: &[EtpfTextureDescriptor],
    rds5_virtual_size: u64,
) -> Result<Vec<MappedTextureAllocation>, String> {
    let mut mapped: Vec<&EtpfTextureDescriptor> = descriptors
        .iter()
        .filter(|d| !d.is_unmapped)
        .collect();

    mapped.sort_by_key(|d| d.virtual_base);

    let mut out = Vec::with_capacity(mapped.len());
    for (idx, desc) in mapped.iter().enumerate() {
        if desc.width == 0 || desc.height == 0 || desc.width > MAX_TEXTURE_DIM || desc.height > MAX_TEXTURE_DIM {
            return Err(format!(
                "descriptor {} has invalid dimensions {}x{}",
                desc.index, desc.width, desc.height
            ));
        }
        if desc.mip_count == 0 || desc.mip_count > 16 {
            return Err(format!(
                "descriptor {} has invalid mip_count {}",
                desc.index, desc.mip_count
            ));
        }
        if desc.virtual_base >= rds5_virtual_size {
            return Err(format!(
                "descriptor {} virtual_base 0x{:X} >= rds5_virtual_size 0x{:X}",
                desc.index, desc.virtual_base, rds5_virtual_size
            ));
        }

        let next_greater_base = mapped[idx + 1..]
            .iter()
            .find(|other| other.virtual_base > desc.virtual_base)
            .map(|other| other.virtual_base)
            .unwrap_or(rds5_virtual_size);

        if next_greater_base <= desc.virtual_base {
            return Err(format!(
                "descriptor {} has empty virtual span 0x{:X}..0x{:X}",
                desc.index, desc.virtual_base, next_greater_base
            ));
        }

        out.push(MappedTextureAllocation {
            descriptor: (*desc).clone(),
            virtual_start: desc.virtual_base,
            virtual_end: next_greater_base,
        });
    }

    Ok(out)
}