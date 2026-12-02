"""Draws one line of text in every font of a Scaleform font library, using
the glyph outlines and advance widths stored in the file.

  python tools/font_sheet.py [library.gfx] [text] [out.svg]

Writes an SVG (exact outlines) and, if Pillow is installed, a PNG next to it.
"""
import sys
from pathlib import Path

import gfx

ROOT = Path(__file__).resolve().parent.parent
library = sys.argv[1] if len(sys.argv) > 1 else str(ROOT / "rpf_out/data_gfx/000ADF3000_gfxfontlib_efigs.gfx")
text = sys.argv[2] if len(sys.argv) > 2 else "ACCOUNT PICKER  Screen Narration (Off)  0123456789"
out = Path(sys.argv[3]) if len(sys.argv) > 3 else ROOT / "rpf_out/data_gfx/font_sheet_efigs.svg"

data = open(library, "rb").read()
header, tags = gfx.read_tags(data)
SIZE, ROW, LEFT = 48, 84, 16
rows, width = [], 0
for font in gfx.read_fonts(data, tags):
    glyphs = gfx.font_glyphs(data, font["pos"])
    scale = SIZE / 20480
    x, path = 0.0, []
    for ch in text:
        if ord(ch) in glyphs:
            path.append(gfx.svg_path(glyphs[ord(ch)], x, scale))
        x += font["advance"].get(ord(ch), 0) * scale
    rows.append((font, "".join(path), glyphs))
    width = max(width, x)

height = ROW * len(rows) + 10
svg = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width + 2 * LEFT:.0f}" height="{height}">',
       '<rect width="100%" height="100%" fill="#20202c"/>']
for i, (font, path, _) in enumerate(rows):
    top = i * ROW + 6
    svg.append(f'<text x="{LEFT}" y="{top + 14}" font-family="monospace" font-size="13" fill="#9aa">'
               f'{font["id"]}  {font["name"]}</text>')
    svg.append(f'<path transform="translate({LEFT},{top + 66})" fill="#fff" fill-rule="evenodd" d="{path}"/>')
svg.append("</svg>")
out.write_text("\n".join(svg))
print(out, len(rows), "fonts")

try:
    from PIL import Image, ImageChops, ImageDraw, ImageFont
except ImportError:
    sys.exit()

AA = 3  # supersampling


def flatten(contour, scale, ox, oy):
    pts, px, py = [], 0, 0
    for seg in contour:
        if seg[0] == "Q":
            _, cx, cy, x, y = seg
            for t in (0.2, 0.4, 0.6, 0.8, 1.0):
                u = 1 - t
                pts.append(((u * u * px + 2 * u * t * cx + t * t * x) * scale + ox,
                            (u * u * py + 2 * u * t * cy + t * t * y) * scale + oy))
        else:
            x, y = seg[1], seg[2]
            pts.append((x * scale + ox, y * scale + oy))
        px, py = x, y
    return pts


W, H = int(width + 2 * LEFT), height
mask = Image.new("1", (W * AA, H * AA), 0)
for i, (font, _, glyphs) in enumerate(rows):
    scale, x = SIZE / 20480 * AA, LEFT * AA
    base = (i * ROW + 72) * AA
    for ch in text:
        for contour in glyphs.get(ord(ch), []):
            pts = flatten(contour, scale, x, base)
            if len(pts) >= 3:
                layer = Image.new("1", mask.size, 0)
                ImageDraw.Draw(layer).polygon(pts, fill=1)
                box = layer.getbbox()
                if box:  # even-odd fill: toggle the covered pixels
                    mask.paste(ImageChops.logical_xor(mask.crop(box), layer.crop(box)), box)
        x += font["advance"].get(ord(ch), 0) * scale
img = Image.new("RGB", (W, H), (32, 32, 44))
img.paste((255, 255, 255), mask=mask.convert("L").resize((W, H), Image.LANCZOS))
draw = ImageDraw.Draw(img)
for i, (font, _, _) in enumerate(rows):
    draw.text((LEFT, i * ROW + 6), f'{font["id"]}  {font["name"]}', fill=(150, 170, 170), font=ImageFont.load_default())
img.save(out.with_suffix(".png"))
print(out.with_suffix(".png"), img.size)
