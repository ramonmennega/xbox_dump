//! Textures of an RDS5 (`.ttpf`) store, decoded to RGBA for the viewer.
//!
//! Rust port of the verified Python pipeline: `tools/ttpf.py` (formats, spans),
//! `tools/preview_spans.py` (which records can be shown, mip 0 / slice 0 only),
//! `tools/gfx10.py` (detiling, see `gfx10_tile.rs`) and `tools/bcdecode.py`
//! (texels -> pixels). Block decoding uses bcpack-rs.

use std::collections::HashMap;
use std::path::Path;

use crate::etpf::{parse_etpf, record_spans, EtpfTextureDescriptor};
use crate::gfx10_tile::{detile, mip_layout, BlockSize, MipPlace, Swizzle};
use crate::rds5::Rds5File;
use crate::scanner::LoadedImage;

/// DXGI code -> (name, block size in pixels, bytes per block or pixel). Same table as `tools/ttpf.py`.
pub fn format_info(dxgi: u32) -> Option<(&'static str, usize, usize)> {
    Some(match dxgi {
        10 => ("RGBA16F", 1, 8),
        28 => ("RGBA8", 1, 4),
        29 => ("RGBA8_SRGB", 1, 4),
        54 => ("R16F", 1, 2),
        61 => ("R8", 1, 1),
        65 => ("A8", 1, 1),
        71 => ("BC1", 4, 8),
        72 => ("BC1_SRGB", 4, 8),
        74 => ("BC2", 4, 16),
        77 => ("BC3", 4, 16),
        78 => ("BC3_SRGB", 4, 16),
        80 => ("BC4", 4, 8),
        83 => ("BC5", 4, 16),
        87 => ("BGRA8", 1, 4),
        91 => ("BGRA8_SRGB", 1, 4),
        95 => ("BC6H", 4, 16),
        98 => ("BC7", 4, 16),
        99 => ("BC7_SRGB", 4, 16),
        _ => return None,
    })
}

/// RDS5 chunk codecs this build can decode: stored, zlib, and BCPack 1/3/4/5/7.
fn codec_supported(codec: u8) -> bool {
    matches!(codec, 0 | 8 | 1 | 3 | 4 | 5 | 7)
}

fn has_pixel_decoder(dxgi: u32) -> bool {
    matches!(dxgi, 10 | 28 | 29 | 54 | 61 | 65 | 87 | 91) || bcpack_decoder::pixels::mode_from_dxgi(dxgi).is_some()
}

/// Linear texels of mip 0 (an `elems_w` x `elems_h` grid) -> RGBA8 cropped to `width` x `height`.
pub fn texels_to_rgba(dxgi: u32, elems_w: usize, elems_h: usize, width: usize, height: usize, data: &[u8]) -> Result<Vec<u8>, String> {
    let pixels = width * height;
    let need = |n: usize| -> Result<(), String> {
        if data.len() < n { Err(format!("texel data too short: {} < {n}", data.len())) } else { Ok(()) }
    };
    match dxgi {
        28 | 29 => {
            need(pixels * 4)?;
            Ok(data[..pixels * 4].to_vec())
        }
        87 | 91 => {
            need(pixels * 4)?;
            Ok(data[..pixels * 4].chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect())
        }
        61 | 65 => {
            need(pixels)?;
            Ok(data[..pixels].iter().flat_map(|&v| [v, v, v, 255]).collect())
        }
        10 | 54 => {
            let ch = if dxgi == 10 { 4 } else { 1 };
            need(pixels * ch * 2)?;
            Ok(half_float_preview(&data[..pixels * ch * 2], ch))
        }
        _ => {
            let (mode, signed) = bcpack_decoder::pixels::mode_from_dxgi(dxgi)
                .ok_or_else(|| format!("no pixel decoder for DXGI format {dxgi}"))?;
            bcpack_decoder::pixels::blocks_to_rgba(mode, signed, data, elems_w, elems_h, width, height)
                .map_err(|e| format!("block decode failed: {e}"))
        }
    }
}

fn f16_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = (h >> 10) & 0x1F;
    let frac = f32::from(h & 0x3FF);
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 => if frac == 0.0 { sign * f32::INFINITY } else { f32::NAN },
        e => sign * (1.0 + frac / 1024.0) * 2f32.powi(i32::from(e) - 15),
    }
}

/// Same tone mapping as `tools/bcdecode.py`: RGB scaled by its 99.5th percentile, alpha dropped.
fn half_float_preview(data: &[u8], ch: usize) -> Vec<u8> {
    let clean = |v: f32| if v.is_nan() { 0.0 } else { v.clamp(f32::MIN, f32::MAX) };
    let f: Vec<f32> = data.chunks_exact(2).map(|b| clean(f16_to_f32(u16::from_le_bytes([b[0], b[1]])))).collect();
    let rgb_ch = ch.min(3);
    let mut sample: Vec<f32> = f.chunks_exact(ch).flat_map(|p| p[..rgb_ch].to_vec()).collect();
    sample.sort_by(f32::total_cmp);
    let peak = if sample.is_empty() {
        1e-6
    } else {
        // numpy's default (linear) percentile
        let rank = 0.995 * (sample.len() - 1) as f64;
        let (lo, hi) = (rank.floor() as usize, rank.ceil() as usize);
        let v = f64::from(sample[lo]) + (f64::from(sample[hi]) - f64::from(sample[lo])) * (rank - lo as f64);
        (v as f32).max(1e-6)
    };
    let to8 = |v: f32| ((v / peak).clamp(0.0, 1.0) * 255.0) as u8;
    f.chunks_exact(ch)
        .flat_map(|p| {
            if ch == 1 {
                let g = to8(p[0]);
                [g, g, g, 255]
            } else {
                [to8(p[0]), to8(p[1]), to8(p[2]), 255]
            }
        })
        .collect()
}

/// Where mip 0 of slice 0 sits inside a record's span.
#[derive(Debug, Clone)]
pub struct Layout {
    pub swizzle: Swizzle,
    pub mip0: MipPlace,
    pub elems_w: usize,
    pub elems_h: usize,
    /// Set when the layout rule is not verified for this kind of record.
    pub note: Option<&'static str>,
}

impl Layout {
    /// Detiles and decodes mip 0 from the record's span bytes.
    pub fn decode(&self, d: &EtpfTextureDescriptor, span: &[u8]) -> Result<Vec<u8>, String> {
        let linear = detile(span, &self.mip0, &self.swizzle)?;
        texels_to_rgba(d.dxgi_format, self.elems_w, self.elems_h, d.width as usize, d.height as usize, &linear)
    }
}

/// How a record is read: its layout plus the chunk indices covering its span, in order.
#[derive(Debug, Clone)]
pub struct TexturePlan {
    pub layout: Layout,
    pub chunks: Vec<usize>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct TextureRecord {
    pub desc: EtpfTextureDescriptor,
    pub span: Option<(u64, u64)>,
    /// The plan, or the reason the record cannot be shown (same wording as preview_index.csv).
    pub plan: Result<TexturePlan, String>,
}

impl TextureRecord {
    pub fn format_name(&self) -> String {
        format_info(self.desc.dxgi_format).map(|f| f.0.to_owned()).unwrap_or_else(|| format!("DXGI{}", self.desc.dxgi_format))
    }

    pub fn summary(&self) -> String {
        let d = &self.desc;
        let block = BlockSize::for_etpf_mode(d.mode).label();
        let mut s = format!("record {} {} {}x{}", d.index, self.format_name(), d.width, d.height);
        if d.depth_or_slices > 1 {
            s += &format!("x{}", d.depth_or_slices);
        }
        s += &format!(" mode {} ({block}) hash {:016X}", d.mode, d.name_hash);
        s
    }
}

pub struct TextureStore {
    pub rds: Rds5File,
    pub version: u32,
    pub records: Vec<TextureRecord>,
}

impl TextureStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let rds = Rds5File::open(path).map_err(|e| e.to_string())?;
        let meta = rds.read_chunk(0).map_err(|e| format!("ETPF chunk: {e}"))?;
        let index = parse_etpf(&meta)?;
        let chunk_by_virtual: HashMap<u64, usize> = (0..rds.chunk_count as usize)
            .filter_map(|i| rds.chunk(i).ok().map(|c| (c.virtual_offset, i)))
            .collect();
        let spans = record_spans(&index.descriptors, rds.virtual_size);
        let records = index
            .descriptors
            .into_iter()
            .zip(spans)
            .map(|(desc, span)| {
                let plan = plan_record(&rds, &chunk_by_virtual, &desc, span);
                TextureRecord { desc, span, plan }
            })
            .collect();
        Ok(Self { rds, version: index.version, records })
    }

    /// Indices of the records that can be shown.
    pub fn viewable(&self) -> Vec<usize> {
        self.records.iter().enumerate().filter(|(_, r)| r.plan.is_ok()).map(|(i, _)| i).collect()
    }

    /// Reads, detiles and decodes mip 0 of slice 0 of one record.
    pub fn decode(&self, index: usize) -> Result<LoadedImage, String> {
        let rec = self.records.get(index).ok_or("record index out of range")?;
        let plan = rec.plan.as_ref().map_err(|e| e.clone())?;
        let mut data = Vec::new();
        for &chunk in &plan.chunks {
            data.extend(self.rds.read_chunk(chunk).map_err(|e| e.to_string())?);
        }
        let rgba = plan.layout.decode(&rec.desc, &data)?;
        Ok(LoadedImage { name: rec.summary(), width: rec.desc.width, height: rec.desc.height, rgba })
    }
}

/// The chunk checks of `export_spans.py`, then the layout checks of `preview_spans.py`.
fn plan_record(
    rds: &Rds5File,
    chunk_by_virtual: &HashMap<u64, usize>,
    d: &EtpfTextureDescriptor,
    span: Option<(u64, u64)>,
) -> Result<TexturePlan, String> {
    let (start, end) = span.ok_or("unmapped")?;
    format_info(d.dxgi_format).ok_or("unknown_format")?;
    let mut chunks = Vec::new();
    let mut pos = start;
    while pos < end {
        let i = *chunk_by_virtual.get(&pos).ok_or("span does not start on a chunk")?;
        let c = rds.chunk(i).map_err(|e| e.to_string())?;
        if !codec_supported(c.codec) {
            return Err(format!("undecoded_bcpack (codec {})", c.codec));
        }
        chunks.push(i);
        pos += c.output_size;
    }
    if pos != end {
        return Err("chunks overrun span".into());
    }
    Ok(TexturePlan { layout: plan_layout(d, end - start)?, chunks })
}

/// Mirrors `preview(...)` in `tools/preview_spans.py`: which records can be shown and where mip 0 is.
pub fn plan_layout(d: &EtpfTextureDescriptor, span_bytes: u64) -> Result<Layout, String> {
    let (_, blk, eb) = format_info(d.dxgi_format).ok_or("unknown_format")?;
    if !has_pixel_decoder(d.dxgi_format) {
        return Err("no_pixel_decoder".into());
    }
    let block = BlockSize::for_etpf_mode(d.mode);
    let swizzle = Swizzle::new(eb, block).ok_or("no_swizzle_table")?;
    let (elems_w, elems_h) = ((d.width as usize).div_ceil(blk), (d.height as usize).div_ceil(blk));
    let mip_count = d.mip_count as usize;
    if mip_count == 0 {
        return Err("no mips".into());
    }
    let (mips, slice_bytes) = mip_layout(elems_w, elems_h, mip_count, &swizzle);
    let depth = d.depth_or_slices as usize;
    if (slice_bytes * depth) as u64 != span_bytes {
        return Err("size_model_mismatch".into());
    }
    let mut mip0 = mips[0];
    if depth > 1 && !mip0.in_tail {
        // Arrays: all slices' tail blocks come first, then the mip 0 planes.
        let tail = if mips.iter().any(|m| m.in_tail) { block.bytes() } else { 0 };
        if mips.iter().filter(|m| !m.in_tail).count() > 1 {
            return Err("array_multi_plane_unverified".into());
        }
        mip0.offset = tail * depth;
    }
    let note = (d.mode == 2 && blk == 1).then_some("unverified: small uncompressed mode-2 record");
    Ok(Layout { swizzle, mip0, elems_w, elems_h, note })
}

/// Halves an image (2x2 box filter) until both sides fit `max_side`.
pub fn fit_to(image: LoadedImage, max_side: u32) -> LoadedImage {
    let mut img = image;
    while img.width > max_side || img.height > max_side {
        let (w, h) = (img.width as usize, img.height as usize);
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut out = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                        sum += u32::from(img.rgba[(sy * w + sx) * 4 + c]);
                    }
                    out[(y * nw + x) * 4 + c] = (sum / 4) as u8;
                }
            }
        }
        img = LoadedImage { name: img.name, width: nw as u32, height: nh as u32, rgba: out };
    }
    img
}
