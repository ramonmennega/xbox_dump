"""Draws the sprites of a Scaleform GFx movie (DefineShape..4 placed by
DefineSprite) with the fill colours stored in the file.

  python tools/gfx_shapes.py <movie.gfx> [out.svg]

Each exported sprite becomes one cell of an SVG sheet (exact outlines); with
Pillow installed a PNG is written next to it.

Read from the file: shape outlines, solid fill colours (RGBA), line styles,
the placement matrix of every shape inside its sprite. Gradient and bitmap
fills are drawn in a flat marker colour and reported.
"""
import struct
import sys
from pathlib import Path

import gfx
from gfx import Bits

SHAPE_TAGS = {2: 1, 22: 2, 32: 3, 83: 4}


def read_rect(b):
    n = b.u(5)
    r = [b.s(n) for _ in range(4)]  # xmin, xmax, ymin, ymax
    b.align()
    return r


def read_matrix(b):
    m = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]  # a b c d tx ty
    if b.u(1):
        n = b.u(5)
        m[0], m[3] = b.s(n) / 65536, b.s(n) / 65536
    if b.u(1):
        n = b.u(5)
        m[1], m[2] = b.s(n) / 65536, b.s(n) / 65536
    n = b.u(5)
    m[4], m[5] = b.s(n), b.s(n)
    b.align()
    return m


def read_fills(data, b, version, notes):
    count = data[b.pos]
    b.pos += 1
    if count == 0xFF:
        count = struct.unpack_from("<H", data, b.pos)[0]
        b.pos += 2
    fills = []
    for _ in range(count):
        kind = data[b.pos]
        b.pos += 1
        if kind == 0x00:
            n = 4 if version >= 3 else 3
            rgba = tuple(data[b.pos:b.pos + n]) + ((255,) if n == 3 else ())
            b.pos += n
            fills.append(rgba)
        elif kind in (0x10, 0x12, 0x13):
            read_matrix(b)
            stops = data[b.pos] & 0x0F
            b.pos += 1
            first = None
            for _ in range(stops):
                n = 4 if version >= 3 else 3
                rgba = tuple(data[b.pos + 1:b.pos + 1 + n]) + ((255,) if n == 3 else ())
                first = first or rgba
                b.pos += 1 + n
            if kind == 0x13:
                b.pos += 2
            notes.add("gradient fill (drawn with its first stop colour)")
            fills.append(first or (255, 0, 255, 255))
        elif 0x40 <= kind <= 0x43:
            b.pos += 2
            read_matrix(b)
            notes.add("bitmap fill (drawn magenta)")
            fills.append((255, 0, 255, 255))
        else:
            raise ValueError(f"fill type {kind:#x}")
    return fills


def read_lines(data, b, version):
    count = data[b.pos]
    b.pos += 1
    if count == 0xFF:
        count = struct.unpack_from("<H", data, b.pos)[0]
        b.pos += 2
    lines = []
    for _ in range(count):
        width = struct.unpack_from("<H", data, b.pos)[0]
        b.pos += 2
        if version == 4:
            flags = struct.unpack_from(">H", data, b.pos)[0]
            b.pos += 2
            if (flags >> 4) & 3 == 2:  # miter join
                b.pos += 2
            if flags & 0x0800:  # has fill
                raise ValueError("line style with fill")
        n = 4 if version >= 3 else 3
        rgba = tuple(data[b.pos:b.pos + n]) + ((255,) if n == 3 else ())
        b.pos += n
        lines.append((width, rgba))
    return lines


def read_shape(data, pos, version, notes):
    """Returns (bounds, [(rgba, [loops])]) with loops as lists of ('L', x, y) / ('Q', cx, cy, x, y) after a start point."""
    b = Bits(data, pos + 2)
    bounds = read_rect(b)
    if version == 4:
        read_rect(b)
        b.pos += 1
    fills = read_fills(data, b, version, notes)
    lines = read_lines(data, b, version)
    fill_bits, line_bits = b.u(4), b.u(4)
    x = y = 0
    f0 = f1 = ln = 0
    edges = {}   # fill object -> list of (start, seg..., end)
    strokes = []
    palette = list(fills)

    def add(fill_index, start, seg, end, reverse):
        if not fill_index:
            return
        key = id(palette), fill_index
        if reverse:
            seg = ("L", *start) if seg[0] == "L" else ("Q", seg[1], seg[2], *start)
            start, end = end, start
        edges.setdefault((fill_index, tuple(palette[fill_index - 1])), []).append((start, seg, end))

    while True:
        if b.u(1) == 0:
            flags = b.u(5)
            if flags == 0:
                break
            if flags & 1:
                n = b.u(5)
                x, y = b.s(n), b.s(n)
            if flags & 2:
                f0 = b.u(fill_bits)
            if flags & 4:
                f1 = b.u(fill_bits)
            if flags & 8:
                ln = b.u(line_bits)
            if flags & 16:
                b.align()
                palette = read_fills(data, b, version, notes)
                lines = read_lines(data, b, version)
                fill_bits, line_bits = b.u(4), b.u(4)
                notes.add("style change inside a shape")
        else:
            start = (x, y)
            if b.u(1):
                n = b.u(4) + 2
                if b.u(1):
                    dx, dy = b.s(n), b.s(n)
                elif b.u(1):
                    dx, dy = 0, b.s(n)
                else:
                    dx, dy = b.s(n), 0
                x, y = x + dx, y + dy
                seg = ("L", x, y)
            else:
                n = b.u(4) + 2
                cx, cy = x + b.s(n), y + b.s(n)
                x, y = cx + b.s(n), cy + b.s(n)
                seg = ("Q", cx, cy, x, y)
            add(f1, start, seg, (x, y), False)
            add(f0, start, seg, (x, y), True)
            if ln:
                strokes.append((lines[ln - 1], start, seg))
    if strokes:
        notes.add("line styles present (not drawn)")
    out = []
    for (_, rgba), segs in edges.items():
        # chain the edges of one fill into closed loops by matching end points
        by_start = {}
        for e in segs:
            by_start.setdefault(e[0], []).append(e)
        loops = []
        while by_start:
            start = next(iter(by_start))
            loop, at = [("M", *start)], start
            while at in by_start:
                e = by_start[at].pop()
                if not by_start[at]:
                    del by_start[at]
                loop.append(e[1])
                at = e[2]
                if at == start:
                    break
            loops.append(loop)
        out.append((rgba, loops))
    return bounds, out


def read_movie(data):
    """Returns (shapes {id: (bounds, fills)}, sprites {id: [(char id, matrix)]}, exports {id: name}, notes)."""
    header, tags = gfx.read_tags(data)
    shapes, sprites, exports, notes = {}, {}, {}, set()
    for code, p, size in tags:
        if code in SHAPE_TAGS:
            shapes[struct.unpack_from("<H", data, p)[0]] = read_shape(data, p, SHAPE_TAGS[code], notes)
        elif code == 39:
            sid = struct.unpack_from("<H", data, p)[0]
            q, placed = p + 4, []
            while q < p + size:
                head = struct.unpack_from("<H", data, q)[0]
                c, n = head >> 6, head & 0x3F
                q += 2
                if n == 0x3F:
                    n = struct.unpack_from("<I", data, q)[0]
                    q += 4
                if c in (26, 70):
                    flags = data[q]
                    r = q + (4 if c == 70 else 3)
                    char = None
                    if flags & 0x02:
                        char = struct.unpack_from("<H", data, r)[0]
                        r += 2
                    matrix = read_matrix(Bits(data, r)) if flags & 0x04 else [1, 0, 0, 1, 0, 0]
                    depth = struct.unpack_from("<H", data, q + (2 if c == 70 else 1))[0]
                    if flags & 0x08:
                        notes.add("colour transform on a placed shape (not applied)")
                    if char is not None:
                        placed.append((depth, char, matrix))
                elif c not in (0, 1, 43):
                    notes.add(f"sprite tag {gfx.TAG_NAMES.get(c, c)} (ignored)")
                q += n
            sprites[sid] = [(char, m) for _, char, m in sorted(placed, key=lambda t: t[0])]
        elif code in (56, 76):
            count, q = struct.unpack_from("<H", data, p)[0], p + 2
            for _ in range(count):
                cid = struct.unpack_from("<H", data, q)[0]
                end = data.index(b"\0", q + 2)
                exports[cid] = data[q + 2:end].decode("latin1").rsplit(".", 1)[-1]
                q = end + 1
    return shapes, sprites, exports, notes


def flatten_sprite(sid, shapes, sprites, matrix=(1, 0, 0, 1, 0, 0)):
    """[(rgba, loops in sprite coordinates)] for a sprite, following nested sprites."""
    out = []
    for char, m in sprites[sid]:
        a, b_, c, d, tx, ty = m
        A, B, C, D, TX, TY = matrix
        combo = (A * a + C * b_, B * a + D * b_, A * c + C * d, B * c + D * d, A * tx + C * ty + TX, B * tx + D * ty + TY)
        if char in sprites:
            out += flatten_sprite(char, shapes, sprites, combo)
        elif char in shapes:
            a, b_, c, d, tx, ty = combo
            pt = lambda x, y: (a * x + c * y + tx, b_ * x + d * y + ty)
            for rgba, loops in shapes[char][1]:
                moved = [[(seg[0],) + sum((pt(seg[i], seg[i + 1]) for i in range(1, len(seg), 2)), ()) for seg in loop]
                         for loop in loops]
                out.append((rgba, moved))
    return out


def main():
    src = Path(sys.argv[1])
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else src.with_name(src.stem + "_sheet.svg")
    shapes, sprites, exports, notes = read_movie(src.read_bytes())
    key = lambda item: [int(t) if t.isdigit() else t for t in item[1].replace("_", " ").split()]
    cells = [(name, flatten_sprite(cid, shapes, sprites)) for cid, name in sorted(exports.items(), key=key) if cid in sprites]
    CELL, COLS, PAD = 150, 8, 14
    rows = (len(cells) + COLS - 1) // COLS
    W, H = COLS * CELL, rows * (CELL + 22)
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}">',
           '<rect width="100%" height="100%" fill="#20202c"/>']
    layout = []
    for i, (name, parts) in enumerate(cells):
        pts = [(seg[j], seg[j + 1]) for _, loops in parts for loop in loops for seg in loop for j in range(1, len(seg), 2)]
        if not pts:
            continue
        x0, x1 = min(p[0] for p in pts), max(p[0] for p in pts)
        y0, y1 = min(p[1] for p in pts), max(p[1] for p in pts)
        scale = (CELL - 2 * PAD) / max(x1 - x0, y1 - y0, 1)
        ox = (i % COLS) * CELL + PAD - x0 * scale + (CELL - 2 * PAD - (x1 - x0) * scale) / 2
        oy = (i // COLS) * (CELL + 22) + PAD - y0 * scale + (CELL - 2 * PAD - (y1 - y0) * scale) / 2
        layout.append((name, parts, scale, ox, oy, (x1 - x0) / 20, (y1 - y0) / 20))
        for rgba, loops in parts:
            d = "".join("".join(seg[0] + " ".join(f"{v * scale + (ox if k % 2 == 0 else oy):.2f}" for k, v in enumerate(seg[1:]))
                                for seg in loop) + "Z" for loop in loops)
            svg.append(f'<path fill="#{rgba[0]:02x}{rgba[1]:02x}{rgba[2]:02x}" fill-opacity="{rgba[3] / 255:.3f}" fill-rule="evenodd" d="{d}"/>')
        svg.append(f'<text x="{(i % COLS) * CELL + CELL / 2}" y="{(i // COLS) * (CELL + 22) + CELL + 12}" text-anchor="middle" '
                   f'font-family="monospace" font-size="12" fill="#9aa">{name.replace("Main_", "")}</text>')
    svg.append("</svg>")
    out.write_text("\n".join(svg))
    print(out, len(cells), "sprites;", "notes:", sorted(notes) or "none")
    colours = {}
    for name, parts in cells:
        for rgba, _ in parts:
            colours[rgba] = colours.get(rgba, 0) + 1
    print("fill colours (RGBA: uses):", sorted(colours.items(), key=lambda t: -t[1]))
    for name, parts, scale, ox, oy, w, h in layout[:6]:
        print(f"  {name}: {w:.1f} x {h:.1f} px, fills {[rgba for rgba, _ in parts]}")

    try:
        from PIL import Image, ImageChops, ImageDraw, ImageFont
    except ImportError:
        return
    AA = 3
    img = Image.new("RGBA", (W * AA, H * AA), (32, 32, 44, 255))
    for name, parts, scale, ox, oy, _, _ in layout:
        for rgba, loops in parts:
            mask = Image.new("1", img.size, 0)
            for loop in loops:
                pts, px, py = [], 0, 0
                for seg in loop:
                    if seg[0] == "Q":
                        _, cx, cy, x, y = seg
                        for t in (0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0):
                            u = 1 - t
                            pts.append(((u * u * px + 2 * u * t * cx + t * t * x) * scale + ox, (u * u * py + 2 * u * t * cy + t * t * y) * scale + oy))
                    else:
                        x, y = seg[1], seg[2]
                        pts.append((x * scale + ox, y * scale + oy))
                    px, py = x, y
                pts = [(a * AA, b * AA) for a, b in pts]
                if len(pts) >= 3:
                    layer = Image.new("1", img.size, 0)
                    ImageDraw.Draw(layer).polygon(pts, fill=1)
                    box = layer.getbbox()
                    if box:
                        mask.paste(ImageChops.logical_xor(mask.crop(box), layer.crop(box)), box)
            box = mask.getbbox()
            if box:
                tile = Image.new("RGBA", (box[2] - box[0], box[3] - box[1]), rgba[:3] + (255,))
                alpha = mask.crop(box).convert("L").point(lambda v: v * rgba[3] // 255)
                img.alpha_composite(Image.composite(tile, Image.new("RGBA", tile.size, (0, 0, 0, 0)), alpha), box[:2])
    img = img.resize((W, H), Image.LANCZOS).convert("RGB")
    draw = ImageDraw.Draw(img)
    for i, (name, _) in enumerate(cells):
        draw.text(((i % COLS) * CELL + 30, (i // COLS) * (CELL + 22) + CELL + 4), name.replace("Main_", ""), fill=(150, 170, 170), font=ImageFont.load_default())
    img.save(out.with_suffix(".png"))
    print(out.with_suffix(".png"), img.size)


if __name__ == "__main__":
    main()
