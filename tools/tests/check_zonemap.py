#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.9/M-B.10 content-parity checker: zone cluster + last_pfn + NUMA
fallback + zonelist window.

Compares the M-B.9/M-B.10 emission (opt-in via ferrinux.meminfo; design
notes docs/design/x86-memory-slice.md §3.8/§3.9) between a golden capture
(baseline C kernel) and a replacement capture (Ferrinux Rust payload).

Pattern groups (baseline emission order; all deterministic — no
image-specific figures involved, unlike the Memory: section figures
(§3.4), so the comparison is BYTE-EXACT after timestamp stripping):

  [1] last_pfn lines: "last_pfn = 0x... max_arch_pfn = 0x..." — ALL
      occurrences in order. Count = 1 for max_pfn <= 1<<20, 2 above
      (the e820__end_of_low_ram_pfn second call, setup.c:1070; the
      e820__end_ram_pfn print fires per call, e820.c:891-892).
  [2] NUMA fallback (dummy_numa_init, arch/x86/mm/numa.c:212-223):
      "No NUMA configuration found" + "Faking a node at [mem A-B]".
  [3] Zone cluster block: the CONTIGUOUS run from "Zone ranges:"
      (mm_init.c:1793) through the zone-name lines, "Movable zone start
      for each node", "Early memory node ranges" + node lines, "Initmem
      setup node ..." and the "On node N, zone Z: K pages in unavailable
      ranges" lines (:834-835). The run stops at the first line outside
      the known zone-cluster shapes (golden: "setup_percpu:").
  [4] Zonelist window (M-B.10, design §3.9 — the four mm_core_init
      prints): "Fallback order for Node N: ..." (page_alloc.c:6020-6023;
      the TRAILING SPACE is part of the line — pr_cont("%d ")), "Built N
      zonelists, mobility grouping on|off.  Total pages: N" (:6201-6203;
      TWO spaces after the period), "Policy zone: Z" (:6205-6206), "mem
      auto-init: stack:..., heap alloc:..., heap free:..." (report_meminit
      mm_init.c:2543-2546). Scattered lines (other subsystems interleave
      in the golden) — extracted individually, compared as an ordered
      sequence.

Timestamps are per-run and excluded (the slice has no timekeeping; every
payload record is 0.000000). Trailing CRs are stripped (baseline
protocol lines are CRLF-terminated).

Usage:
  check_zonemap.py --golden GOLDEN.log --replacement REPL.log [--report R]
Exit: 0 = all checks pass, 1 = any check fails, 2 = usage error.
"""

import argparse
import re
import sys

# Baseline formats (cites: design §3.8 emission-sites list; frozen tree
# d88db0afb).
LAST_PFN_RE = re.compile(rb"last_pfn = (0x[0-9a-f]+) max_arch_pfn = (0x[0-9a-f]+)$")
FAKING_RE = re.compile(rb"Faking a node at \[mem (0x[0-9a-f]+)-(0x[0-9a-f]+)\]$")
# Zone-cluster line shapes (contiguous-block membership):
ZONE_LINE_RES = [
    re.compile(rb"Zone ranges:$"),
    re.compile(rb"^  (DMA|DMA32|Normal|Movable)\s+(empty|\[mem 0x[0-9a-f]+-0x[0-9a-f]+\])$"),
    re.compile(rb"Movable zone start for each node$"),
    re.compile(rb"Early memory node ranges$"),
    re.compile(rb"^  node +\d+: \[mem 0x[0-9a-f]+-0x[0-9a-f]+\]$"),
    re.compile(rb"Initmem setup node \d+ \[mem 0x[0-9a-f]+-0x[0-9a-f]+\]$"),
    re.compile(rb"Initmem setup node \d+ as memoryless$"),
    re.compile(rb"On node \d+, zone \S+: \d+ pages in unavailable ranges$"),
]
# Exactly the time prefix + its ONE separator space — a trailing \s* would
# eat the message's own leading spaces (the zone lines carry "  " indentation).
TS_PREFIX_RE = re.compile(rb"^\[\s*\d+\.\d+\] ")
# Zonelist window shapes (M-B.10, design §3.9). The Fallback line's
# TRAILING SPACE is real (pr_cont("%d ") then pr_cont("\n") — byte-verified
# golden "0 ^M$" ×4); "Built" carries TWO spaces after the period (format
# string :6201).
ZONELIST_RES = [
    re.compile(rb"^Fallback order for Node \d+:(?: \d+)* $"),
    re.compile(
        rb"^Built \d+ zonelists, mobility grouping (on|off)\."
        rb"  Total pages: \d+$"
    ),
    re.compile(rb"^Policy zone: (DMA|DMA32|Normal|Movable)$"),
    re.compile(
        rb"^mem auto-init: stack:\S+, heap alloc:(on|off),"
        rb" heap free:(on|off)$"
    ),
]


def is_zonelist_line(body):
    return any(r.match(body) for r in ZONELIST_RES)


def strip_ts(line):
    return TS_PREFIX_RE.sub(b"", line, count=1)


def is_zone_line(body):
    return any(r.match(body) for r in ZONE_LINE_RES)


def extract_groups(data):
    """Return (last_pfn_bodies, numa_bodies, zone_block_bodies,
    zonelist_bodies)."""
    last_pfn = []
    numa = []
    zone_block = []
    zonelist = []
    in_zone = False
    for raw in data.split(b"\n"):
        line = raw.rstrip(b"\r")
        body = strip_ts(line)
        if not body:
            continue
        m = LAST_PFN_RE.search(body)
        if m:
            last_pfn.append(body)
            continue
        if body == b"No NUMA configuration found":
            numa.append(body)
            continue
        if FAKING_RE.search(body):
            numa.append(body)
            continue
        if is_zonelist_line(body):
            zonelist.append(body)
            continue
        if not in_zone and body == b"Zone ranges:":
            in_zone = True
            zone_block.append(body)
            continue
        if in_zone:
            if is_zone_line(body):
                zone_block.append(body)
            else:
                in_zone = False  # contiguous run ended
    return last_pfn, numa, zone_block, zonelist


def compare(name, golden_items, repl_items, fails, out):
    if golden_items == repl_items:
        print(f"  PASS {name}: {len(golden_items)} line(s) byte-exact "
              f"(format, spacing, order)", file=out)
        return True
    fails.append(name)
    print(f"  FAIL {name}:", file=out)
    n = max(len(golden_items), len(repl_items))
    for i in range(n):
        g = golden_items[i] if i < len(golden_items) else b"<missing>"
        r = repl_items[i] if i < len(repl_items) else b"<missing>"
        mark = "==" if g == r else "!="
        print(f"    [{i}] {mark} golden={g!r}", file=out)
        if g != r:
            print(f"         repl  ={r!r}", file=out)
    return False


def main():
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--golden", required=True, type=lambda p: open(p, "rb"))
    ap.add_argument("--replacement", required=True, type=lambda p: open(p, "rb"))
    ap.add_argument("--report", type=argparse.FileType("w"), default=sys.stdout)
    args = ap.parse_args()

    out = sys.stdout
    if args.report is not None and args.report is not sys.stdout:
        out = args.report

    golden_data = args.golden.read()
    repl_data = args.replacement.read()
    args.golden.close()
    args.replacement.close()

    g_lp, g_numa, g_zone, g_zl = extract_groups(golden_data)
    r_lp, r_numa, r_zone, r_zl = extract_groups(repl_data)

    fails = []
    print(f"golden={args.golden.name}", file=out)
    print(f"replacement={args.replacement.name}", file=out)

    # Sanity: the replacement MUST carry the emission (the flag was set);
    # an empty extraction means the flag/payload never fired.
    if not r_lp or not r_numa or not r_zone or not r_zl:
        fails.append("emission-absent")
        print(f"  FAIL replacement emission absent: last_pfn={len(r_lp)} "
              f"numa={len(r_numa)} zone={len(r_zone)} zonelist={len(r_zl)}",
              file=out)

    print("[1] last_pfn lines (e820.c:891-892, per call):", file=out)
    compare("last_pfn sequence", g_lp, r_lp, fails, out)

    print("[2] NUMA fallback prints (numa.c:214-217):", file=out)
    compare("NUMA fallback sequence", g_numa, r_numa, fails, out)

    print("[3] zone cluster block (mm_init.c:1793-1822 + :834-835 + :1671-1673):",
          file=out)
    compare("zone cluster block", g_zone, r_zone, fails, out)

    print("[4] zonelist window (page_alloc.c:6020-6023 + :6201-6206 + "
          "mm_init.c:2543-2546):", file=out)
    compare("zonelist window sequence", g_zl, r_zl, fails, out)

    if fails:
        print(f"VERDICT DIFF-FAIL ({', '.join(fails)})", file=out)
        rc = 1
    else:
        print("VERDICT DIFF-PASS", file=out)
        rc = 0
    out.flush()
    return rc


if __name__ == "__main__":
    sys.exit(main())
