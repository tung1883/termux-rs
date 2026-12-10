#!/usr/bin/env python3
"""Summarise cost-run output: CPU seconds per workload (total and top threads) and memory."""
import os
import re
import sys

TICK = 100.0  # USER_HZ on Android


def threads(path):
    out = {}
    for line in open(path, encoding="utf8", errors="replace"):
        m = re.match(r"(\d+) \((.*)\) \S (.*)", line.strip())
        if not m:
            continue
        tid, comm, rest = int(m.group(1)), m.group(2), m.group(3).split()
        out[tid] = (comm, int(rest[10]) + int(rest[11]))  # utime + stime (fields 14,15)
    return out


def delta(a, b):
    agg = {}
    for tid, (comm, t) in b.items():
        base = a.get(tid, (comm, 0))[1]
        key = re.sub(r"\d+", "#", comm)
        agg[key] = agg.get(key, 0) + (t - base)
    return agg


def mem(path):
    txt = open(path, encoding="utf8", errors="replace").read()
    def g(label):
        m = re.search(label + r"\s+(\d+)", txt)
        return int(m.group(1)) // 1024 if m else -1
    return {"total_pss": g(r"TOTAL PSS:"), "java_heap": g(r"Java Heap:"), "native_heap": g(r"Native Heap:"), "graphics": g(r"Graphics:")}


def main():
    label, d = sys.argv[1], sys.argv[2]
    t0, t1, t2 = (threads(os.path.join(d, f"threads-{k}.txt")) for k in ("idle0", "afterflood", "aftertyping"))
    print(f"== {label}")
    for name, a, b in (("flood (2 x cat 16 MiB, 55 s window)", t0, t1), ("typing (60 keys over 60 s)", t1, t2)):
        agg = delta(a, b)
        total = sum(agg.values()) / TICK
        top = sorted(agg.items(), key=lambda kv: -kv[1])[:5]
        print(f"  CPU {name}: {total:6.2f} s total; top threads: " + ", ".join(f"{k}={v / TICK:.2f}s" for k, v in top if v > 0))
    for k in ("idle0", "afterflood", "aftertyping"):
        m = mem(os.path.join(d, f"meminfo-{k}.txt"))
        print(f"  memory {k:12s}: PSS total {m['total_pss']:4d} MB (java {m['java_heap']} MB, native {m['native_heap']} MB, graphics {m['graphics']} MB)")


if __name__ == "__main__":
    main()
