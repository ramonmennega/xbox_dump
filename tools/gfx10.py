"""Gfx10 (RDNA2) standard-swizzle "S" layouts for 2D surfaces.

Evidence level: strong candidate. Bit patterns were recovered or checked
against the game data (see the tables), and the size model below reproduces
the observed span sizes. Nothing here was checked against AMD's addrlib.

Address bits are listed from bit 0 upward, after the element-size bits.
"""
import numpy as np

# element bytes -> address bits for a 4 KiB block. The first group is the
# 256 B micro block. 4-byte row: recovered by search. 8- and 16-byte rows:
# confirmed by clean decodes (record 43 BC1, record 7 BC7).
_PATTERNS_4K = {
    1: "X0 X1 X2 X3 Y0 Y1 Y2 Y3 | Y4 X4 Y5 X5",   # from memory of addrlib, untested
    2: "X0 X1 X2 Y0 Y1 Y2 X3 | Y3 X4 Y4 X5",      # from memory of addrlib, untested
    4: "X0 X1 Y0 Y1 Y2 X2 | Y3 X3 Y4 X4",
    8: "X0 Y0 Y1 X1 X2 | Y2 X3 Y3 X4",
    16: "Y0 Y1 X0 X1 | Y2 X2 Y3 X3",
}
# 64 KiB blocks use different low bits. All three rows were recovered by a
# smoothness search (RGBA8 256x256, BC4 1024x1024, BC7 512x512).
_PATTERNS_64K = {
    4: "X0 X1 Y0 Y1 X2 Y2 Y3 X3 Y4 X4 Y5 X5 Y6 X6",
    8: "X0 Y0 X1 X2 Y1 Y2 X3 Y3 X4 Y4 X5 Y5 X6",
    16: "X0 Y0 X1 Y1 Y2 X2 Y3 X3 Y4 X4 Y5 X5",
}
BLOCK_BYTES = {"4K": 4096, "64K": 65536}


def pattern(elem_bytes, block):
    table = _PATTERNS_64K if block == "64K" else _PATTERNS_4K
    return table[elem_bytes].replace("|", " ").split()


def block_dims(elem_bytes, block):
    bits = pattern(elem_bytes, block)
    return 1 << sum(b[0] == "X" for b in bits), 1 << sum(b[0] == "Y" for b in bits)


def block_order(elem_bytes, block):
    """index[y * block_w + x] = element number inside the swizzled block."""
    bits = pattern(elem_bytes, block)
    bw, bh = block_dims(elem_bytes, block)
    idx = np.arange(bw * bh)
    x = np.zeros_like(idx)
    y = np.zeros_like(idx)
    for pos, name in enumerate(bits):
        target = x if name[0] == "X" else y
        target |= ((idx >> pos) & 1) << int(name[1:])
    order = np.empty_like(idx)
    order[y * bw + x] = idx
    return order, bw, bh


def align(v, a):
    return (v + a - 1) // a * a


def mip_layout(elems_w, elems_h, mip_count, elem_bytes, block):
    """Per-mip (offset, pitch, rows, in_tail, w, h) for one slice, plus slice size.

    Gfx10 stores the chain in reverse: the mip tail block first, mip 0 last.
    """
    bw, bh = block_dims(elem_bytes, block)
    bsize = BLOCK_BYTES[block]
    tail_w, tail_h = bw // 2, bh  # observed: width halves
    dims = [(max(elems_w >> l, 1), max(elems_h >> l, 1)) for l in range(mip_count)]
    first_tail = mip_count
    for l, (w, h) in enumerate(dims):
        if w <= tail_w and h <= tail_h:
            first_tail = l
            break
    max_in_tail = {4096: 8, 65536: 12}[bsize]
    mips = [None] * mip_count
    offset = 0
    if first_tail < mip_count:
        for l in range(first_tail, mip_count):
            m = max_in_tail - 1 - (l - first_tail)
            tail_off = (16 << m) if m > 6 else (m << 8)
            mips[l] = (tail_off, bw, bh, True, *dims[l])
        offset = bsize
    for l in range(first_tail - 1, -1, -1):
        w, h = dims[l]
        pitch, rows = align(w, bw), align(h, bh)
        mips[l] = (offset, pitch, rows, False, w, h)
        offset += pitch * rows * elem_bytes
    return mips, offset


def detile(data, mip, elem_bytes, block):
    """Returns linear element bytes (h rows of w elements) for one mip."""
    offset, pitch, rows, in_tail, w, h = mip
    order, bw, bh = block_order(elem_bytes, block)
    if in_tail:
        # The mip sits at a byte offset inside one swizzled block.
        start = offset // elem_bytes
        buf = np.frombuffer(data, np.uint8, bw * bh * elem_bytes).reshape(-1, elem_bytes)
        lin_y, lin_x = np.divmod(np.argsort(order), bw)  # element number -> (y, x)
        ox, oy = lin_x[start], lin_y[start]
        ys, xs = np.mgrid[oy:oy + h, ox:ox + w]
        return buf[order[ys * bw + xs]].reshape(h, w, elem_bytes).tobytes()
    size = pitch * rows * elem_bytes
    buf = np.frombuffer(data, np.uint8, size, offset).reshape(
        rows // bh, pitch // bw, bw * bh, elem_bytes)
    lin = buf[:, :, order, :].reshape(rows // bh, pitch // bw, bh, bw, elem_bytes)
    lin = lin.transpose(0, 2, 1, 3, 4).reshape(rows, pitch, elem_bytes)
    return lin[:h, :w].tobytes()
