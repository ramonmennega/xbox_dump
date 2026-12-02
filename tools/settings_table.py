"""Lists the settings menu definition compiled into the game executable.

  python tools/settings_table.py <game_scarlett_master.exe> <SETTINGS text table> [out.csv]

The settings menu is not described in data.rpf: the screen SCRN_SettingsMenu only
binds to settings_menu.DataProvider. The entries come from a data table in the
executable (found 2 December at file offset 0x06C56254): a run of records whose
words include the joaat hashes of the SETTINGS text table labels (subheader, label,
description, value names), in menu order. The record layout varies in length and is
not decoded yet, so this tool lists the label hashes in file order with their text.

The SETTINGS text table is the 0DRP file in data.rpf whose keys include the hashes
of MO_RDF and MO_PREVIEW_PAUSE (English copy at archive offset 0x1B83010, 823
strings); carve data.rpf with tools/carve_rpf.py to get it.

The table is located automatically as the densest run of SETTINGS label hashes on
4-byte boundaries. Read only.
"""
import csv
import struct
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).parent))
import text_tables  # noqa: E402

GAP = 0x100   # a run of the table may have at most this many bytes between label hashes


def main():
    exe, table = Path(sys.argv[1]), Path(sys.argv[2])
    out = Path(sys.argv[3]) if len(sys.argv) > 3 else None
    texts = text_tables.read_table(table.read_bytes())
    keys = np.array(sorted(texts), dtype=np.uint32)
    data = np.memmap(exe, dtype=np.uint8, mode="r")
    words = np.frombuffer(data[: len(data) // 4 * 4], dtype="<u4")
    hits = np.nonzero(np.isin(words, keys))[0] * 4
    # runs of aligned hits; the settings table is the longest one
    runs, start = [], 0
    for i in range(1, len(hits) + 1):
        if i == len(hits) or hits[i] - hits[i - 1] > GAP:
            runs.append((i - start, start, i))
            start = i
    n, a, b = max(runs)
    rows = []
    for off in hits[a:b]:
        h = struct.unpack_from("<I", data, int(off))[0]
        rows.append((int(off), h, texts[h]))
    print(f"settings table: 0x{rows[0][0]:08X} - 0x{rows[-1][0]:08X}, {len(rows)} label hashes, "
          f"{len({r[1] for r in rows})} distinct")
    if out:
        with open(out, "w", newline="", encoding="utf-8") as f:
            w = csv.writer(f)
            w.writerow(["file_offset", "label_hash", "text"])
            w.writerows((f"0x{o:08X}", f"{h:08X}", t) for o, h, t in rows)
        print(out)
    else:
        for o, h, t in rows:
            print(f"0x{o:08X} {h:08X} {t[:90]}")


if __name__ == "__main__":
    main()
