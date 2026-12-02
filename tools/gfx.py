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

  python tools/gfx.py <file.gfx> [...]     lists the tags and the fonts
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
        font = {"id": font_id, "name": name, "flags": flags, "glyphs": count, "bytes": size}
        if flags & 0x80:
            m = codes_at + count * (2 if flags & 0x04 else 1)
            font["ascent"], font["descent"], font["leading"] = struct.unpack_from("<hhh", data, m)
            advances = struct.unpack_from(f"<{count}h", data, m + 6)
            font["advance"] = dict(zip(codes, advances))
        font["codes"] = list(codes)
        fonts.append(font)
    return fonts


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
