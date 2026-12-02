"""Lists the parts of an RPF9 archive that tools/carve_rpf.py cannot read:
everything that is not inside a complete zlib stream.

  python tools/rpf_gaps.py <archive.rpf> <state.pkl> [seconds]

Resumable: run again with the same state file until it prints the summary.
For each unread region of 32 bytes or more it reports the byte entropy and
whether it starts with a zlib header (a stream that breaks off part-way).
It also counts 16-byte blocks that occur more than once at 16-byte alignment.
Compressed data does not repeat like that; a block cipher used without
chaining does.
"""
import collections
import math
import mmap
import os
import pickle
import re
import sys
import time
import zlib

HEAD = re.compile(rb"\x78[\x01\x5e\x9c\xda]")


def entropy(b):
    n = len(b)
    return -sum(v / n * math.log2(v / n) for v in collections.Counter(b).values())


def main():
    path, state_path = sys.argv[1], sys.argv[2]
    budget = float(sys.argv[3]) if len(sys.argv) > 3 else 150
    st = pickle.load(open(state_path, "rb")) if os.path.exists(state_path) else {"pos": 0, "streams": [], "done": False}
    began = time.time()
    with open(path, "rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as m:
        size, pos = len(m), st["pos"]
        if not st["done"]:
            for hit in HEAD.finditer(m, pos):
                o = hit.start()
                if o < pos:
                    continue
                if time.time() - began > budget:
                    break
                z, at, total = zlib.decompressobj(), o, 0
                try:
                    while not z.eof and at < size:
                        piece = m[at:at + (1 << 20)]
                        total += len(z.decompress(piece))
                        at += len(piece)
                except zlib.error:
                    continue
                if z.eof and total >= 16:
                    used = at - o - len(z.unused_data)
                    pos = o + used
                    st["streams"].append((o, used, total))
            else:
                st["done"] = True
            st["pos"] = pos
            pickle.dump(st, open(state_path, "wb"))
        if not st["done"]:
            print(f"scanned to {st['pos']:#x} of {size:#x}; run again")
            return
        regions, pos = [], 0
        for o, used, _ in st["streams"] + [(size, 0, 0)]:
            if o > pos:
                raw = m[pos:o]
                body = raw.strip(b"\0")
                if len(body) >= 32:
                    regions.append((pos + len(raw) - len(raw.lstrip(b"\0")), len(body)))
            pos = o + used
        blocks = collections.Counter()
        zl = [0, 0]
        hi = [0, 0]
        for o, n in regions:
            if m[o] == 0x78 and m[o + 1] in (0x01, 0x5E, 0x9C, 0xDA):
                zl[0] += 1
                zl[1] += n
            if entropy(m[o:o + min(n, 65536)]) > 7.5:
                hi[0] += 1
                hi[1] += n
            for i in range(o - o % 16, o + n - 15, 16):
                blocks[m[i:i + 16]] += 1
        stored = sum(u for _, u, _ in st["streams"])
        print(f"{len(st['streams'])} zlib streams, {stored} bytes stored, {sum(t for _, _, t in st['streams'])} unpacked")
        print(f"{len(regions)} unread regions, {sum(n for _, n in regions)} bytes")
        print(f"  starting with a zlib header: {zl[0]} regions, {zl[1]} bytes")
        print(f"  entropy above 7.5 bits/byte: {hi[0]} regions, {hi[1]} bytes")
        repeated = [(k, v) for k, v in blocks.most_common(12) if v > 1 and len(set(k)) > 2]
        print(f"  16-byte blocks: {sum(blocks.values())}, of which repeated: {sum(v for v in blocks.values() if v > 1)}")
        for k, v in repeated[:6]:
            print(f"    {k.hex()} x{v}")
        for o, n in sorted(regions, key=lambda r: -r[1])[:15]:
            print(f"  {o:#011x} {n:>9} bytes  entropy {entropy(m[o:o + min(n, 65536)]):.2f}  {m[o:o + 12].hex(' ', 4)}")


if __name__ == "__main__":
    main()
