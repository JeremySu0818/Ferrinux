#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.20d corpus generator — the LCG family (R1/R2) of scenarios.txt.

The recurrence + seed + draw rules MIRROR the Rust AT6 suite EXACTLY
(rust/lib/rbtree/tests/rbtree_tests.rs `Lcg`: s = s*1664525 + 1013904223
mod 2^32, seed 0xA1D7_0001; R1 = the AT6c insert phase — 20 distinct
keys in [1, 10000), draw-and-skip duplicates; R2 = the FULL AT6c
sequence — the same insert stream then the erase loop
`pick = next % live.len()` over the insertion-ordered live list). The
corpus is PRE-GENERATED here and committed (both sides consume the
file; no runtime LCG). Sizes: size = key (va_start = key,
va_end = key + size — the harness payload convention).

Usage: python3 gen_corpus.py [--append scenarios.txt]
Without --append, prints the R-family section to stdout.
"""

import argparse

M32 = 1 << 32
SEED = 0xA1D7_0001


class Lcg:
    def __init__(self, seed):
        self.s = seed

    def next(self):
        self.s = (self.s * 1664525 + 1013904223) % M32
        return self.s


def insert_stream(lcg, count):
    keys = []
    while len(keys) < count:
        k = lcg.next() % 10000
        if k not in keys:
            keys.append(k)
    return keys


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--append", help="append the R-family to this file")
    args = ap.parse_args()

    out = []
    # R1 — the AT6c insert phase (D after every insert).
    lcg = Lcg(SEED)
    keys = insert_stream(lcg, 20)
    out.append("S r1-lcg-inserts-20 lcg")
    for k in keys:
        out.append(f"I {k} {k}")
        out.append("D")

    # R2 — the FULL AT6c sequence (the same stream; erases after the
    # inserts; D after every op).
    lcg = Lcg(SEED)
    keys = insert_stream(lcg, 20)
    live = list(keys)
    out.append("S r2-lcg-interleaved-20 lcg")
    for k in keys:
        out.append(f"I {k} {k}")
        out.append("D")
    i = 0
    while i < len(live):
        pick = lcg.next() % len(live)
        k = live.pop(pick)
        out.append(f"E {k}")
        out.append("D")
        i += 1

    text = "\n".join(out) + "\n"
    if args.append:
        with open(args.append, "a", encoding="utf-8") as f:
            f.write("\n" + text)
        print(f"appended {len(out)} lines to {args.append}")
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
