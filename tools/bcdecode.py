"""Turns raw texel data into a Pillow image by wrapping it in a DDS header."""
import io
import struct

import numpy as np

from PIL import Image

# sRGB variants reuse the plain decoder: the block layout is identical.
DDS_DXGI = {
    "BC1": 71, "BC1_SRGB": 71, "BC2": 74, "BC3": 77, "BC3_SRGB": 77,
    "BC4": 80, "BC5": 83, "BC6H": 95, "BC7": 98, "BC7_SRGB": 99,
}


def _dds(width, height, dxgi, data):
    pf = struct.pack("<II4sIIIII", 32, 0x4, b"DX10", 0, 0, 0, 0, 0)
    head = struct.pack("<4sIIIIIII44x", b"DDS ", 124, 0x1007, height, width,
                       len(data), 0, 1)
    head += pf + struct.pack("<IIIII", 0x1000, 0, 0, 0, 0)
    dx10 = struct.pack("<IIIII", dxgi, 3, 0, 1, 0)
    return head + dx10 + data


def to_image(name, width, height, data):
    """name is a key of ttpf.FORMATS values; data is linear top-mip bytes."""
    if name in ("RGBA8", "RGBA8_SRGB"):
        return Image.frombytes("RGBA", (width, height), data[: width * height * 4])
    if name in ("BGRA8", "BGRA8_SRGB"):
        return Image.frombytes("RGBA", (width, height),
                               data[: width * height * 4], "raw", "BGRA")
    if name in ("RGBA16F", "R16F"):
        ch = 4 if name == "RGBA16F" else 1
        f = np.frombuffer(data, np.float16, width * height * ch).astype(np.float32)
        f = np.nan_to_num(f.reshape(height, width, ch))
        peak = max(float(np.percentile(f[..., :3], 99.5)), 1e-6)
        out = (np.clip(f[..., :3] / peak, 0, 1) * 255).astype(np.uint8)
        return Image.fromarray(out if ch == 4 else out[..., 0])
    if name in ("R8", "A8"):
        return Image.frombytes("L", (width, height), data[: width * height])
    if name in DDS_DXGI:
        w4, h4 = (width + 3) // 4 * 4, (height + 3) // 4 * 4
        img = Image.open(io.BytesIO(_dds(w4, h4, DDS_DXGI[name], data)))
        img.load()
        return img.crop((0, 0, width, height))
    raise ValueError(f"no preview decoder for {name}")
