#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.20e corpus generator — the LCG family (r1/r2) of scenarios.txt.

The recurrence + seed MIRROR the rbtree-aug gen_corpus EXACTLY (the
AT6c Lcg: s = s*1664525 + 1013904223 mod 2^32, seed 0xA1D7_0001).

Family shape (recorded in scenarios.txt): A + I pairs ONLY — the
predictable bump ids (the free stack is never popped: no M ops — the
merge/unlink dynamics are the hand family's derivations; a merge would
free ids and make the A id unpredictable to the generator). Starts:
the sparse grid (1000 + draw%40 * 512); sizes 256 + draw%4 * 256 —
overlaps are possible and VALID (the overlap WARN path — the W line
captures the counter; the tree skips the insert). D after every op.

Usage: python3 gen_corpus.py [--append scenarios.txt]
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


def family(name, count):
    lcg = Lcg(SEED)
    out = [f"S {name} lcg"]
    for i in range(count):
        start = 1000 + (lcg.next() % 40) * 512
        size = 256 + (lcg.next() % 4) * 256
        out.append(f"A {start} {start + size}")
        out.append(f"I {i}")  # the bump id (no frees in this family)
        out.append("D")
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--append", help="append the LCG family to this file")
    args = ap.parse_args()

    out = family("r1-lcg-inserts-16", 16) + family("r2-lcg-inserts-24", 24)
    text = "\n".join(out) + "\n"
    if args.append:
        with open(args.append, "a", encoding="utf-8") as f:
            f.write("\n" + text)
        print(f"appended {len(out)} lines to {args.append}")
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
