#!/usr/bin/env python3
"""Generate terminal graphics test payloads (kitty graphics + sixel) for on-device checks.
Usage: gen_gfx_payloads.py OUTDIR   ->  kitty.bin sixel.bin under.bin"""
import base64, os, struct, sys, zlib

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
ESC = b"\x1b"


def kitty(ctl: str, payload: bytes = b"") -> bytes:
    return ESC + b"_G" + ctl.encode() + (b";" + payload if payload else b"") + ESC + b"\\"


def chunked(ctl: str, raw: bytes, chunk=4096) -> bytes:
    b64 = base64.b64encode(raw)
    parts = [b64[i : i + chunk] for i in range(0, len(b64), chunk)] or [b""]
    res = b""
    for i, p in enumerate(parts):
        last = i == len(parts) - 1
        res += kitty((ctl + "," if i == 0 else "") + f"m={0 if last else 1}", p)
    return res


def png(w, h, px):  # px: RGBA bytes
    def chunk(kind, body):
        c = kind + body
        return struct.pack(">I", len(body)) + c + struct.pack(">I", zlib.crc32(c) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + px[y * w * 4 : (y + 1) * w * 4] for y in range(h))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def gradient(w, h):
    return bytes(v for y in range(h) for x in range(w) for v in (x * 255 // (w - 1), y * 255 // (h - 1), 128, 255))


# 1) kitty: raw RGBA, PNG, and a placement reuse, with text around them
rgba = gradient(96, 64)
k = b"\x1b[2J\x1b[Hkitty graphics: RGBA 96x64 (a=T), then a PNG 48x32 below it\r\n"
k += chunked("a=T,f=32,s=96,v=64,i=1,q=1", rgba)
k += b"\r\n\r\n"  # cursor already moved below the image
small = gradient(48, 32)
k += chunked("a=T,f=100,i=2,q=1", png(48, 32, small))
k += b"\r\nafter images: 'abc' on the line below the PNG\r\n"
# a=t then a=p twice (same data shown twice at different cells, scaled via c/r)
k += chunked("a=t,f=32,s=96,v=64,i=3,q=1", rgba)
k += kitty("a=p,i=3,c=10,r=3,q=1") + b"\r\n" + kitty("a=p,i=3,c=5,r=2,q=1") + b"\r\nend\r\n"
open(os.path.join(out, "kitty.bin"), "wb").write(k)

# 2) sixel: three colour bands, 60x18
def sixel_bars(w=60, bands=3):
    s = ESC + b"Pq\"1;1;%d;%d" % (w, bands * 6)
    s += b"#1;2;100;0;0#2;2;0;100;0#3;2;0;0;100"
    for b in range(bands):
        s += b"#%d" % (b + 1) + b"!%d~" % w + (b"-" if b < bands - 1 else b"")
    return s + ESC + b"\\"


six = b"\x1b[2J\x1b[Hsixel: three bars (red/green/blue)\r\n" + sixel_bars() + b"after sixel: text on the line below\r\n"
open(os.path.join(out, "sixel.bin"), "wb").write(six)

# 3) image under text (z=-1): text must stay readable on top
bg = gradient(120, 40)
u = b"\x1b[2J\x1b[H" + chunked("a=T,f=32,s=120,v=40,i=9,z=-1,C=1,q=1", bg)
u += b"\x1b[1;1H" + b"TEXT OVER IMAGE (z=-1) line 1\r\n" + b"second line over the image\r\n" + b"\x1b[7mINVERSE\x1b[0m cell colours still apply\r\n"
open(os.path.join(out, "under.bin"), "wb").write(u)
print("wrote", [f for f in os.listdir(out)])
