"""Reader for the RBF0 files found in data.rpf (UI screens, prefabs, styles).

Layout, worked out from the files themselves:

  "RBF0", u16 0xFFFB, u32 1      (three files have u16 0 here instead)
  root:    u16 name_len, name, 6-byte node header
  then a stream of u16 tags. Low 12 bits = name index, high 4 bits = type.
    0xFFFF           end of the current node
    0xFFFD           bytes value of the current node: u32 length, data
    a new index      is followed by u16 name_len, name (names are numbered
                     in order of first use; the root name is index 0)
    type 0           node: 6-byte header (the last u16 is its attribute count)
    type 6           string attribute: u16 length, text
    type 1           i64 attribute      type 4   f64 attribute
    type 2/3         boolean true/false
    type 5           never seen in data.rpf; read as three f32 (unverified)

  Three files have u16 0 instead of the 0xFFFB marker; in those, integers and
  floats are 32-bit.

  Check: all 1,263 RBF0 files in data.rpf parse to their exact end.

  python tools/rbf.py <file.rbf> [more ...]        prints a readable tree
"""
import struct
import sys


class Node:
    def __init__(self, name):
        self.name, self.attrs, self.children, self.value = name, [], [], None

    def find(self, name):
        return [c for c in self.children if c.name == name]

    def walk(self):
        yield self
        for c in self.children:
            yield from c.walk()

    def dump(self, depth=0, out=None):
        out = [] if out is None else out
        attrs = "".join(f' {k}="{v}"' for k, v in self.attrs)
        value = f" = {self.value}" if self.value is not None else ""
        out.append(f'{"  " * depth}{self.name}{attrs}{value}')
        for c in self.children:
            c.dump(depth + 1, out)
        return out


def parse(data):
    if data[:4] != b"RBF0":
        raise ValueError("not an RBF0 file")
    pos = 4
    names = []

    def read_name():
        nonlocal pos
        (n,) = struct.unpack_from("<H", data, pos)
        text = data[pos + 2:pos + 2 + n].decode("latin1")
        pos += 2 + n
        return text

    wide = True
    marker = struct.unpack_from("<H", data, pos)[0]
    if marker == 0xFFFB:
        pos += 6          # marker, u32 version
    elif marker == 0:
        pos += 2          # variant without the marker: the root is tag 0 directly
        wide = False      # ... and numbers are 32-bit
    else:
        raise ValueError(f"unexpected header marker {marker:#x}")
    names.append(read_name())
    root = Node(names[0])
    pos += 6
    stack = [root]
    while pos < len(data) and stack:
        (tag,) = struct.unpack_from("<H", data, pos)
        pos += 2
        if tag == 0xFFFF:
            stack.pop()
            continue
        if tag == 0xFFFD:
            (n,) = struct.unpack_from("<I", data, pos)
            raw = data[pos + 4:pos + 4 + n]
            pos += 4 + n
            text = raw.rstrip(b"\0")
            printable = all(32 <= c < 127 for c in text)
            stack[-1].value = text.decode("latin1") if printable else "0x" + raw.hex()
            continue
        index, kind = tag & 0x0FFF, tag >> 12
        if index == len(names):
            names.append(read_name())
        elif index > len(names):
            raise ValueError(f"name index {index} out of order at {pos - 2:#x}")
        name = names[index]
        if kind == 0:
            node = Node(name)
            pos += 6
            stack[-1].children.append(node)
            stack.append(node)
        elif kind == 6:
            (n,) = struct.unpack_from("<H", data, pos)
            stack[-1].attrs.append((name, data[pos + 2:pos + 2 + n].decode("latin1")))
            pos += 2 + n
        elif kind == 1:
            stack[-1].attrs.append((name, struct.unpack_from("<q" if wide else "<i", data, pos)[0]))
            pos += 8 if wide else 4
        elif kind == 4:
            stack[-1].attrs.append((name, round(struct.unpack_from("<d" if wide else "<f", data, pos)[0], 6)))
            pos += 8 if wide else 4
        elif kind == 5:
            stack[-1].attrs.append((name, tuple(round(v, 6) for v in struct.unpack_from("<3f", data, pos))))
            pos += 12
        elif kind in (2, 3):
            stack[-1].attrs.append((name, "true" if kind == 2 else "false"))
        else:
            raise ValueError(f"unknown type {kind} for {name} at {pos - 2:#x}")
    return root, pos


if __name__ == "__main__":
    for path in sys.argv[1:]:
        with open(path, "rb") as f:
            tree, used = parse(f.read())
        print("\n".join(tree.dump()))
