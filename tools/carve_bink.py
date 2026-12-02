"""Finds the Bink 2 videos stored in movies.rpf and copies them out.

The videos sit in the archive as plain .bk2 files (magic "KB2?"), each
starting on a 4096-byte boundary. The archive is opened read-only.

  python tools/carve_bink.py index <movies.rpf>            -> movies_index.csv
  python tools/carve_bink.py carve <movies.rpf> <out_dir> [filter]
      filter examples: 2560x1440   or   12,40-45  (index numbers)
"""
import csv
import os
import struct
import sys


def scan(path):
    size = os.path.getsize(path)
    found, pos = [], 0
    with open(path, "rb") as f:
        while pos < size:
            f.seek(pos)
            b = f.read(44)
            ok = len(b) == 44 and b[:3] == b"KB2" and 97 <= b[3] <= 110
            if ok:
                sz, frames, _, _, w, h, fn, fd = struct.unpack_from("<IIIIIIII", b, 4)
                ok = 0 < w <= 8192 and 0 < h <= 8192 and 0 < frames < 10**6 and 0 < fd <= 10**6 and sz > 1000
            if ok:
                found.append((len(found), pos, sz + 8, b[:4].decode(), w, h, frames, fn / fd))
                pos = (pos + sz + 8 + 4095) // 4096 * 4096
            else:
                pos += 4096
    return found


def wanted(entry, flt):
    if not flt:
        return True
    if "x" in flt:
        return f"{entry[4]}x{entry[5]}" == flt
    for part in flt.split(","):
        lo, _, hi = part.partition("-")
        if int(lo) <= entry[0] <= int(hi or lo):
            return True
    return False


def main():
    command, path = sys.argv[1], sys.argv[2]
    videos = scan(path)
    if command == "index":
        with open("movies_index.csv", "w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["index", "offset", "bytes", "magic", "width", "height", "frames", "fps", "seconds"])
            for v in videos:
                w.writerow([*v[:7], f"{v[7]:.2f}", f"{v[6] / v[7]:.1f}"])
        print(f"{len(videos)} videos, {sum(v[2] for v in videos) / 2**30:.2f} GiB, "
              f"{sum(v[6] / v[7] for v in videos) / 3600:.2f} hours -> movies_index.csv")
    elif command == "carve":
        out = sys.argv[3]
        flt = sys.argv[4] if len(sys.argv) > 4 else ""
        os.makedirs(out, exist_ok=True)
        done = 0
        with open(path, "rb") as f:
            for v in videos:
                if not wanted(v, flt):
                    continue
                name = os.path.join(out, f"movie_{v[0]:03d}_{v[4]}x{v[5]}_{v[6] / v[7]:.0f}s.bk2")
                if not (os.path.exists(name) and os.path.getsize(name) == v[2]):
                    f.seek(v[1])
                    with open(name, "wb") as o:
                        o.write(f.read(v[2]))
                done += 1
        print(f"{done} videos in {out}")
    else:
        print(__doc__)


if __name__ == "__main__":
    main()
