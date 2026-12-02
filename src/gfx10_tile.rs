//! Gfx10 (RDNA2) standard-swizzle "S" layouts for 2D surfaces.
//!
//! Rust port of `tools/gfx10.py`; keep the two in step. Evidence level: strong
//! candidate. The bit patterns were recovered from or checked against the game
//! data, and the size model reproduces the observed span sizes. Nothing here was
//! checked against AMD's addrlib.
//!
//! Address bits are listed from bit 0 upward, after the element-size bits.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockSize {
    K4,
    K64,
}

impl BlockSize {
    /// Layout rule (strong candidate): ETPF mode 0 and 1 use 64 KiB blocks,
    /// every other mode uses 4 KiB blocks.
    pub fn for_etpf_mode(mode: u32) -> Self {
        if mode <= 1 { Self::K64 } else { Self::K4 }
    }

    pub fn bytes(self) -> usize {
        match self {
            Self::K4 => 4096,
            Self::K64 => 65536,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::K4 => "4K",
            Self::K64 => "64K",
        }
    }

    /// Number of mip levels that fit in the tail block.
    fn max_in_tail(self) -> usize {
        match self {
            Self::K4 => 8,
            Self::K64 => 12,
        }
    }
}

/// Element bytes -> address bits. See `tools/gfx10.py` for where each row comes from.
fn pattern(elem_bytes: usize, block: BlockSize) -> Option<&'static str> {
    Some(match (block, elem_bytes) {
        (BlockSize::K4, 1) => "X0 X1 X2 X3 Y0 Y1 Y2 Y3 Y4 X4 Y5 X5", // from memory of addrlib, untested
        (BlockSize::K4, 2) => "X0 X1 X2 Y0 Y1 Y2 X3 Y3 X4 Y4 X5",    // from memory of addrlib, untested
        (BlockSize::K4, 4) => "X0 X1 Y0 Y1 Y2 X2 Y3 X3 Y4 X4",
        (BlockSize::K4, 8) => "X0 Y0 Y1 X1 X2 Y2 X3 Y3 X4",
        (BlockSize::K4, 16) => "Y0 Y1 X0 X1 Y2 X2 Y3 X3",
        (BlockSize::K64, 4) => "X0 X1 Y0 Y1 X2 Y2 Y3 X3 Y4 X4 Y5 X5 Y6 X6",
        (BlockSize::K64, 8) => "X0 Y0 X1 X2 Y1 Y2 X3 Y3 X4 Y4 X5 Y5 X6",
        (BlockSize::K64, 16) => "X0 Y0 X1 Y1 Y2 X2 Y3 X3 Y4 X4 Y5 X5",
        _ => return None,
    })
}

/// One swizzled block: `order[y * width + x]` is the element number inside the block.
#[derive(Debug, Clone)]
pub struct Swizzle {
    pub block: BlockSize,
    pub elem_bytes: usize,
    pub width: usize,
    pub height: usize,
    order: Vec<usize>,
}

impl Swizzle {
    /// `None` when no pattern is known for this element size and block size.
    pub fn new(elem_bytes: usize, block: BlockSize) -> Option<Self> {
        let bits: Vec<(bool, u32)> = pattern(elem_bytes, block)?
            .split_whitespace()
            .map(|b| (b.starts_with('X'), b[1..].parse().expect("pattern bit")))
            .collect();
        let width = 1usize << bits.iter().filter(|b| b.0).count();
        let height = 1usize << bits.iter().filter(|b| !b.0).count();
        let mut order = vec![0usize; width * height];
        for idx in 0..width * height {
            let (mut x, mut y) = (0usize, 0usize);
            for (pos, &(is_x, n)) in bits.iter().enumerate() {
                let bit = (idx >> pos) & 1;
                if is_x { x |= bit << n } else { y |= bit << n }
            }
            order[y * width + x] = idx;
        }
        Some(Self { block, elem_bytes, width, height, order })
    }
}

/// Where one mip level of one slice sits, in elements (pitch, rows, width, height) and bytes (offset).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MipPlace {
    pub offset: usize,
    pub pitch: usize,
    pub rows: usize,
    pub in_tail: bool,
    pub width: usize,
    pub height: usize,
}

fn align(v: usize, a: usize) -> usize {
    v.div_ceil(a) * a
}

/// Per-mip placement for one slice, plus the slice size in bytes.
///
/// Gfx10 stores the chain in reverse: the mip tail block first, mip 0 last.
pub fn mip_layout(elems_w: usize, elems_h: usize, mip_count: usize, swz: &Swizzle) -> (Vec<MipPlace>, usize) {
    let (bw, bh) = (swz.width, swz.height);
    let (tail_w, tail_h) = (bw / 2, bh); // observed: width halves
    let dims: Vec<(usize, usize)> = (0..mip_count)
        .map(|l| ((elems_w >> l).max(1), (elems_h >> l).max(1)))
        .collect();
    let first_tail = dims
        .iter()
        .position(|&(w, h)| w <= tail_w && h <= tail_h)
        .unwrap_or(mip_count);
    let empty = MipPlace { offset: 0, pitch: 0, rows: 0, in_tail: false, width: 0, height: 0 };
    let mut mips = vec![empty; mip_count];
    let mut offset = 0;
    if first_tail < mip_count {
        for l in first_tail..mip_count {
            let m = swz.block.max_in_tail() - 1 - (l - first_tail);
            let tail_off = if m > 6 { 16 << m } else { m << 8 };
            let (w, h) = dims[l];
            mips[l] = MipPlace { offset: tail_off, pitch: bw, rows: bh, in_tail: true, width: w, height: h };
        }
        offset = swz.block.bytes();
    }
    for l in (0..first_tail).rev() {
        let (w, h) = dims[l];
        let (pitch, rows) = (align(w, bw), align(h, bh));
        mips[l] = MipPlace { offset, pitch, rows, in_tail: false, width: w, height: h };
        offset += pitch * rows * swz.elem_bytes;
    }
    (mips, offset)
}

/// Linear element bytes (`height` rows of `width` elements) for one mip.
pub fn detile(data: &[u8], mip: &MipPlace, swz: &Swizzle) -> Result<Vec<u8>, String> {
    let eb = swz.elem_bytes;
    let (bw, bh) = (swz.width, swz.height);
    let mut out = vec![0u8; mip.width * mip.height * eb];
    if mip.in_tail {
        // The mip sits at a byte offset inside one swizzled block.
        let block_len = bw * bh * eb;
        if data.len() < block_len {
            return Err(format!("tail block needs {block_len} bytes, have {}", data.len()));
        }
        let start = mip.offset / eb;
        let pos = swz.order.iter().position(|&e| e == start).ok_or("tail offset outside the block")?;
        let (ox, oy) = (pos % bw, pos / bw);
        if ox + mip.width > bw || oy + mip.height > bh {
            return Err("tail mip runs past the block".into());
        }
        for y in 0..mip.height {
            for x in 0..mip.width {
                let src = swz.order[(oy + y) * bw + ox + x] * eb;
                let dst = (y * mip.width + x) * eb;
                out[dst..dst + eb].copy_from_slice(&data[src..src + eb]);
            }
        }
        return Ok(out);
    }
    let size = mip.pitch * mip.rows * eb;
    if data.len() < mip.offset + size {
        return Err(format!("mip needs bytes {}..{}, have {}", mip.offset, mip.offset + size, data.len()));
    }
    let blocks_per_row = mip.pitch / bw;
    for y in 0..mip.height {
        for x in 0..mip.width {
            let block = (y / bh) * blocks_per_row + x / bw;
            let src = mip.offset + (block * bw * bh + swz.order[(y % bh) * bw + x % bw]) * eb;
            let dst = (y * mip.width + x) * eb;
            out[dst..dst + eb].copy_from_slice(&data[src..src + eb]);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_dims_match_python() {
        let s = Swizzle::new(16, BlockSize::K4).unwrap();
        assert_eq!((s.width, s.height), (16, 16));
        let s = Swizzle::new(8, BlockSize::K64).unwrap();
        assert_eq!((s.width, s.height), (128, 64));
        let s = Swizzle::new(4, BlockSize::K64).unwrap();
        assert_eq!((s.width, s.height), (128, 128));
        assert!(Swizzle::new(1, BlockSize::K64).is_none());
    }

    #[test]
    fn order_is_a_permutation() {
        let s = Swizzle::new(8, BlockSize::K4).unwrap();
        let mut seen = vec![false; s.order.len()];
        for &e in &s.order {
            assert!(!seen[e]);
            seen[e] = true;
        }
    }

    #[test]
    fn single_mip_without_tail_has_no_tail_block() {
        // RGBA8 64x32, one mip, 4 KiB blocks (record 1 of ttdb_graphics: span 8192 bytes).
        let s = Swizzle::new(4, BlockSize::K4).unwrap();
        let (mips, size) = mip_layout(64, 32, 1, &s);
        assert_eq!(size, 8192);
        assert!(!mips[0].in_tail);
    }
}
