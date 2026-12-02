import struct
import zlib
from pathlib import Path

src = Path("resource_dumps/resource_081_000004D7.bin")
dst = Path("resource_081_bc4.png")

data = src.read_bytes()
width = height = 1024

if len(data) != (width // 4) * (height // 4) * 8:
    raise ValueError(f"Unexpected BC4 size: {len(data)}")

pixels = bytearray(width * height)

def decode_block(block):
    a, b = block[0], block[1]
    bits = int.from_bytes(block[2:8], "little")

    palette = [a, b]

    if a > b:
        for i in range(1, 7):
            palette.append(((7-i)*a + i*b) // 7)
    else:
        for i in range(1, 5):
            palette.append(((5-i)*a + i*b) // 5)
        palette.extend([0, 255])

    values = []
    for i in range(16):
        index = (bits >> (3*i)) & 7
        values.append(palette[index])

    return values

offset = 0

for by in range(height // 4):
    for bx in range(width // 4):
        block = data[offset:offset+8]
        offset += 8

        values = decode_block(block)

        for y in range(4):
            for x in range(4):
                px = bx*4 + x
                py = by*4 + y
                pixels[py*width + px] = values[y*4+x]

def png_chunk(kind, payload):
    return (
        struct.pack(">I", len(payload)) + kind + payload +
        struct.pack(">I", zlib.crc32(kind + payload) & 0xffffffff)
    )

raw = b"".join(
    b"\x00" + pixels[y*width:(y+1)*width]
    for y in range(height)
)

png = (
    b"\x89PNG\r\n\x1a\n" +
    png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)) +
    png_chunk(b"IDAT", zlib.compress(raw)) +
    png_chunk(b"IEND", b"")
)

dst.write_bytes(png)
print(f"Created: {dst.resolve()}")
