#!/usr/bin/env python3
"""Convert hand-marked camera frame numbers into latency statistics.
usage: frames_to_ms.py samples.csv --fps 240      (csv rows: t0_frame,t1_frame; '#' lines ignored)
"""
import argparse
import statistics


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("csv")
    ap.add_argument("--fps", type=float, required=True)
    a = ap.parse_args()
    ms = []
    for line in open(a.csv):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        t0, t1 = (int(x) for x in line.split(",")[:2])
        ms.append((t1 - t0) * 1000.0 / a.fps)
    if not ms:
        raise SystemExit("no samples")
    ms.sort()
    p90 = ms[min(len(ms) - 1, int(round((len(ms) - 1) * 0.9)))]
    print(f"n={len(ms)} median={statistics.median(ms):.1f} ms  p90={p90:.1f}  min={ms[0]:.1f}  max={ms[-1]:.1f}  (resolution +-{1000.0 / a.fps:.1f} ms)")


if __name__ == "__main__":
    main()
