"""Exports every ETPF record across its full virtual span.

A record's span runs from its virtual_base to the next greater virtual_base
(or the end of the virtual stream). All chunks in that span are decoded and
concatenated. Chunks whose codec has no decoder here (BCPack, codecs 1..7)
are decoded through the `bcpack` CLI when it is available (see ttpf.py);
otherwise, or when it fails, they are zero-filled and the record is flagged.

Usage: python tools/export_spans.py <file.ttpf> [out_dir] [seconds]
With a time budget, BCPack re-decoding stops early and resumes on the next run.
The .ttpf is opened read-only.
"""
import csv
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from ttpf import FORMATS, Rds5, bcpack_binary, mip_bytes, parse_etpf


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

    # A previous index tells which existing files still hold zero-filled chunks.
    previous = {}
    if (out / "span_index.csv").exists():
        with open(out / "span_index.csv", newline="") as f:
            previous = {row["file"]: int(row["undecoded_bytes"]) for row in csv.DictReader(f)}
    can_bcpack = bcpack_binary() is not None

    import time
    deadline = time.time() + float(sys.argv[3]) if len(sys.argv) > 3 else None
    rows, complete, short, written = [], 0, 0, 0
    for r in records:
        if r.unmapped:
            continue
        end, pos, chunks = end_of[r.virtual_base], r.virtual_base, []
        while pos < end:
            chunks.append(by_virtual[pos])
            pos += chunks[-1].size
        codecs = [c.codec for c in chunks]
        name = FORMATS.get(r.fmt, (f"DXGI{r.fmt}", 0, 0))[0]
        fname = f"record_{r.index:05d}_{name}_{r.width}x{r.height}.bin"
        target = out / fname
        span = end - r.virtual_base
        # Resumable: an existing file of the right size is kept, unless it still
        # has zero-filled BCPack chunks and a decoder is available now.
        has_bcpack = any(c.codec not in (0, 8) for c in chunks)
        missing = previous.get(fname, sum(c.size for c in chunks if c.codec not in (0, 8)))
        keep = target.exists() and target.stat().st_size == span
        if keep and has_bcpack and can_bcpack and missing > 0:
            keep = deadline is not None and time.time() > deadline  # out of time: next run
        if not keep:
            data, missing = bytearray(), 0
            for chunk in chunks:
                decoded = rds.decode(chunk)
                if decoded is None:
                    decoded, missing = bytes(chunk.size), missing + chunk.size
                data += decoded
            tmp = target.with_suffix(".part")
            tmp.write_bytes(data)
            tmp.replace(target)
            written += 1
        if pos != end:
            raise ValueError(f"record {r.index}: chunks overrun span")

        chain = (sum(mip_bytes(r.width, r.height, r.fmt, l) for l in range(r.mip_count)) * r.depth
                 if r.fmt in FORMATS else 0)
        complete += missing == 0
        short += span < chain
        rows.append([
            r.index, f"{r.a:08X}", f"{r.b:08X}", f"{r.c:08X}", f"{r.d:08X}",
            name, r.fmt, r.width, r.height, r.depth, r.dimension, r.mode,
            r.packed_mips, r.non_tail_mips, r.page, r.stream_meta,
            span, chain, len(codecs),
            "+".join(str(c) for c in sorted(set(codecs))),
            missing, "yes" if missing == 0 else "no", fname, f"{r.name_hash:016X}",
        ])

    with open(out / "span_index.csv", "w", newline="") as f:
        w = csv.writer(f)
        w.writerow("record,descriptor_a,descriptor_b,id,tail,format,dxgi,width,height,"
                   "depth_or_slices,dimension,mode,packed_mips,non_tail_mips,page,"
                   "stream_meta,span_bytes,linear_chain_bytes,chunks,codecs,"
                   "undecoded_bytes,complete,file,name_hash".split(","))
        w.writerows(rows)

    print(f"ETPF version {version}, {len(records)} records")
    print(f"exported {len(rows)} spans to {out} ({written} written this run)")
    print(f"complete: {complete}, with undecoded BCPack chunks: {len(rows) - complete}"
          f" (bcpack decoder {'found' if can_bcpack else 'not found'})")
    print(f"spans shorter than the linear mip chain: {short}")
    print(f"total bytes: {sum(r[16] for r in rows)} of {rds.virtual_size - bases[0]} mapped")


if __name__ == "__main__":
    main()
