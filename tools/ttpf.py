"""Read-only RDS5 / ETPF helpers shared by the Python research tools.

Layouts mirror src/rds5.rs and src/etpf.rs. Nothing here writes to the dump.
"""
import os
import shutil
import struct
import subprocess
import tempfile
import zlib
from collections import namedtuple

Boundary = namedtuple("Boundary", "physical codec virtual padding")
Chunk = namedtuple("Chunk", "index physical stored virtual size codec")
Record = namedtuple(
    "Record",
    "index a b c d width height packed_mips non_tail_mips mip_count fmt depth "
    "dimension mode page virtual_base stream_meta unmapped name_hash",
)

# dxgi code -> (name, block size in pixels, bytes per block/pixel)
FORMATS = {
    10: ("RGBA16F", 1, 8),
    28: ("RGBA8", 1, 4),
    29: ("RGBA8_SRGB", 1, 4),
    54: ("R16F", 1, 2),
    61: ("R8", 1, 1),
    65: ("A8", 1, 1),
    71: ("BC1", 4, 8),
    72: ("BC1_SRGB", 4, 8),
    74: ("BC2", 4, 16),
    77: ("BC3", 4, 16),
    78: ("BC3_SRGB", 4, 16),
    80: ("BC4", 4, 8),
    83: ("BC5", 4, 16),
    87: ("BGRA8", 1, 4),
    91: ("BGRA8_SRGB", 1, 4),
    95: ("BC6H", 4, 16),
    98: ("BC7", 4, 16),
    99: ("BC7_SRGB", 4, 16),
}


# RDS5 codec number -> (bcpack sub-command, bytes per block). The codec number
# is the BCn format number. Decoding is done by the `bcpack` CLI from
# https://github.com/Ahmet-Dedeler/bcpack-rs (set BCPACK_BIN or put it on PATH).
BCPACK_CODECS = {1: ("decode-bc1", 8), 3: ("decode-bc3", 16), 4: ("decode-bc4", 8),
                 5: ("decode-bc5", 16), 7: ("decode-bc7", 16)}


def bcpack_binary():
    return os.environ.get("BCPACK_BIN") or shutil.which("bcpack")


def decode_bcpack(codec, stored, size):
    """Returns `size` bytes of BC blocks in tiled order, or None on failure."""
    binary = bcpack_binary()
    if binary is None or codec not in BCPACK_CODECS or size % BCPACK_CODECS[codec][1]:
        return None
    command, block_bytes = BCPACK_CODECS[codec]
    with tempfile.TemporaryDirectory() as tmp:
        src, dst = os.path.join(tmp, "chunk.bin"), os.path.join(tmp, "out.blocks")
        with open(src, "wb") as f:
            f.write(stored)
        run = subprocess.run([binary, command, src, str(size // block_bytes), dst],
                             capture_output=True)
        if run.returncode != 0 or not os.path.exists(dst):
            return None
        with open(dst, "rb") as f:
            out = f.read()
    return out if len(out) == size else None


def decode_boundary(raw):
    return Boundary(
        physical=(raw & 0x03FF_FFFF) * 256,
        codec=(raw >> 26) & 0x0F,
        virtual=((raw >> 30) & 0x003F_FFFF) * 4096,
        padding=raw >> 52,
    )


class Rds5:
    def __init__(self, path):
        self.path = path
        self.f = open(path, "rb")
        head = self.f.read(16)
        if head[:4] != b"RDS5":
            raise ValueError("not an RDS5 container")
        self.count = struct.unpack_from("<I", head, 4)[0]
        raw_vs = struct.unpack_from("<Q", head, 8)[0]
        self.virtual_size = raw_vs & 0x00FF_FFFF_FFFF_FFFF
        table = self.f.read(self.count * 8)
        self.boundaries = [
            decode_boundary(v) for (v,) in struct.iter_unpack("<Q", table)
        ]
        self.chunks = []
        for i in range(self.count - 1):
            s, e = self.boundaries[i], self.boundaries[i + 1]
            self.chunks.append(
                Chunk(i, s.physical, e.physical - s.physical - s.padding,
                      s.virtual, e.virtual - s.virtual, s.codec)
            )

    def stored(self, chunk):
        self.f.seek(chunk.physical)
        return self.f.read(chunk.stored)

    def decode(self, chunk):
        """Returns decoded bytes, or None when the codec has no decoder here."""
        data = self.stored(chunk)
        if chunk.codec == 0:
            return data if len(data) == chunk.size else None
        if chunk.codec == 8:
            out = zlib.decompress(data)
            if len(out) != chunk.size:
                raise ValueError(f"chunk {chunk.index}: zlib size mismatch")
            return out
        return decode_bcpack(chunk.codec, data, chunk.size)


def parse_etpf(meta):
    if meta[:4] != b"ETPF":
        raise ValueError("first chunk is not ETPF")
    version, count, area = struct.unpack_from("<III", meta, 4)
    records = []
    hashes = 16 + count * 16  # one u64 per record follows the descriptor table
    for i in range(count):
        a, b, c, d = struct.unpack_from("<IIII", meta, 16 + i * 16)
        page = c & 0x1F_FFFF
        packed, non_tail = a >> 28, b & 7
        records.append(Record(
            index=i, a=a, b=b, c=c, d=d,
            width=(a & 0x3FFF) + 1,
            height=((a >> 14) & 0x3FFF) + 1,
            packed_mips=packed, non_tail_mips=non_tail,
            mip_count=packed + non_tail,
            fmt=(b >> 3) & 0x7F,
            depth=((b >> 10) & 0x7FF) + 1,
            dimension=(b >> 21) & 3,
            mode=b >> 23,
            page=page, virtual_base=page * 4096,
            stream_meta=c >> 21,
            unmapped=page == 0 or page == 0x1F_FFFF,
            name_hash=struct.unpack_from("<Q", meta, hashes + i * 8)[0],
        ))
    return version, area, records


def mip_bytes(width, height, fmt, level=0):
    name, block, size = FORMATS[fmt]
    w, h = max(width >> level, 1), max(height >> level, 1)
    return ((w + block - 1) // block) * ((h + block - 1) // block) * size
