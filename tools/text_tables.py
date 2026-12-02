"""Reader for the text tables in data.rpf (files with "0DRP" at byte 16).

Worked out from the files:
  * pointers are stored as 0x50000000 + file offset
  * a list of region records (16 bytes each):
      u32 0x0101, u32 size, u64 pointer   -> hash table
      u32 0x0010, u32 size, u64 pointer   -> string chunk (NUL-terminated strings);
                                             large tables have several chunks
  * the hash table is a list of groups: 16 control bytes, then 16 slots of
    16 bytes. A control byte below 0x80 marks a used slot (it equals the low
    7 bits of the key). Slot = u32 key, u32 0, u64 value; record number =
    value >> 24.
  * two records before the table record sits the record array (16 bytes per
    string). The second u64 of a record locates the text: low 20 bits = chunk
    id (the first record's id is chunk 0), the rest = byte offset in the chunk.
  * key = Jenkins one-at-a-time hash of the label in lower case.
  Checked: disp_account_picker -> "Account Picker", ib_select -> "Select",
  ib_back -> "Back", in all 13 language tables.

  python tools/text_tables.py <dir with carved files> [LABEL ...]
      with labels: prints their text; without: writes text_tables.csv
"""
import csv
import os
import struct
import sys


def joaat(text):
    h = 0
    for c in text.lower().encode():
        h = (h + c) & 0xFFFFFFFF
        h = (h + (h << 10)) & 0xFFFFFFFF
        h ^= h >> 6
    h = (h + (h << 3)) & 0xFFFFFFFF
    h ^= h >> 11
    return (h + (h << 15)) & 0xFFFFFFFF


RECORD = struct.pack("<I", 0x0101)


def read_table(data):
    """Returns {key_hash: text} or None when the file is not a text table."""
    if data[16:20] != b"0DRP":
        return None
    pos = data.find(RECORD)
    while pos >= 0:
        if pos % 8 == 0 and pos + 32 <= len(data):
            t1, s1, p1, t2, s2, p2 = struct.unpack_from("<IIQIIQ", data, pos)
            if t2 == 0x10 and p1 >> 28 == 5 and p2 >> 28 == 5:
                break
        pos = data.find(RECORD, pos + 1)
    else:
        return None
    table = p1 - 0x50000000
    if table + s1 > len(data) or pos < 32:
        return None
    # Two records before the table record: the per-string record array.
    _, rec_size, rec_ptr = struct.unpack_from("<IIQ", data, pos - 32)
    records = rec_ptr - 0x50000000
    if rec_ptr >> 28 != 5 or records + rec_size > len(data):
        return None
    chunks, rec = [], pos + 16
    while rec + 16 <= len(data):
        kind, size, ptr = struct.unpack_from("<IIQ", data, rec)
        start = ptr - 0x50000000
        if kind != 0x10 or ptr >> 28 != 5 or start + size > len(data):
            break
        chunks.append(data[start:start + size])
        rec += 16
    count = rec_size // 16
    if not chunks or not count:
        return None
    first_id = struct.unpack_from("<Q", data, records + 8)[0] & 0xFFFFF
    out = {}
    for group in range(table, table + s1 - 271, 272):
        ctrl = data[group:group + 16]
        for i in range(16):
            if ctrl[i] < 0x80:
                key, _, value = struct.unpack_from("<IIQ", data, group + 16 + i * 16)
                index = value >> 24
                if index >= count:
                    continue
                where = struct.unpack_from("<Q", data, records + index * 16 + 8)[0]
                chunk, offset = (where & 0xFFFFF) - first_id, where >> 20
                if 0 <= chunk < len(chunks) and offset < len(chunks[chunk]):
                    text = chunks[chunk]
                    end = text.find(b"\0", offset)
                    out[key] = text[offset:end if end >= 0 else len(text)].decode("utf-8", "replace")
    return out


def load_all(folder):
    tables = {}
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        with open(path, "rb") as f:
            head = f.read(20)
            if head[16:20] != b"0DRP":
                continue
            table = read_table(head + f.read())
        if table:
            tables[name] = table
    return tables


if __name__ == "__main__":
    tables = load_all(sys.argv[1])
    labels = sys.argv[2:]
    if labels:
        for label in labels:
            key = joaat(label)
            hits = {(n, t[key]) for n, t in tables.items() if key in t}
            print(label, f"{key:08X}", sorted(hits) or "not found")
    else:
        with open("text_tables.csv", "w", newline="", encoding="utf-8") as f:
            w = csv.writer(f)
            w.writerow(["file", "key_hash", "text"])
            for name, table in tables.items():
                for key, text in sorted(table.items()):
                    w.writerow([name, f"{key:08X}", text])
        print(f"{len(tables)} text tables, {sum(len(t) for t in tables.values())} entries -> text_tables.csv")
