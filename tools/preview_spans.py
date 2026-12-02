"""Writes a PNG of mip 0 (slice 0) for every exported span.

Layout rule (strong candidate): mode 0 and 1 use 64 KiB blocks, every other
mode uses 4 KiB blocks. A record is only previewed when the Gfx10 size model
reproduces its span size exactly and all of its chunks were decoded.

Usage: python tools/preview_spans.py [spans_dir] [out_dir]
"""
import csv
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import gfx10
from bcdecode import to_image
from ttpf import FORMATS


def preview(row, spans):
    fmt = int(row["dxgi"])
    if fmt not in FORMATS:
        return None, "unknown_format"
    name, blk, eb = FORMATS[fmt]
    if row["complete"] != "yes":
        return None, "undecoded_bcpack"
    width, height, depth = int(row["width"]), int(row["height"]), int(row["depth_or_slices"])
    ew, eh = (width + blk - 1) // blk, (height + blk - 1) // blk
    mips_n = int(row["packed_mips"]) + int(row["non_tail_mips"])
    block = "64K" if row["mode"] in ("0", "1") else "4K"
    try:
        mips, slice_bytes = gfx10.mip_layout(ew, eh, mips_n, eb, block)
    except KeyError:
        return None, "no_swizzle_table"
    if slice_bytes * depth != int(row["span_bytes"]):
        return None, "size_model_mismatch"
    data = (spans / row["file"]).read_bytes()
    offset, pitch, rows, in_tail, w, h = mips[0]
    if depth > 1 and not in_tail:
        # Arrays: all slices' tail blocks come first, then the mip 0 planes.
        tail = gfx10.BLOCK_BYTES[block] if any(m[3] for m in mips) else 0
        if len([m for m in mips if not m[3]]) > 1:
            return None, "array_multi_plane_unverified"
        mips[0] = (tail * depth, pitch, rows, in_tail, w, h)
    linear = gfx10.detile(data, mips[0], eb, block)
    image = to_image(name, ew * blk, eh * blk, linear).crop((0, 0, width, height))
    if row["mode"] == "2" and blk == 1:
        # Small uncompressed mode-2 records decode to streaks, not pictures.
        return image, f"unverified_{block}_uncompressed_mode2"
    return image, f"ok_{block}"


def main():
    spans = Path(sys.argv[1] if len(sys.argv) > 1 else "resource_spans")
    out = Path(sys.argv[2] if len(sys.argv) > 2 else "span_previews")
    out.mkdir(exist_ok=True)
    rows = list(csv.DictReader(open(spans / "span_index.csv")))
    stats, index = Counter(), []
    for row in rows:
        try:
            image, status = preview(row, spans)
        except Exception as error:  # keep going, record the failure
            image, status = None, f"error:{type(error).__name__}"
        png = ""
        if image is not None:
            png = Path(row["file"]).with_suffix(".png").name
            image.save(out / png)
        stats[status] += 1
        index.append([row["record"], row["format"], row["width"], row["height"],
                      row["depth_or_slices"], row["mode"], status, png])
    with open(out / "preview_index.csv", "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["record", "format", "width", "height", "depth_or_slices",
                    "mode", "status", "png"])
        w.writerows(index)
    for status, count in sorted(stats.items()):
        print(f"{count:5d}  {status}")


if __name__ == "__main__":
    main()
