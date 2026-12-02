"""Texture name hashes.

Confirmed: the u64 stored per ETPF record is the first 64 bits (h1) of
MurmurHash3_x64_128, seed 0, over the lowercase texture name with no path
and no extension, e.g. "icon_exit" or "overpassmedium".

  python tools/name_hashes.py hash icon_exit
  python tools/name_hashes.py crack candidates.txt [more.txt ...]
      Tests one candidate name per line against every span_index.csv found
      under resource_spans*/ and adds the hits to names/known_names.txt.
  python tools/name_hashes.py apply
      Writes names.csv (record, name_hash, name, file) next to each
      span_index.csv, using names/known_names.txt.
"""
import csv
import glob
import sys
from pathlib import Path

M = (1 << 64) - 1
ROOT = Path(__file__).resolve().parent.parent
KNOWN = ROOT / "names" / "known_names.txt"


def _rotl(x, r):
    return ((x << r) | (x >> (64 - r))) & M


def _fmix(k):
    k ^= k >> 33
    k = (k * 0xFF51AFD7ED558CCD) & M
    k ^= k >> 33
    k = (k * 0xC4CEB9FE1A85EC53) & M
    return k ^ (k >> 33)


def name_hash(name):
    """MurmurHash3_x64_128(name, seed 0), first 64 bits."""
    b = name.encode() if isinstance(name, str) else name
    c1, c2 = 0x87C37B91114253D5, 0x4CF5AD432745937F
    h1 = h2 = 0
    n = len(b)
    for i in range(0, n - n % 16, 16):
        k1 = int.from_bytes(b[i:i + 8], "little")
        k2 = int.from_bytes(b[i + 8:i + 16], "little")
        k1 = (_rotl((k1 * c1) & M, 31) * c2) & M
        h1 = ((_rotl(h1 ^ k1, 27) + h2) * 5 + 0x52DCE729) & M
        k2 = (_rotl((k2 * c2) & M, 33) * c1) & M
        h2 = ((_rotl(h2 ^ k2, 31) + h1) * 5 + 0x38495AB5) & M
    tail = b[n - n % 16:]
    if len(tail) > 8:
        h2 ^= (_rotl((int.from_bytes(tail[8:], "little") * c2) & M, 33) * c1) & M
    if tail:
        h1 ^= (_rotl((int.from_bytes(tail[:8], "little") * c1) & M, 31) * c2) & M
    h1 ^= n
    h2 ^= n
    h1 = (h1 + h2) & M
    h2 = (h2 + h1) & M
    return (_fmix(h1) + _fmix(h2)) & M


def indexes():
    return sorted(Path(p) for p in glob.glob(str(ROOT / "resource_spans*" / "span_index.csv")))


def load_known():
    return set(KNOWN.read_text().split()) if KNOWN.exists() else set()


def crack(files):
    targets = set()
    for index in indexes():
        with open(index, newline="") as f:
            targets.update(int(row["name_hash"], 16) for row in csv.DictReader(f))
    known, before = load_known(), 0
    before = len(known)
    for path in files:
        with open(path, errors="ignore") as f:
            for line in f:
                name = line.strip().lower()
                if name and name_hash(name) in targets:
                    known.add(name)
    KNOWN.parent.mkdir(exist_ok=True)
    KNOWN.write_text("\n".join(sorted(known)) + "\n", newline="\n")
    print(f"{len(known) - before} new names, {len(known)} known in total")


def apply():
    by_hash = {name_hash(n): n for n in load_known()}
    for index in indexes():
        with open(index, newline="") as f:
            rows = list(csv.DictReader(f))
        named = [(r["record"], r["name_hash"], by_hash[int(r["name_hash"], 16)], r["file"])
                 for r in rows if int(r["name_hash"], 16) in by_hash]
        with open(index.parent / "names.csv", "w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["record", "name_hash", "name", "file"])
            w.writerows(named)
        print(f"{index.parent.name}: {len(named)} of {len(rows)} named")


if __name__ == "__main__":
    assert name_hash("overpassmedium") == 0xC78E6FB422B99E99
    command = sys.argv[1] if len(sys.argv) > 1 else ""
    if command == "hash":
        print(f"{name_hash(sys.argv[2].lower()):016X}")
    elif command == "crack":
        crack(sys.argv[2:])
    elif command == "apply":
        apply()
    else:
        print(__doc__)
