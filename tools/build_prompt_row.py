"""Builds the main-menu prompt row (bottom right) as a 1920x1080 picture.

  python tools/build_prompt_row.py [font id in gfxfontlib_efigs, default 16]

Writes menu_rebuild/prompt_row_font<id>.svg and .png, and menu_rebuild/prompt_assets.js
(glyphs, button icons and layout values) for menu_rebuild/index.html, which sets
the row itself so the player name and the narration state can change.

Every input is listed below with where it comes from. FILE = read from the
game files. STYLE = read from the style sheet; its meaning is a strong candidate
(see readme1.md). SHOT = measured from the owner's reference screenshot, because
no file value is known yet. ASSUMED = a layout rule chosen here, neither read
nor measured; check it against the screenshot. Nothing else is used.
"""
import json
import sys
from pathlib import Path

import gfx
import gfx_shapes

ROOT = Path(__file__).resolve().parent.parent
GFX = ROOT / "rpf_out/data_gfx"

STAGE = (1920, 1080)                 # FILE: stage size of the input_icons and font library movies
SAFE_FRAME = 0.9                     # FILE: safeframe_prompts in rage__SafeframeConfig
PROMPTS = [                          # FILE: label text (English text table); icon sprite by picture (SHOT order)
    ("Account Picker", "Main_Button_33"),          # Y
    ("Screen Narration (Off)", "Main_Button_32"),  # X
    ("Player", "Main_Button_30"),                  # A
]
FONT_ID = int(sys.argv[1]) if len(sys.argv) > 1 else 16   # NOT CONFIRMED: which font $font16 means
UPPERCASE = True                     # SHOT
TEXT_RGBA = (255, 255, 255, 255)     # SHOT (file gives only the name COLOR_TEXT_LIGHT_EMPHASIS_XHIGH)
BACKGROUND = (32, 32, 44)            # SHOT
TEXT_SIZE = 84 / 2                   # STYLE: BUTTON_PROMPT_TEXT_NEUTRAL_ENABLED size 84 = line height in 2160 units (was SHOT: 22 px capitals)
ICON_SIZE = 64 / 2                   # STYLE: BUTTON_PROMPT_ICON_ENABLED value 64 in 2160 units (was SHOT: 30 px)
GAP_LABEL_ICON = 14                  # SHOT
GAP_PROMPTS = 22                     # SHOT


def cubic_free(loop, fn):
    return [(seg[0],) + sum((fn(seg[i], seg[i + 1]) for i in range(1, len(seg), 2)), ()) for seg in loop]


def main():
    lib = (GFX / "000ADF3000_gfxfontlib_efigs.gfx").read_bytes()
    _, tags = gfx.read_tags(lib)
    font = next(f for f in gfx.read_fonts(lib, tags) if f["id"] == FONT_ID)
    glyphs = gfx.font_glyphs(lib, font["pos"])
    scale = TEXT_SIZE / (font["ascent"] + font["descent"])             # line height -> font units
    CAP_HEIGHT = -min(seg[2] for c in glyphs[ord("H")] for seg in c) * scale   # FILE: height of "H"
    shapes, sprites, exports, _ = gfx_shapes.read_movie((GFX / "00117D7000_input_icons.gfx").read_bytes())
    by_name = {name: cid for cid, name in exports.items()}

    right = STAGE[0] * (1 + SAFE_FRAME) / 2
    bottom = STAGE[1] * (1 + SAFE_FRAME) / 2
    baseline = bottom - (ICON_SIZE - CAP_HEIGHT) / 2   # ASSUMED: icon centred on the capitals, its lower edge on the safe frame
    icon_top = baseline - CAP_HEIGHT / 2 - ICON_SIZE / 2

    missing = [s for _, s in PROMPTS if s not in by_name]
    if missing:
        sys.exit(f"sprites not in input_icons: {missing}; exported: {sorted(by_name)}")

    def measure(text):
        return sum(font["advance"].get(ord(ch), 0) for ch in text) * scale

    def text_loops(text, x0):
        loops, x = [], x0
        for ch in text:
            code = ord(ch)
            if code not in glyphs and not ch.isspace():
                print(f"  font {FONT_ID} has no glyph for {ch!r}")
            pt = lambda gx, gy, ox=x: (gx * scale + ox, gy * scale + baseline)
            loops += [cubic_free(c, pt) for c in glyphs.get(code, [])]
            x += font["advance"].get(code, 0) * scale
        return loops

    def icon_layers(sprite, x0, y0=None):
        parts = gfx_shapes.flatten_sprite(by_name[sprite], shapes, sprites)
        pts = [(seg[j], seg[j + 1]) for _, loops in parts for loop in loops for seg in loop for j in range(1, len(seg), 2)]
        x_min, x_max = min(p[0] for p in pts), max(p[0] for p in pts)
        y_min, y_max = min(p[1] for p in pts), max(p[1] for p in pts)
        k = ICON_SIZE / max(x_max - x_min, y_max - y_min)
        ox = x0 + (ICON_SIZE - (x_max - x_min) * k) / 2
        oy = (icon_top if y0 is None else y0) + (ICON_SIZE - (y_max - y_min) * k) / 2
        pt = lambda x, y: ((x - x_min) * k + ox, (y - y_min) * k + oy)
        return [(rgba, [cubic_free(loop, pt) for loop in loops]) for rgba, loops in parts]

    # Right to left: each prompt is "LABEL [icon]", the last prompt ends on the safe frame.
    layers, x = [], right
    for label, sprite in reversed(PROMPTS):
        x -= ICON_SIZE
        layers += icon_layers(sprite, x)
        text = label.upper() if UPPERCASE else label
        x -= GAP_LABEL_ICON + measure(text)
        layers.append((TEXT_RGBA, text_loops(text, x)))
        x -= GAP_PROMPTS
    print(f"font {FONT_ID} ({font['name']}): row spans x {x + GAP_PROMPTS:.0f}..{right:.0f}, baseline {baseline:.1f}")

    out = ROOT / "menu_rebuild" / f"prompt_row_font{FONT_ID}.svg"
    write_svg(out, layers)
    write_png(out.with_suffix(".png"), layers)
    icons = {name: icon_layers(name, 0, 0) for name in sorted(by_name) if name.startswith("Main_Button_")}
    write_assets_js(ROOT / "menu_rebuild" / "prompt_assets.js", font, glyphs, scale, baseline, icon_top, right, icons)
    print(f"capital height {CAP_HEIGHT:.1f} px, icon {ICON_SIZE} px at 1080p")


def loop_d(loops, fmt="{:.2f}"):
    return "".join("".join(seg[0] + " ".join(fmt.format(v) for v in seg[1:]) for seg in loop) + "Z" for loop in loops)


def write_assets_js(out, font, glyphs, scale, baseline, icon_top, right, icons):
    """Glyphs in font units (the page scales them), icons in stage pixels inside an ICON_SIZE box, layout values."""
    codes = sorted(set(font["advance"]) | set(glyphs))
    data = {
        "stage": STAGE, "background": BACKGROUND, "uppercase": UPPERCASE, "text_rgba": TEXT_RGBA,
        "icon_size": ICON_SIZE, "gap_label_icon": GAP_LABEL_ICON, "gap_prompts": GAP_PROMPTS,
        "right": right, "baseline": baseline, "icon_top": icon_top, "prompts": PROMPTS,
        "font": {"id": FONT_ID, "name": font["name"], "scale": scale, "ascent": font["ascent"], "descent": font["descent"],
                 "glyphs": {c: {"a": font["advance"].get(c, 0), "d": loop_d(glyphs.get(c, []), "{:g}")} for c in codes}},
        "icons": {name: [{"rgba": rgba, "d": loop_d(loops)} for rgba, loops in parts] for name, parts in icons.items()},
    }
    out.write_text("// Written by tools/build_prompt_row.py from the game files. Do not edit; extracted data, not in git.\n"
                   "window.PROMPT_ASSETS = " + json.dumps(data, separators=(",", ":")) + ";\n")
    print(out, f"{len(codes)} glyphs, {len(icons)} icons")


def write_svg(out, layers):
    W, H = STAGE
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">',
           f'<rect width="100%" height="100%" fill="rgb{BACKGROUND}"/>']
    for rgba, loops in layers:
        d = loop_d(loops)
        svg.append(f'<path fill="#{rgba[0]:02x}{rgba[1]:02x}{rgba[2]:02x}" fill-opacity="{rgba[3] / 255:.3f}" '
                   f'fill-rule="evenodd" d="{d}"/>')
    svg.append("</svg>")
    out.write_text("\n".join(svg))
    print(out)


def write_png(out, layers):
    try:
        from PIL import Image, ImageChops, ImageDraw
    except ImportError:
        return
    AA = 3  # supersampling
    size = (STAGE[0] * AA, STAGE[1] * AA)
    img = Image.new("RGBA", size, BACKGROUND + (255,))
    for rgba, loops in layers:
        mask = Image.new("1", size, 0)
        for loop in loops:
            pts, px, py = [], 0, 0
            for seg in loop:
                if seg[0] == "Q":
                    _, cx, cy, x, y = seg
                    for t in (0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0):
                        u = 1 - t
                        pts.append(((u * u * px + 2 * u * t * cx + t * t * x) * AA, (u * u * py + 2 * u * t * cy + t * t * y) * AA))
                else:
                    x, y = seg[1], seg[2]
                    pts.append((x * AA, y * AA))
                px, py = x, y
            if len(pts) >= 3:
                layer = Image.new("1", size, 0)
                ImageDraw.Draw(layer).polygon(pts, fill=1)
                box = layer.getbbox()
                if box:  # even-odd fill: toggle the covered pixels
                    mask.paste(ImageChops.logical_xor(mask.crop(box), layer.crop(box)), box)
        box = mask.getbbox()
        if box:
            tile = Image.new("RGBA", (box[2] - box[0], box[3] - box[1]), tuple(rgba[:3]) + (255,))
            alpha = mask.crop(box).convert("L").point(lambda v: v * rgba[3] // 255)
            img.alpha_composite(Image.composite(tile, Image.new("RGBA", tile.size, (0, 0, 0, 0)), alpha), box[:2])
    img.resize(STAGE, Image.LANCZOS).convert("RGB").save(out)
    print(out)


if __name__ == "__main__":
    main()
