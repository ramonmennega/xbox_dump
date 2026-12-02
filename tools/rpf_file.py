"""Reads one complete file out of an RPF9 archive at a known offset.

Files are stored in 64 KiB blocks. A block is either a zlib stream or, when
it does not compress, raw bytes. tools/carve_rpf.py cannot see raw blocks, so
files ending in one come out short. For PSIN files the true length is known
from the section headers, which lets the raw tail be recovered here.

  python tools/rpf_file.py <archive.rpf> <hex offset> <out file>
"""
import struct
import sys
import zlib

BLOCK = 65536


def read_blocks(f, offset):
    """Returns (data, end_offset) for the run of zlib blocks starting at offset."""
    f.seek(offset)
    raw = f.read(64 << 20)
    pos, out = 0, bytearray()
    while pos + 2 <= len(raw) and raw[pos] == 0x78 and raw[pos + 1] in (0x01, 0x5E, 0x9C, 0xDA):
        z = zlib.decompressobj()
        try:
            piece = z.decompress(raw[pos:])
        except zlib.error:
            break
        if not z.eof:
            break
        out += piece
        pos = len(raw) - len(z.unused_data)
        if len(piece) != BLOCK:
            break
        # Blocks are padded apart by a few bytes; step to the next zlib header if it is close.
        for skip in range(0, 64):
            if raw[pos + skip:pos + skip + 1] == b"\x78" and raw[pos + skip + 1:pos + skip + 2] in (b"\x01", b"\x5e", b"\x9c", b"\xda"):
                pos += skip
                break
    return bytes(out), offset + pos, raw[pos:pos + 2 * BLOCK]


def psin_length(data):
    """Total length of a PSIN file according to its section headers, or None if not all are visible yet."""
    pos = 0
    while pos + 8 <= len(data):
        tag, size = data[pos:pos + 4], struct.unpack_from(">I", data, pos + 4)[0]
        if not tag.isalpha() or size < 8:
            return pos
        pos += size
    return pos if pos <= len(data) else pos  # pos > len: need more


def read_psin(path, offset):
    with open(path, "rb") as f:
        data, end, tail = read_blocks(f, offset)
    if data[:4] != b"PSIN":
        raise ValueError("no PSIN file at this offset")
    need = psin_length(data)
    while need > len(data):
        missing = need - len(data)
        if missing > len(tail):
            raise ValueError("file continues beyond what could be recovered")
        data += tail[:missing]  # raw, uncompressed tail
        tail = tail[missing:]
        need = psin_length(data)
    return data[:need]


if __name__ == "__main__":
    out = read_psin(sys.argv[1], int(sys.argv[2], 16))
    with open(sys.argv[3], "wb") as f:
        f.write(out)
    print(f"{len(out)} bytes")
