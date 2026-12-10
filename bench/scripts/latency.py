#!/usr/bin/env python3
"""Input->frame latency from logcat dumps produced by the latency probe builds.

usage: latency.py fork <logcat.txt>   (Rust 'LAT write= echo= snap= swap=' + Java 'TEX <ns>')
       latency.py stock <logcat.txt>  (Java 'LATS write= echo= draw=')
All timestamps are CLOCK_MONOTONIC ns (System.nanoTime on Android). Output in milliseconds.
"""
import re
import statistics
import sys


def pct(v, q):
    v = sorted(v)
    return v[min(len(v) - 1, int(round((len(v) - 1) * q)))]


def line(name, v):
    if not v:
        return f"{name:28s} (no samples)"
    return f"{name:28s} n={len(v):3d} median={statistics.median(v):6.2f} p90={pct(v, .9):6.2f} max={max(v):6.2f} ms"


def main():
    mode, path = sys.argv[1], sys.argv[2]
    text = open(path, encoding="utf8", errors="replace").read().splitlines()
    if mode == "stock":
        rows = []
        for l in text:
            m = re.search(r"LATS write=(\d+) echo=(\d+) draw=(\d+)", l)
            if m:
                w, e, d = map(int, m.groups())
                rows.append((w, e, d))
        echo = [(e - w) / 1e6 for w, e, d in rows]
        draw = [(d - e) / 1e6 for w, e, d in rows]
        total = [(d - w) / 1e6 for w, e, d in rows]
        print(line("write -> echo parsed", echo))
        print(line("echo -> frame drawn (UI)", draw))
        print(line("TOTAL write -> drawn", total))
    else:
        tex = sorted(int(m.group(1)) for l in text for m in [re.search(r"lat\s*:\s*TEX (\d+)", l)] if m)
        rows = []
        for l in text:
            m = re.search(r"LAT write=(\d+) echo=(\d+) snap=(\d+) swap=(\d+)(?: snapdone=(\d+) built=(\d+) swapstart=(\d+))?", l)
            if m:
                rows.append(tuple(int(x) if x else 0 for x in m.groups()))
        echo, swap, tx, total = [], [], [], []
        snapd, built, gl, swp = [], [], [], []
        for w, e, s, sw, sd, bu, ss in rows:
            if sd:
                snapd.append((sd - s) / 1e6)
                built.append((bu - sd) / 1e6)
                gl.append((ss - bu) / 1e6)
                swp.append((sw - ss) / 1e6)
            t = next((x for x in tex if x >= sw), None) if tex else sw
            echo.append((e - w) / 1e6)
            swap.append((sw - e) / 1e6)
            if t is not None:
                tx.append((t - sw) / 1e6)
                total.append((t - w) / 1e6)
        print(line("write -> echo parsed", echo))
        print(line("echo -> GL swap (render)", swap))
        print(line("  snapshot (lock+copy)", snapd))
        print(line("  instance build", built))
        print(line("  GL calls (upload+draw)", gl))
        print(line("  eglSwapBuffers", swp))
        if tex:
            print(line("swap -> TextureView update", tx))
            print(line("TOTAL write -> UI has frame", total))
        else:
            print(line("TOTAL write -> frame queued", total))


if __name__ == "__main__":
    main()
