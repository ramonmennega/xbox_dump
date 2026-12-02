"""Exports every ETPF record across its full virtual span.

A record's span runs from its virtual_base to the next greater virtual_base
(or the end of the virtual stream). All chunks in that span are decoded and
concatenated. Chunks whose codec has no decoder here (BCPack, codecs 1..7)
are zero-filled and the record is flagged incomplete.

Usage: python tools/export_spans.py <file.ttpf> [out_dir]
The .ttpf is opened read-only.
"""
import csv
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from ttpf import FORMATS, Rds5, mip_bytes, parse_etpf


def main():
    src = Path(sys.argv[1])
    out = Path(sys.argv[2] if len(sys.argv) > 2 else "resource_spans")
    out.mkdir(exist_ok=True)

    rds = Rds5(src)
    version, area, records = parse_etpf(rds.decode(rds.chunks[0]))
    bases = sorted({r.virtual_base for r in records if not r.unmapped})
    end_of = {b: (bases[i + 1] if i + 1 < len(bases) else rds.virtual_size)
              for i, b in enumerate(bases)}
    by_virtual = {c.virtual: c for c in rds.chunks}

    rows, complete, short = [], 0, 0
    for r in records:
        if r.unmapped:
            continue
        end, pos, data, codecs, missing = end_of[r.virtual_base], r.virtual_base, bytearray(), [], 0
        while pos < end:
            chunk = by_virtual[pos]
            decoded = rds.decode(chunk)
            if decoded is None:
                decoded, missing = bytes(chunk.size), missing + chunk.size
            data += decoded
            codecs.append(chunk.codec)
            pos += chunk.size
        if pos != end:
            raise ValueError(f"record {r.index}: chunks overrun span")

        name = FORMATS.get(r.fmt, (f"DXGI{r.fmt}", 0, 0))[0]
        chain = (sum(mip_bytes(r.width, r.height, r.fmt, l) for l in range(r.mip_count)) * r.depth
                 if r.fmt in FORMATS else 0)
        fname = f"record_{r.index:03d}_{name}_{r.width}x{r.height}.bin"
        (out / fname).write_bytes(data)
        complete += missing == 0
        short += len(data) < chain
        rows.append([
            r.index, f"{r.a:08X}", f"{r.b:08X}", f"{r.c:08X}", f"{r.d:08X}",
            name, r.fmt, r.width, r.height, r.depth, r.dimension, r.mode,
            r.packed_mips, r.non_tail_mips, r.page, r.stream_meta,
            len(data), chain, len(codecs),
            "+".join(str(c) for c in sorted(set(codecs))),
            missing, "yes" if missing == 0 else "no", fname,
        ])

    with open(out / "span_index.csv", "w", newline="") as f:
        w = csv.writer(f)
        w.writerow("record,descriptor_a,descriptor_b,id,tail,format,dxgi,width,height,"
                   "depth_or_slices,dimension,mode,packed_mips,non_tail_mips,page,"
                   "stream_meta,span_bytes,linear_chain_bytes,chunks,codecs,"
                   "undecoded_bytes,complete,file".split(","))
        w.writerows(rows)

    print(f"ETPF version {version}, {len(records)} records")
    print(f"exported {len(rows)} spans to {out}")
    print(f"complete: {complete}, with undecoded BCPack chunks: {len(rows) - complete}")
    print(f"spans shorter than the linear mip chain: {short}")
    print(f"total bytes: {sum(r[16] for r in rows)} of {rds.virtual_size - bases[0]} mapped")


if __name__ == "__main__":
    main()
