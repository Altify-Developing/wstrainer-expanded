# worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
"""Builds the menu header's mip chain from assets/banner.png into core/src/banner.bin.

  python tools/banner.py            (from worldsmith/; Windows: compresses with cabinet.dll)

The banner (art by Cavs, see assets/CREDITS.md) is cut into levels: full width, then each
~0.75x of the one before, down to the last one at least as wide as the narrowest menu (308 px, the
menu's 440 px at scale 0.7). Every level is an area-average of the full image in linear light,
so it stays sharp at any size. Pixels are premultiplied BGRA (the banner is opaque: A = 255).

banner.bin = LZMS (Windows Compression API, `Decompress` in the core) of:
  u16 count, count x (u16 w, u16 h), then each level's w*h*4 bytes, largest first.
"""
import ctypes
import struct
import sys
import zlib
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / 'assets' / 'banner.png'
OUT = ROOT / 'core' / 'src' / 'banner.bin'
MIN_W = 308

def read_png(path):
    """8-bit RGB / RGBA, non-interlaced PNG -> (h, w, 4) uint8."""
    d = path.read_bytes()
    i, idat = 8, b''
    while i < len(d):
        n, t = struct.unpack('>I4s', d[i:i + 8])
        c = d[i + 8:i + 8 + n]
        if t == b'IHDR':
            w, h, depth, ctype, _, _, inter = struct.unpack('>IIBBBBB', c)
            assert depth == 8 and ctype in (2, 6) and inter == 0, 'need 8-bit RGB(A), no interlace'
        elif t == b'IDAT':
            idat += c
        i += 12 + n
    bpp = 3 if ctype == 2 else 4
    raw, stride = zlib.decompress(idat), w * bpp
    out = np.zeros((h, stride), np.int32)
    prev = np.zeros(stride, np.int32)
    for y in range(h):
        f = raw[y * (stride + 1)]
        r = np.frombuffer(raw, np.uint8, stride, y * (stride + 1) + 1).astype(np.int32)
        if f == 0:
            c = r
        elif f == 2:
            c = (r + prev) & 255
        else:
            c = r.copy()
            for x in range(stride):
                a = c[x - bpp] if x >= bpp else 0
                b, cc = prev[x], (prev[x - bpp] if x >= bpp else 0)
                if f == 1:
                    p = a
                elif f == 3:
                    p = (a + b) // 2
                else:
                    pa, pb, pc = abs(b - cc), abs(a - cc), abs(a + b - 2 * cc)
                    p = a if pa <= pb and pa <= pc else (b if pb <= pc else cc)
                c[x] = (r[x] + p) & 255
        out[y], prev = c, c
    img = out.astype(np.uint8).reshape(h, w, bpp)
    if bpp == 3:
        img = np.concatenate([img, np.full((h, w, 1), 255, np.uint8)], 2)
    return img

def area_matrix(n_in, n_out):
    """(n_out, n_in) weights: each output pixel averages the input span it covers."""
    m = np.zeros((n_out, n_in))
    scale = n_in / n_out
    for o in range(n_out):
        a, b = o * scale, (o + 1) * scale
        for i in range(int(a), min(n_in, int(np.ceil(b)))):
            m[o, i] = min(b, i + 1) - max(a, i)
    return m / m.sum(1, keepdims=True)

def resize(img, w, h):
    lin = (img[..., :3] / 255.0) ** 2.2
    a = img[..., 3:] / 255.0
    pre = np.concatenate([lin * a, a], 2)
    my, mx = area_matrix(img.shape[0], h), area_matrix(img.shape[1], w)
    r = np.einsum('yi,ixc->yxc', my, pre)
    r = np.einsum('xj,yjc->yxc', mx, r)
    a = r[..., 3:]
    rgb = np.where(a > 0, r[..., :3] / np.maximum(a, 1e-9), 0) ** (1 / 2.2) * a
    return np.round(np.concatenate([rgb, a], 2) * 255).clip(0, 255).astype(np.uint8)

def lzms(data):
    c = ctypes.windll.cabinet
    h = ctypes.c_void_p()
    assert c.CreateCompressor(5, None, ctypes.byref(h)), 'CreateCompressor'
    buf = ctypes.create_string_buffer(len(data) + 65536)
    n = ctypes.c_size_t()
    ok = c.Compress(h, data, ctypes.c_size_t(len(data)), buf, ctypes.c_size_t(len(buf)), ctypes.byref(n))
    c.CloseCompressor(h)
    assert ok, 'Compress'
    return buf.raw[:n.value]

def main():
    img = read_png(SRC)
    h0, w0 = img.shape[:2]
    sizes = [(w0, h0)]
    while round(sizes[-1][0] * 0.75) >= MIN_W:
        w = round(sizes[-1][0] * 0.75)
        sizes.append((w, round(w * h0 / w0)))
    head = struct.pack('<H', len(sizes)) + b''.join(struct.pack('<HH', w, h) for w, h in sizes)
    body = b''.join((img if (w, h) == (w0, h0) else resize(img, w, h))[..., [2, 1, 0, 3]].tobytes() for w, h in sizes)
    packed = lzms(head + body)
    OUT.write_bytes(packed)
    print(f'{OUT.name}: levels {sizes}, raw {len(head) + len(body)} B, packed {len(packed)} B')

if __name__ == '__main__':
    sys.exit(main())
