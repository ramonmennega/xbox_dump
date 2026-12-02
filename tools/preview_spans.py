"""Writes a PNG of mip 0 (slice 0) for every exported span.

Layout rule (strong candidate): mode 0 and 1 use 64 KiB blocks, every other
mode uses 4 KiB blocks. A record is only previewed when the Gfx10 size model
reproduces its span size exactly and all of its chunks were decoded.

Resumable: existing PNGs are kept. An optional third argument is a time
budget in seconds; records not reached are listed as "pending".

Usage: python tools/preview_spans.py [spans_dir] [out_dir] [seconds]
"""
import csv
import sys
import time
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import gfx10
from bcdecode import to_image
from ttpf import FORMATS


def preview(row, spans, render=True):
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
    offset, pitch, rows, in_tail, w, h = mips[0]
    if depth > 1 and not in_tail:
        # Arrays: all slices' tail blocks come first, then the mip 0 planes.
        tail = gfx10.BLOCK_BYTES[block] if any(m[3] for m in mips) else 0
        if len([m for m in mips if not m[3]]) > 1:
            return None, "array_multi_plane_unverified"
        mips[0] = (tail * depth, pitch, rows, in_tail, w, h)
    status = f"ok_{block}"
    if row["mode"] == "2" and blk == 1:
        # Small uncompressed mode-2 records decode to streaks, not pictures.
        status = f"unverified_{block}_uncompressed_mode2"
    if not render:
        return None, status
    data = (spans / row["file"]).read_bytes()
    linear = gfx10.detile(data, mips[0], eb, block)
    image = to_image(name, ew * blk, eh * blk, linear).crop((0, 0, width, height))
    return image, status


def main():
    spans = Path(sys.argv[1] if len(sys.argv) > 1 else "resource_spans")
    out = Path(sys.argv[2] if len(sys.argv) > 2 else "span_previews")
    out.mkdir(exist_ok=True)
    deadline = time.time() + float(sys.argv[3]) if len(sys.argv) > 3 else None
    # Optional 4th argument "i/n": only render records with record % n == i,
    # so several workers can run side by side. Run once without it at the end.
    shard = tuple(int(v) for v in sys.argv[4].split("/")) if len(sys.argv) > 4 else None
    rows = list(csv.DictReader(open(spans / "span_index.csv")))
    stats, index = Counter(), []
    for row in rows:
        png = Path(row["file"]).with_suffix(".png").name
        have = (out / png).exists()
        late = deadline is not None and time.time() > deadline
        if shard and int(row["record"]) % shard[1] != shard[0]:
            late = True  # another worker renders this one
        try:
            image, status = preview(row, spans, render=not (have or late))
        except Exception as error:  # keep going, record the failure
            image, status = None, f"error:{type(error).__name__}"
        if image is not None:
            tmp = out / (png + ".part")
            image.save(tmp, "PNG")
            tmp.replace(out / png)
        elif not have:
            if late and not status.startswith(("un", "size", "no_", "array", "error")) or (late and status.startswith("unverified")):
                status = "pending"
            png = ""
        stats[status] += 1
        index.append([row["record"], row["format"], row["width"], row["height"],
                      row["depth_or_slices"], row["mode"], status, png])
    if shard:
        print(f"worker {shard[0]}: {stats}")
        return
    with open(out / "preview_index.csv", "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["record", "format", "width", "height", "depth_or_slices",
                    "mode", "status", "png"])
        w.writerows(index)
    for status, count in sorted(stats.items()):
        print(f"{count:5d}  {status}")


if __name__ == "__main__":
    main()
