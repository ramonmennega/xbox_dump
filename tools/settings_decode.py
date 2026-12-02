"""Decodes the settings menu definition compiled into the game executable.

  python tools/settings_decode.py <game_scarlett_master.exe> <SETTINGS text table> [main text csv] [out.json]

Needs capstone (pip install --user capstone).

How the menu is stored (worked out 2 December; see readme1.md):

  * Every setting is a C++ object of its own generated class. Its values sit in
    .data (around file offset 0x06C56000) as a sparse property bag: only the
    properties that are set are stored.
  * Each class has a 32-byte vtable in .rdata (around 0x06553D20); its second
    entry is a generated accessor: given a property id in edx it returns the
    address of that property, as a chain of
        cmp dword ptr [rip+slot], edx ; jne ... ; lea rax, [rip+field] ; ret
    The slots hold property ids handed out by a counter at start-up, so a slot
    identifies a property.
  * The objects are listed, in display order, as runs of vtable pointers inside
    a compiled data blob in .data (around 0x06C30E00); each run is one list.

Property slots with a meaning read from the values (strong candidates):
  5348 label   534C description   5374 subheader   537C setting id
  4AC4 slider steps   53A0 small integer (default value?)   4ABC 2/3 (choices?)
  5380 grouping hash (not the tab; same for Audio and Screen Narration)
Slots are named by their last four hex digits of the slot address.

Output: lists in blob order, each with its items and every property value.
"""
import csv
import json
import re
import struct
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).parent))
import text_tables  # noqa: E402

BASE = 0x140000000
NAMES = {0x5348: "label", 0x534C: "description", 0x5374: "subheader", 0x537C: "id",
         0x4AC4: "steps", 0x53A0: "int_53A0", 0x4ABC: "int_4ABC", 0x5380: "group"}


class Exe:
    def __init__(self, path):
        self.path = path
        self.f = open(path, "rb")
        head = self.f.read(4096)
        pe = struct.unpack_from("<I", head, 0x3C)[0]
        nsec = struct.unpack_from("<H", head, pe + 6)[0]
        opt = struct.unpack_from("<H", head, pe + 20)[0]
        self.sections = {}
        for i in range(nsec):
            o = pe + 24 + opt + 40 * i
            name = head[o:o + 8].rstrip(b"\0").decode()
            vsize, va, rsize, raw = struct.unpack_from("<IIII", head, o + 8)
            self.sections.setdefault(name, (va, raw, rsize))
        self.data = np.memmap(path, dtype=np.uint8, mode="r")

    def va(self, section, off):
        va, raw, _ = self.sections[section]
        return BASE + va + off - raw

    def raw(self, va):
        rva = va - BASE
        for s_va, s_raw, size in self.sections.values():
            if s_va <= rva < s_va + size:
                return s_raw + rva - s_va
        return None

    def u32(self, off):
        return int(struct.unpack_from("<I", self.data, off)[0])


def find_accessors(exe, lo_off, hi_off):
    """{accessor VA: [(slot VA, field file offset)]} for accessors returning fields in [lo_off, hi_off)."""
    import capstone
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
    t_va, t_raw, t_size = exe.sections[".text"]
    text = np.array(exe.data[t_raw:t_raw + t_size])
    lo, hi = exe.va(".data", lo_off), exe.va(".data", hi_off)
    starts = set()
    for opc in (b"\x48\x8d\x05", b"\x48\x8d\x0d"):          # lea rax / rcx, [rip+disp32]
        for shift in range(4):
            n = (len(text) - shift - 3) // 4
            disp = np.frombuffer(text[shift + 3:shift + 3 + n * 4].tobytes(), dtype="<i4").astype(np.int64)
            pos = shift + 4 * np.arange(n, dtype=np.int64)
            tgt = BASE + t_va + pos + 7 + disp
            for i in np.nonzero((tgt >= lo) & (tgt < hi))[0]:
                o = int(pos[i])
                if text[o:o + 3].tobytes() != opc:
                    continue
                s = o
                while s > 1 and not (text[s - 1] == 0xCC and text[s - 2] == 0xCC):
                    s -= 1
                starts.add(s)
    out = {}
    for s in sorted(starts):
        pairs, slot = [], None
        for ins in md.disasm(text[s:s + 0x800].tobytes(), BASE + t_va + s):
            if ins.mnemonic == "int3":
                break
            m = re.search(r"rip ([+-]) (0x[0-9a-f]+)", ins.op_str)
            if not m:
                continue
            t = ins.address + ins.size + int(m.group(2), 16) * (1 if m.group(1) == "+" else -1)
            if ins.mnemonic == "cmp":
                slot = t
            elif ins.mnemonic == "lea" and slot is not None:
                if lo <= t < hi:
                    pairs.append((slot, exe.raw(t)))
                slot = None
        if pairs:
            out[BASE + t_va + s] = pairs
    return out


def main():
    exe = Exe(sys.argv[1])
    texts = text_tables.read_table(Path(sys.argv[2]).read_bytes())
    main_texts = {}
    if len(sys.argv) > 3 and sys.argv[3].endswith(".csv"):
        with open(sys.argv[3], encoding="utf-8") as f:
            main_texts = {int(r["key_hash"], 16): r["text"] for r in csv.DictReader(f)}
    out_path = Path(sys.argv[-1]) if sys.argv[-1].endswith(".json") else None

    accessors = find_accessors(exe, 0x06C40000, 0x06C70000)
    objects = {acc: {"start": min(o for _, o in f), "fields": {(s & 0xFFFF): o for s, o in f}} for acc, f in accessors.items()}
    print(f"{len(objects)} setting objects")

    # vtables: the accessor is entry 1; find them in .rdata, then the runs of vtable pointers in .data
    q = np.frombuffer(exe.data[: len(exe.data) // 8 * 8], dtype="<u8")
    acc_keys = np.array(sorted(objects), dtype=np.uint64)
    vtables = {}
    for i in np.nonzero(np.isin(q, acc_keys))[0]:
        off = int(i) * 8 - 8
        vtables[exe.va(".rdata", off)] = int(q[i + 0])
    vt_keys = np.array(sorted(vtables), dtype=np.uint64)
    refs = sorted((int(i) * 8, vtables[int(q[i])]) for i in np.nonzero(np.isin(q, vt_keys))[0])
    print(f"{len(vtables)} vtables, {len(refs)} list entries")

    def text_of(h):
        return texts.get(h) or main_texts.get(h)

    def describe(obj):
        item = {"object": f"0x{obj['start']:08X}"}
        for slot, off in sorted(obj["fields"].items(), key=lambda kv: kv[1]):
            w = exe.u32(off)
            key = NAMES.get(slot, f"p{slot:04X}")
            t = text_of(w)
            item[key] = t if t is not None and key in ("label", "description", "subheader") else (
                w if w < 0x10000 else f"{w:08X}")
            if t is not None and key not in ("label", "description", "subheader"):
                item[key + "_text"] = t
        return item

    lists, cur = [], []
    for off, acc in refs:
        if cur and off - cur[-1][0] != 8:
            lists.append(cur)
            cur = []
        cur.append((off, acc))
    if cur:
        lists.append(cur)
    result = []
    for run in lists:
        items = [describe(objects[acc]) for _, acc in run]
        result.append({"blob_offset": f"0x{run[0][0]:08X}", "count": len(items), "items": items})
        first = items[0].get("label", items[0].get("subheader", "?"))
        print(f"  list at {result[-1]['blob_offset']}: {len(items):3} items, first: {first}")
    if out_path:
        out_path.write_text(json.dumps({"lists": result}, ensure_ascii=False, indent=1), encoding="utf-8")
        print(out_path)


if __name__ == "__main__":
    main()
