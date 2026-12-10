#!/usr/bin/env python3
"""Key->display latency from probe logcat + SurfaceFlinger --latency dumps (CLOCK_MONOTONIC ns, 90 Hz panel).

usage: sf_latency.py <fork|stock> <logcat.txt> <sf.txt> [<logcat2> <sf2> ...]   (several runs are pooled)
For each probe sample: T_ready = time the app finished producing the frame containing the echo
(fork: before eglSwapBuffers; stock: end of onDraw). The sample's latency is
  actualPresentTime(first compositor frame with frameReadyTime >= T_ready) - key write time.
"""
import os
import re
import statistics
import sys

NEVER = 9223372036854775807


def pct(v, q):
    v = sorted(v)
    return v[min(len(v) - 1, int(round((len(v) - 1) * q)))]


def one_run(kind, logp, sfp):
    text = open(logp, encoding="utf8", errors="replace").read().splitlines()
    samples = []
    for l in text:
        if kind == "fork":
            m = re.search(r"LAT write=(\d+) echo=(\d+) snap=(\d+) swap=(\d+) .*swapstart=(\d+)", l)
            if m:
                w, e, s_, sw, ss = map(int, m.groups())
                samples.append((w, ss))  # ready = just before eglSwapBuffers
        else:
            m = re.search(r"LATS write=(\d+) echo=(\d+) draw=(\d+)", l)
            if m:
                w, e, d = map(int, m.groups())
                samples.append((w, d))
    rows = {}
    for l in open(sfp, encoding="utf8", errors="replace"):
        p = l.split()
        if len(p) == 3 and all(x.lstrip("-").isdigit() for x in p):
            d, a, r = map(int, p)
            if a not in (0, NEVER) and r not in (0, NEVER):
                rows[a] = r
    frames = sorted((r, a) for a, r in rows.items())
    lat, miss = [], 0
    for w, ready in samples:
        cand = [a for r, a in frames if r >= ready and a >= ready]
        if not cand or min(cand) - w > float(os.environ.get('LAT_MAX_MS', '200')) * 1e6:
            miss += 1
            continue
        lat.append((min(cand) - w) / 1e6)
    return lat, len(samples), miss


def main():
    kind = sys.argv[1]
    args = sys.argv[2:]
    allv, total, miss, medians = [], 0, 0, []
    for i in range(0, len(args), 2):
        lat, n, m = one_run(kind, args[i], args[i + 1])
        allv += lat
        total += n
        miss += m
        if lat:
            medians.append(statistics.median(lat))
    print(f"{kind}: runs={len(medians)} samples={total} matched={len(allv)} unmatched={miss}")
    if allv:
        print("per-run medians (ms): " + ", ".join(f"{m:.1f}" for m in medians))
        print(f"POOLED key write -> display present: median={statistics.median(allv):.2f} ms  p90={pct(allv, .9):.2f}  max={max(allv):.2f}  min={min(allv):.2f}")


if __name__ == "__main__":
    main()
