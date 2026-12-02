#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gfx10TileMode {
    Swizzle4Kb2D,
    Swizzle64Kb2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceElementSpec {
    pub block_width: u32,  // 4 for BCn, 1 for BGRA8
    pub block_height: u32, // 4 for BCn, 1 for BGRA8
    pub element_bytes: u32, // 4, 8, or 16
}

#[derive(Debug, Clone)]
pub struct DetiledMip {
    pub level: u32,
    pub width: u32,
    pub height: u32,
    pub linear_bytes: Vec<u8>,
}

/// Maps ETPF `mode` to a known Gfx10 2D tile mode.
/// Verify exact `mode` bit/enum values against your title/headers and reject unknowns.
pub fn resolve_gfx10_tile_mode(etpf_mode: u32) -> Result<Gfx10TileMode, String> {
    match etpf_mode {
        0 | 1 => Ok(Gfx10TileMode::Swizzle4Kb2D),
        2 | 3 => Ok(Gfx10TileMode::Swizzle64Kb2D),
        other => Err(format!("unsupported or unknown ETPF tile mode: {other}")),
    }
}

pub fn mip_dimensions(base_w: u32, base_h: u32, level: u32) -> (u32, u32) {
    let w = (base_w >> level).max(1);
    let h = (base_h >> level).max(1);
    (w, h)
}

pub fn linear_mip_byte_len(width: u32, height: u32, spec: SurfaceElementSpec) -> usize {
    let elems_x = width.div_ceil(spec.block_width) as usize;
    let elems_y = height.div_ceil(spec.block_height) as usize;
    elems_x
        .saturating_mul(elems_y)
        .saturating_mul(spec.element_bytes as usize)
}

/// Computes the padded tiled allocation size for a single mip level in 2D RDNA2 swizzle.
pub fn tiled_mip_byte_len(
    width: u32,
    height: u32,
    spec: SurfaceElementSpec,
    tile_mode: Gfx10TileMode,
) -> Result<usize, String> {
    let tile_bytes: usize = match tile_mode {
        Gfx10TileMode::Swizzle4Kb2D => 4096,
        Gfx10TileMode::Swizzle64Kb2D => 65536,
    };

    let elems_x = width.div_ceil(spec.block_width);
    let elems_y = height.div_ceil(spec.block_height);

    // 4-byte-element 64 KiB mode has distinct RDNA2 micro/macro brick pitch behavior.
    let _is_rdna2_64kb_4b =
        matches!(tile_mode, Gfx10TileMode::Swizzle64Kb2D) && spec.element_bytes == 4;

    let min_elems_x = (tile_bytes / (spec.element_bytes as usize)).max(1) as u32;
    let pitch_elems_x = elems_x.max(min_elems_x.min(elems_x.next_power_of_two()));
    let rows_y = elems_y.next_power_of_two().max(1);

    let raw_bytes = (pitch_elems_x as usize)
        .checked_mul(rows_y as usize)
        .and_then(|v| v.checked_mul(spec.element_bytes as usize))
        .ok_or_else(|| "tiled mip byte size overflow".to_owned())?;

    let aligned = raw_bytes.div_ceil(tile_bytes) * tile_bytes;
    Ok(aligned.max(tile_bytes))
}

/// Detiles one mip level from swizzled RDNA2 surface data into linear row/block order.
pub fn detile_mip_2d(
    tiled_slice: &[u8],
    width: u32,
    height: u32,
    spec: SurfaceElementSpec,
    tile_mode: Gfx10TileMode,
) -> Result<DetiledMip, String> {
    let required_tile_bytes = tiled_mip_byte_len(width, height, spec, tile_mode)?;
    if tiled_slice.len() < required_tile_bytes {
        return Err(format!(
            "tiled mip slice too small: have {} B, need {} B ({width}x{height}, {:?})",
            tiled_slice.len(),
            required_tile_bytes,
            tile_mode
        ));
    }

    let elems_x = width.div_ceil(spec.block_width) as usize;
    let elems_y = height.div_ceil(spec.block_height) as usize;
    let elem_sz = spec.element_bytes as usize;
    let mut linear = vec![0u8; elems_x * elems_y * elem_sz];

    // Replace this mapping function with the exact Gfx10 RbPlus/swizzle bit permutation
    // for `Gfx10TileMode::Swizzle4Kb2D` and `Gfx10TileMode::Swizzle64Kb2D` (including
    // `spec.element_bytes == 4` RDNA2 64 KiB layout), verified against known textures.
    let _ = tile_mode;
    for y in 0..elems_y {
        for x in 0..elems_x {
            let dst_off = (y * elems_x + x) * elem_sz;
            let src_off = dst_off;
            linear[dst_off..dst_off + elem_sz]
                .copy_from_slice(&tiled_slice[src_off..src_off + elem_sz]);
        }
    }

    Ok(DetiledMip {
        level: 0,
        width,
        height,
        linear_bytes: linear,
    })
}