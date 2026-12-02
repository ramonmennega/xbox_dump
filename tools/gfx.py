"""Reader for the Scaleform GFx movie files in data.rpf (magic "GFX", an
uncompressed SWF container with extra Scaleform tags).

  header: "GFX", u8 version, u32 file length, frame RECT (bit-packed),
          u16 frame rate (8.8), u16 frame count
  tags:   u16 (code << 6 | length); length 0x3F means a u32 length follows

  DefineFont3 (tag 75): u16 font id, u8 flags (0x80 layout, 0x08 wide offsets,
    0x04 wide codes, 0x02 italic, 0x01 bold), u8 language, u8 name length,
    name, u16 glyph count, offset table, glyph shapes, code table, then with
    layout: s16 ascent, s16 descent, s16 leading, s16 advance per glyph.
    Glyph coordinates are in 1/20 units on a 1024-unit em square.

    A glyph is a SWF SHAPE: 4+4 bits of style-bit counts, then bit-packed
    move / straight edge / quadratic curve records (read_glyph).

  python tools/gfx.py <file.gfx> [...]     lists the tags and the fonts
  python tools/font_sheet.py               draws a sample line in every font
"""
import struct
import sys
from collections import Counter

TAG_NAMES = {
    0: "End", 1: "ShowFrame", 2: "DefineShape", 9: "SetBackgroundColor", 10: "DefineFont",
    11: "DefineText", 12: "DoAction", 13: "DefineFontInfo", 22: "DefineShape2", 26: "PlaceObject2",
    28: "RemoveObject2", 32: "DefineShape3", 33: "DefineText2", 34: "DefineButton2",
    37: "DefineEditText", 39: "DefineSprite", 43: "FrameLabel", 48: "DefineFont2", 56: "ExportAssets",
    57: "ImportAssets", 59: "DoInitAction", 62: "DefineFontInfo2", 69: "FileAttributes",
    70: "PlaceObject3", 71: "ImportAssets2", 73: "DefineFontAlignZones", 74: "CSMTextSettings",
    75: "DefineFont3", 76: "SymbolClass", 77: "Metadata", 78: "DefineScalingGrid", 82: "DoABC",
    83: "DefineShape4", 86: "DefineSceneAndFrameLabelData", 88: "DefineFontName", 91: "DefineFont4",
    1000: "GFx ExporterInfo", 1001: "GFx DefineExternalImage", 1002: "GFx FontTextureInfo",
    1003: "GFx DefineExternalGradient", 1004: "GFx DefineGradientMap", 1005: "GFx DefineCompactedFont",
    1006: "GFx DefineExternalSound", 1007: "GFx DefineExternalStreamSound", 1008: "GFx DefineSubImage",
    1009: "GFx DefineExternalImage2",
}


def read_tags(data):
    """Returns (header dict, [(code, offset of body, length)])."""
    if data[:3] not in (b"GFX", b"FWS"):
        raise ValueError("not an uncompressed GFX/SWF file")
    version, length = data[3], struct.unpack_from("<I", data, 4)[0]
    nbits = data[8] >> 3
    rect_bytes = (5 + 4 * nbits + 7) // 8
    bits = int.from_bytes(data[8:8 + rect_bytes], "big") >> (rect_bytes * 8 - 5 - 4 * nbits)
    vals = [(bits >> (nbits * (3 - k))) & ((1 << nbits) - 1) for k in range(4)]
    pos = 8 + rect_bytes
    rate, frames = struct.unpack_from("<HH", data, pos)
    pos += 4
    header = {"version": version, "length": length, "width": (vals[1] - vals[0]) / 20,
              "height": (vals[3] - vals[2]) / 20, "fps": rate / 256, "frames": frames}
    tags = []
    while pos + 2 <= len(data):
        head = struct.unpack_from("<H", data, pos)[0]
        code, size = head >> 6, head & 0x3F
        pos += 2
        if size == 0x3F:
            size = struct.unpack_from("<I", data, pos)[0]
            pos += 4
        tags.append((code, pos, size))
        pos += size
        if code == 0:
            break
    return header, tags


def read_fonts(data, tags):
    """Returns one dict per DefineFont3 tag: id, name, flags, glyph count, metrics, {char code: advance}."""
    fonts = []
    for code, p, size in tags:
        if code != 75:
            continue
        font_id, flags, _, name_len = struct.unpack_from("<HBBB", data, p)
        q = p + 5 + name_len
        name = data[p + 5:q].rstrip(b"\0").decode("latin1")
        count = struct.unpack_from("<H", data, q)[0]
        table = q + 2
        wide = flags & 0x08
        code_off = struct.unpack_from("<I" if wide else "<H", data, table + count * (4 if wide else 2))[0]
        codes_at = table + code_off
        codes = struct.unpack_from(f"<{count}H", data, codes_at) if flags & 0x04 else data[codes_at:codes_at + count]
        font = {"id": font_id, "name": name, "flags": flags, "glyphs": count, "bytes": size, "pos": p}
        if flags & 0x80:
            m = codes_at + count * (2 if flags & 0x04 else 1)
            font["ascent"], font["descent"], font["leading"] = struct.unpack_from("<hhh", data, m)
            advances = struct.unpack_from(f"<{count}h", data, m + 6)
            font["advance"] = dict(zip(codes, advances))
        font["codes"] = list(codes)
        fonts.append(font)
    return fonts


class Bits:
    """MSB-first bit reader, as SWF uses."""

    def __init__(self, data, pos):
        self.d, self.pos, self.bit = data, pos, 0

    def u(self, n):
        v = 0
        for _ in range(n):
            v = (v << 1) | ((self.d[self.pos] >> (7 - self.bit)) & 1)
            self.bit += 1
            if self.bit == 8:
                self.bit, self.pos = 0, self.pos + 1
        return v

    def s(self, n):
        v = self.u(n)
        return v - (1 << n) if n and v >> (n - 1) else v

    def align(self):
        if self.bit:
            self.bit, self.pos = 0, self.pos + 1


def read_glyph(data, pos):
    """One glyph SHAPE. Returns a list of contours; a contour is a list of
    ("M", x, y), ("L", x, y) or ("Q", cx, cy, x, y) in font units."""
    b = Bits(data, pos)
    fill_bits, line_bits = b.u(4), b.u(4)
    x = y = 0
    contours, cur = [], None
    while True:
        if b.u(1) == 0:
            flags = b.u(5)
            if flags == 0:
                break
            if flags & 1:
                n = b.u(5)
                x, y = b.s(n), b.s(n)
                cur = [("M", x, y)]
                contours.append(cur)
            if flags & 2:
                b.u(fill_bits)
            if flags & 4:
                b.u(fill_bits)
            if flags & 8:
                b.u(line_bits)
            if flags & 16:
                raise ValueError("new styles inside a glyph")
        elif b.u(1):
            n = b.u(4) + 2
            if b.u(1):
                dx, dy = b.s(n), b.s(n)
            elif b.u(1):
                dx, dy = 0, b.s(n)
            else:
                dx, dy = b.s(n), 0
            x, y = x + dx, y + dy
            cur.append(("L", x, y))
        else:
            n = b.u(4) + 2
            cx, cy = x + b.s(n), y + b.s(n)
            x, y = cx + b.s(n), cy + b.s(n)
            cur.append(("Q", cx, cy, x, y))
    return contours


def font_glyphs(data, tag_pos):
    """{char code: contours} for the DefineFont3 tag whose body starts at tag_pos."""
    flags, name_len = data[tag_pos + 2], data[tag_pos + 4]
    q = tag_pos + 5 + name_len
    count = struct.unpack_from("<H", data, q)[0]
    table = q + 2
    fmt, width = ("<I", 4) if flags & 0x08 else ("<H", 2)
    offsets = [struct.unpack_from(fmt, data, table + k * width)[0] for k in range(count + 1)]
    codes_at = table + offsets[count]
    codes = struct.unpack_from(f"<{count}H", data, codes_at) if flags & 0x04 else data[codes_at:codes_at + count]
    return {codes[k]: read_glyph(data, table + offsets[k]) for k in range(count)}


def svg_path(contours, dx=0.0, scale=1.0):
    out = []
    for contour in contours:
        for seg in contour:
            nums = [f"{(v * scale + (dx if i % 2 == 0 else 0)):.2f}" for i, v in enumerate(seg[1:])]
            out.append(seg[0] + " ".join(nums))
        out.append("Z")
    return "".join(out)


def text_svg(font, glyphs, text, size=64):
    """SVG of one line of text set with the font's own outlines and advance widths."""
    scale = size / 20480
    x, parts = 0.0, []
    for ch in text:
        code = ord(ch)
        if code in glyphs:
            parts.append(svg_path(glyphs[code], x, scale))
        x += font["advance"].get(code, 0) * scale
    height = (font["ascent"] + font["descent"]) * scale
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{x:.0f}" height="{height:.0f}" '
            f'viewBox="0 {-font["ascent"] * scale:.1f} {x:.1f} {height:.1f}">'
            f'<path fill-rule="evenodd" d="{"".join(parts)}"/></svg>'), x, height


def exporter_name(data, tags):
    for code, p, size in tags:
        if code == 1000:
            n = data[p + 9]
            return data[p + 10:p + 10 + n].decode("latin1")
    return ""


def main():
    for path in sys.argv[1:]:
        data = open(path, "rb").read()
        header, tags = read_tags(data)
        print(path, len(data), header)
        count = Counter(code for code, _, _ in tags)
        print("  " + ", ".join(f"{TAG_NAMES.get(c, c)} x{n}" for c, n in sorted(count.items())))
        for font in read_fonts(data, tags):
            print(f"  font {font['id']:>2} {font['name']:<40} {font['glyphs']:>5} glyphs  "
                  f"ascent {font.get('ascent')} descent {font.get('descent')} leading {font.get('leading')}")


if __name__ == "__main__":
    main()
