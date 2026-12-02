"""Reader for the PSIN files in data.rpf (typed object data with its own schema).

Worked out from the UI style sheet (archive offset 0x1C33F000):

  Sections: tag (4 bytes) + big-endian u32 size, back to back:
    PSIN  data      LSCH  struct schema      LENM  enums      LSNS  (not read:
    groups of 16-byte records that look random; purpose unknown)
  LENM: 24-byte enum records (u32 name hash, u32, 8 x 0xEE, u32 value count,
    u32 0), then per value 16 bytes (i64 value, u32 name hash, u32 0).
  PSIN: a list of 16-byte block headers (u32 type, u32 size, 8 x 0xAA), then
    the blocks, each aligned to 16 bytes. Block type 7 holds pointers; every
    other block holds structs of the type with that hash.
  Pointer (u64): low 20 bits = block number (1-based), the rest = byte offset.
  Array type 0x5C: u32 count, u32 capacity, u64 pointer.
  Array type 0x52: u64 pointer, u16 count, u16 capacity, u32 0.
  Keyed list 0x71: u64, u64 pointer, u16 count, u16 capacity; the elements are
    (key, value) pairs sorted by key. The member's reference holds the member
    numbers of the key and value descriptors (value << 16 | key).
  Map 0x75: u32 group count, u32 entry count, u64 pointer to the groups. A
    group is 16 control bytes followed by 16 (key, value) slots; a control
    byte with the top bit set marks an empty slot.
  Type 0x84D: a 64-bit id (the object's own name hash sits in the low half).
  LSCH: 32-byte struct records (u32 name hash, u32 signature, u32 flags, u32 0,
    8 x 0xAA, u32 size, u16 0, u16 member count), then 16-byte member records
    (u32 name hash, u32 offset, u16 type, u16 sub, u32 reference).
  Names are Jenkins one-at-a-time hashes of the lower-case name. Known names
  are listed in names/pso_names.txt; unknown ones print as hashes.

  python tools/pso.py <file.psin>        prints every object reachable from
                                         the root as a tree
"""
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def joaat(text):
    h = 0
    for c in text.lower().encode():
        h = (h + c) & 0xFFFFFFFF
        h = (h + (h << 10)) & 0xFFFFFFFF
        h ^= h >> 6
    h = (h + (h << 3)) & 0xFFFFFFFF
    h ^= h >> 11
    return (h + (h << 15)) & 0xFFFFFFFF


def load_names():
    names = {}
    for path in (ROOT / "names").glob("*.txt"):
        for line in path.read_text().split():
            names[joaat(line)] = line
    return names


# member type -> (size in bytes, kind)
TYPES = {
    0x01: (1, "bool"), 0x11: (1, "u8"), 0x13: (2, "u16"), 0x10: (4, "u32"),
    0x14: (4, "u32"), 0x21: (4, "float"), 0x4A: (4, "hash"),
    0x60: (1, "enum"), 0x61: (2, "enum"), 0x62: (4, "enum"), 0x64: (4, "flags"), 0x65: (4, "flags"),
    0x30: (8, "vec2"), 0x34: (16, "vec4"), 0x24F: (8, "raw8"), 0x84D: (8, "id"),
    0x71: (24, "keyed"), 0x75: (16, "map"),
    0x07: (8, "pointer"), 0x52: (16, "array"), 0x5C: (16, "array"), 0x05: (0, "struct"),
}


class Pso:
    def __init__(self, data, names=None):
        self.d, self.names = data, names or {}
        if data[:4] != b"PSIN":
            raise ValueError("not a PSIN file")
        psin_size = struct.unpack_from(">I", data, 4)[0]
        pos, self.blocks = 8, []
        while data[pos + 8:pos + 16] == b"\xaa" * 8:
            self.blocks.append(struct.unpack_from("<II", data, pos))
            pos += 16
        self.starts = []
        for _, size in self.blocks:
            pos = (pos + 15) // 16 * 16
            self.starts.append(pos)
            pos += size
        self.sections, q = {}, psin_size
        while q + 8 <= len(data):
            tag, size = data[q:q + 4], struct.unpack_from(">I", data, q + 4)[0]
            if size < 8:
                break
            self.sections[tag] = (q, size)
            q += size
        self.structs, self.enums = {}, {}
        if b"LSCH" in self.sections:
            self._schema(*self.sections[b"LSCH"])
        if b"LENM" in self.sections:
            self._enums(*self.sections[b"LENM"])

    def _schema(self, off, size):
        d, p, order = self.d, off + 8, []
        while p + 32 <= off + size and d[p + 16:p + 24] == b"\xaa" * 8:
            h, _, flags, _, _, _, ssize, _, count = struct.unpack_from("<IIIIIIIHH", d, p)
            order.append((h, ssize, count))
            p += 32
        for h, ssize, count in order:
            members = [struct.unpack_from("<IIHHI", d, p + 16 * k) for k in range(count)]
            p += 16 * count
            self.structs[h] = (ssize, members)

    def _enums(self, off, size):
        d, p, order = self.d, off + 8, []
        while p + 24 <= off + size and d[p + 8:p + 16] == b"\xee" * 8:
            h, _, _, _, count, _ = struct.unpack_from("<IIIIII", d, p)
            order.append((h, count))
            p += 24
        for h, count in order:
            # 16 bytes per value: i64 value, u32 name hash, u32 0
            self.enums[h] = {struct.unpack_from("<q", d, p + 16 * k)[0]:
                             struct.unpack_from("<I", d, p + 16 * k + 8)[0] for k in range(count)}
            p += 16 * count

    def name(self, h):
        return self.names.get(h, f"#{h:08X}")

    def resolve(self, pointer):
        block, offset = (pointer & 0xFFFFF) - 1, pointer >> 20
        if pointer == 0 or not 0 <= block < len(self.blocks):
            return None
        return block, self.starts[block] + offset

    def root(self):
        """The root is the one struct block that nothing else points into: block of the first schema struct."""
        first = next(iter(self.structs))
        for i, (t, _) in enumerate(self.blocks):
            if t == first:
                return first, self.starts[i]
        raise ValueError("root block not found")

    def dump_struct(self, type_hash, at, depth, out, seen):
        size, members = self.structs[type_hash]
        d, pad = self.d, "  " * depth
        for i, (mname, off, typ, sub, ref) in enumerate(members):
            if mname == 0x100:  # element descriptor of an array member
                continue
            width, kind = TYPES.get(typ, (0, f"type{typ:#x}"))
            p, label = at + off, self.name(mname)
            if kind == "float":
                out.append(f"{pad}{label} = {struct.unpack_from('<f', d, p)[0]:g}")
            elif kind == "bool":
                out.append(f"{pad}{label} = {'true' if d[p] else 'false'}")
            elif kind in ("u8", "u16", "u32"):
                out.append(f"{pad}{label} = {int.from_bytes(d[p:p + width], 'little')}")
            elif kind == "color":
                b, g, r, a = d[p:p + 4]
                out.append(f"{pad}{label} = 0x{d[p:p + 4][::-1].hex().upper()} (bytes {d[p:p+4].hex(' ')})")
            elif kind == "hash":
                out.append(f"{pad}{label} = {self.name(struct.unpack_from('<I', d, p)[0])}")
            elif kind in ("enum", "flags"):
                value = int.from_bytes(d[p:p + width], "little", signed=kind == "enum")
                names = self.enums.get(ref, {})
                text = self.name(names[value]) if value in names else ""
                out.append(f"{pad}{label} = {value}" + (f" ({text})" if text else ""))
            elif kind in ("vec2", "vec4"):
                vals = struct.unpack_from(f"<{width // 4}f", d, p)
                out.append(f"{pad}{label} = ({', '.join(f'{v:g}' for v in vals)})")
            elif kind == "id":
                v = struct.unpack_from("<Q", d, p)[0]
                out.append(f"{pad}{label} = {self.name(v) if v < 1 << 32 else f'#{v:016X}'}")
            elif kind in ("keyed", "map"):
                kdesc, vdesc = members[ref & 0xFFFF], members[ref >> 16]
                ksize = TYPES[kdesc[2]][0]
                vsize = self.structs[vdesc[4]][0] if vdesc[2] == 0x05 else TYPES[vdesc[2]][0]
                voff = (ksize + min(vsize, 8) - 1) // min(vsize, 8) * min(vsize, 8)
                pair = (voff + vsize + 7) // 8 * 8 if max(ksize, vsize) >= 8 else voff + vsize
                slots = []
                if kind == "keyed":
                    _, ptr, count = struct.unpack_from("<QQH", d, p)
                    target = self.resolve(ptr)
                    slots = [target[1] + k * pair for k in range(count)] if target else []
                else:
                    groups, count, ptr = struct.unpack_from("<IIQ", d, p)
                    target = self.resolve(ptr)
                    for g in range(groups if target else 0):
                        base = target[1] + g * (16 + 16 * pair)
                        slots += [base + 16 + k * pair for k in range(16) if d[base + k] < 0x80]
                out.append(f"{pad}{label} {{{count}}}")
                for q in slots:
                    key = int.from_bytes(d[q:q + ksize], "little")
                    key = self.name(key) if kdesc[2] in (0x4A, 0x84D) else str(key)
                    self.dump_value(f"{key}:", vdesc, q + voff, depth + 1, out, seen)
            elif kind == "raw8":
                out.append(f"{pad}{label} = raw {d[p:p + 8].hex(' ')}")
            elif kind == "struct":
                out.append(f"{pad}{label}: {self.name(ref)}")
                self.dump_struct(ref, p, depth + 1, out, seen)
            elif kind == "pointer":
                self.dump_pointer(label, struct.unpack_from("<Q", d, p)[0], depth, out, seen)
            elif kind == "array":
                if typ == 0x5C:
                    count, _, ptr = struct.unpack_from("<IIQ", d, p)
                else:
                    ptr, count = struct.unpack_from("<QH", d, p)
                elem = members[sub]
                out.append(f"{pad}{label} [{count}]")
                target = self.resolve(ptr)
                if not target or not count:
                    continue
                _, base = target
                if elem[2] == 0x05:
                    esize = self.structs[elem[4]][0]
                    for k in range(count):
                        out.append(f"{pad}  - {self.name(elem[4])}")
                        self.dump_struct(elem[4], base + k * esize, depth + 2, out, seen)
                elif elem[2] == 0x07:
                    for k in range(count):
                        self.dump_pointer("-", struct.unpack_from("<Q", d, base + 8 * k)[0], depth + 1, out, seen)
                else:
                    out.append(f"{pad}  (elements of type {elem[2]:#x} not decoded)")
            else:
                out.append(f"{pad}{label} = ? ({kind})")

    def dump_value(self, label, desc, at, depth, out, seen):
        """One value described by a member record, printed as 'label value'."""
        pad, d, typ = "  " * depth, self.d, desc[2]
        width, kind = TYPES.get(typ, (0, f"type{typ:#x}"))
        if kind == "pointer":
            self.dump_pointer(label, struct.unpack_from("<Q", d, at)[0], depth, out, seen)
        elif kind == "struct":
            out.append(f"{pad}{label} {self.name(desc[4])}")
            self.dump_struct(desc[4], at, depth + 1, out, seen)
        elif kind == "hash":
            out.append(f"{pad}{label} {self.name(struct.unpack_from('<I', d, at)[0])}")
        elif kind == "float":
            out.append(f"{pad}{label} {struct.unpack_from('<f', d, at)[0]:g}")
        elif kind == "raw8":
            out.append(f"{pad}{label} raw {d[at:at + 8].hex(' ')}")
        else:
            out.append(f"{pad}{label} {int.from_bytes(d[at:at + width], 'little')}")

    def dump_pointer(self, label, pointer, depth, out, seen):
        pad = "  " * depth
        target = self.resolve(pointer)
        if target is None:
            out.append(f"{pad}{label} = null")
            return
        block, at = target
        type_hash = self.blocks[block][0]
        if type_hash not in self.structs:
            out.append(f"{pad}{label} -> block {block} (type {type_hash:#x})")
            return
        out.append(f"{pad}{label} -> {self.name(type_hash)}")
        if at in seen:
            out.append(f"{pad}  (shown above)")
            return
        seen.add(at)
        self.dump_struct(type_hash, at, depth + 1, out, seen)

    def dump(self):
        type_hash, at = self.root()
        out = [self.name(type_hash)]
        self.dump_struct(type_hash, at, 1, out, set())
        return out


if __name__ == "__main__":
    names = load_names()
    for path in sys.argv[1:]:
        print("\n".join(Pso(open(path, "rb").read(), names).dump()))
