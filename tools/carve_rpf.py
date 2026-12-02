"""Carves the readable files out of an RPF9 archive without its table of contents.

Observed (common.rpf): the table of contents after the 0x40-byte header is
encrypted, but file data is stored as plain zlib streams, one stream per
64 KiB of file. This tool finds the streams, joins consecutive ones into
files and writes them out. File names are not recoverable this way.
Data that is stored some other way (raw, or another codec) is not found.

  python tools/carve_rpf.py scan  <archive.rpf>              -> summary only
  python tools/carve_rpf.py carve <archive.rpf> <out_dir>    -> files + index.csv
  python tools/carve_rpf.py grep  <archive.rpf> <text> [...] -> files containing text
"""
import csv
import os
import re
import sys
import zlib

BLOCK = 65536
HEAD = re.compile(rb"\x78[\x01\x5e\x9c\xda]")


def streams(path):
    """Yields (offset, stored_bytes, data) for every complete zlib stream."""
    size = os.path.getsize(path)
    with open(path, "rb") as f:
        base, buf = 0, b""
        pos = 0  # absolute offset up to which data is already consumed
        while True:
            chunk = f.read(32 << 20)
            buf += chunk
            last = not chunk
            limit = len(buf) if last else len(buf) - (1 << 20)
            for m in HEAD.finditer(buf):
                o = m.start()
                if o >= limit:
                    break
                if base + o < pos:
                    continue
                z = zlib.decompressobj()
                try:
                    out = z.decompress(buf[o:o + (1 << 20)], 4 * BLOCK)
                except zlib.error:
                    continue
                if z.eof and len(out) >= 16:
                    used = min(len(buf) - o, 1 << 20) - len(z.unused_data)
                    pos = base + o + used
                    yield base + o, used, out
            if last:
                break
            keep = max(limit, pos - base)
            base, buf = base + keep, buf[keep:]


def files(path):
    """Joins streams into files: a file continues while blocks are full and adjacent."""
    cur, start, end = [], 0, 0
    for off, used, out in streams(path):
        if cur and len(cur[-1]) == BLOCK and off - end < 64:
            cur.append(out)
        else:
            if cur:
                yield start, b"".join(cur)
            cur, start = [out], off
        end = off + used
    if cur:
        yield start, b"".join(cur)


def kind(data):
    head = data[:256].lstrip(b"\xef\xbb\xbf \r\n\t")
    if head.startswith(b"<"):
        return "xml"
    text = sum(32 <= c < 127 or c in (9, 10, 13) for c in data[:4096])
    return "txt" if text > 0.95 * min(len(data), 4096) else "bin"


def main():
    command, path = sys.argv[1], sys.argv[2]
    if command == "scan":
        n = total = 0
        kinds = {}
        for _, data in files(path):
            n, total = n + 1, total + len(data)
            kinds[kind(data)] = kinds.get(kind(data), 0) + 1
        print(f"{n} files, {total / 2**20:.1f} MiB unpacked, by type: {kinds}")
    elif command == "carve":
        out = sys.argv[3]
        os.makedirs(out, exist_ok=True)
        rows = []
        for i, (off, data) in enumerate(files(path)):
            name = f"file_{i:05d}_{off:010X}.{kind(data)}"
            with open(os.path.join(out, name), "wb") as f:
                f.write(data)
            first = data[:200].decode("latin1").replace("\r", " ").replace("\n", " ")
            root = re.search(r"<([A-Za-z_][\w:.]*)", first.split("?>")[-1])
            rows.append([i, off, len(data), kind(data), root.group(1) if root else "", name])
        with open(os.path.join(out, "index.csv"), "w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["index", "offset", "bytes", "type", "xml_root", "file"])
            w.writerows(rows)
        print(f"{len(rows)} files written to {out}")
    elif command == "grep":
        needles = [t.encode() for t in sys.argv[3:]]
        for i, (off, data) in enumerate(files(path)):
            hit = [t.decode() for t in needles if t in data]
            if hit:
                print(f"file {i} at 0x{off:X} ({len(data)} bytes, {kind(data)}): {', '.join(hit)}")
    else:
        print(__doc__)


if __name__ == "__main__":
    main()
