#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.5c content-parity checker: RAMDISK: / Memory: lines.

The boot protocol comparator (compare_boot.py) covers the EARLY protocol
block only (banner / Command line / BIOS-e820 table). The M-B.5c emission
(RAMDISK: + Memory: lines, opt-in via ferrinux.meminfo) is content-checked
here under the documented equivalence policy (design note
docs/design/x86-memory-slice.md §3.4/§3.5/§4):

  HARD checks (must pass):
    [1] RAMDISK: line present on both sides; the [mem A-B] content is
        byte-identical (timestamps are per-run and excluded — the slice
        has no timekeeping, every payload record is 0.000000).
    [2] Memory: line format structure identical (same field order, same
        "NK/NK available (...)" shape).
    [3] Memory: TOTAL K figure identical (K(physpages) — the
        source-derived invariant; golden -m 2048 = 2096628K).
    [4] On BOTH sides: total K == physpages derived from that log's own
        printed (sanitized, pre-trim) BIOS-e820 RAM map via the verified
        formula  sum(PFN_DOWN(end+1) - PFN_UP(start)) - page0_trim,
        where page0_trim = 1 iff page 0 is System RAM (trim_bios_range
        flips it to RESERVED; setup.c:753-775). This ties the emission to
        the e820 protocol lines in the SAME capture on both sides.

  REPORTED, NOT REQUIRED (documented model divergences):
    [5] available/reserved section figures: image-specific + reservation
        model — golden and replacement differ by design (§3.4/§3.5).
        CONTRACT MIGRATION 2026-12-19 (F.3d, docs/inventory/08): the
        figures became LIVE COUNTERS (mem_init_print_info:
        available=K(nr_free_pages()) — the buddy-list sum;
        reserved=K(physpages − totalram_pages())), so the exact
        complement identity available+reserved==total (the pre-F.3d
        §3.5 model invariant, hard-required on the replacement side
        until then) no longer holds on EITHER side by C semantics —
        the golden's own delta (e.g. 4452K at m4096 = 1113 pages of
        allocations between memblock_free_all and mem_init) proves
        it. The hard replacement-side checks became the buddy-era
        invariants: all three figures page-quantized (multiples of
        4K) and delta = total − available − reserved = the
        managed-but-busy allocations >= 0 (C: nr_free <= totalram;
        the payload's own boot gate pins the counter identities).
        The historical pre-F.3d evidence (delta==0 runs) stays in
        the archived matrices (docs/evidence/f3*-*/); deltas are now
        REPORTED for both sides.

Usage:
  check_meminfo.py --golden GOLDEN.log --replacement REPL.log [--report R]
Exit: 0 = all hard checks pass, 1 = any hard check fails, 2 = usage error.
"""

import argparse
import re
import sys

# Baseline formats (arch/x86/kernel/setup.c:373-374; mm_init.c:2550-2598).
RAMDISK_RE = re.compile(
    rb"RAMDISK: \[mem (?P<a>0x[0-9a-f]+)-(?P<b>0x[0-9a-f]+)\]")
MEMORY_RE = re.compile(
    rb"Memory: (?P<avail>\d+)K/(?P<total>\d+)K available "
    rb"\((?P<code>\d+)K kernel code, (?P<rwdata>\d+)K rwdata, "
    rb"(?P<rodata>\d+)K rodata, (?P<init>\d+)K init, "
    rb"(?P<bss>\d+)K bss, (?P<res>\d+)K reserved, "
    rb"(?P<cma>\d+)K cma-reserved\)")
# e820 protocol line (e820.c:205-232 rendering; compare_boot.py semantics).
E820_MEM_RE = re.compile(
    rb"BIOS-e820: \[mem (?P<a>0x[0-9a-f]+)-(?P<b>0x[0-9a-f]+)\]\s+(?P<t>\S.*)$")
TS_PREFIX_RE = re.compile(rb"^\[\s*\d+\.\d+\]\s*")


def strip_ts(line):
    return TS_PREFIX_RE.sub(b"", line, count=1)


def find_line(data, regex, what, fails):
    """First line whose SEARCH matches; returns (content_after_ts, m).
    Trailing CR stripped (baseline protocol lines are CRLF-terminated)."""
    for raw in data.split(b"\n"):
        m = regex.search(raw)
        if m:
            return strip_ts(raw.rstrip(b"\r")), m
    fails.append(f"{what}: line not found")
    return None, None


def physpages_from_e820(data, fails):
    """Σ(PFN_DOWN(end+1) - PFN_UP(start)) over System RAM entries of the
    log's own printed map, minus the page-0 trim. Type names per
    e820.c:190-203 (System RAM / Persistent RAM...); only 'System RAM'
    counts as E820_TYPE_RAM for ingestion (e820.c:1332-1347)."""
    total = 0
    ram = 0
    page0_ram = False
    for raw in data.split(b"\n"):
        m = E820_MEM_RE.search(raw)
        if not m:
            continue
        t = m.group("t").strip()
        if t != b"System RAM":
            continue
        a = int(m.group("a"), 16)
        b = int(m.group("b"), 16) + 1  # end is inclusive in the print
        if a == 0 and b > 0:
            page0_ram = True
        ram += (b >> 12) - ((a + 4095) >> 12)
    if page0_ram:
        ram -= 1  # trim_bios_range: page 0 RAM -> RESERVED
    if ram == 0:
        fails.append("e820: no System RAM entries parsed")
    return ram, page0_ram


def check_pair(golden_path, repl_path, fails, notes):
    g = open(golden_path, "rb").read()
    r = open(repl_path, "rb").read()

    # [1] RAMDISK content parity.
    g_rd, g_m = find_line(g, RAMDISK_RE, "golden RAMDISK", fails)
    r_rd, r_m = find_line(r, RAMDISK_RE, "replacement RAMDISK", fails)
    if g_m and r_m:
        if g_rd == r_rd:
            print(f"  PASS [1] RAMDISK content identical: {g_rd.decode()}")
        else:
            fails.append(
                f"[1] RAMDISK content differs:\n"
                f"      golden      = {g_rd!r}\n"
                f"      replacement = {r_rd!r}")

    # [2]+[3] Memory: format structure + total parity.
    g_mem, g_mm = find_line(g, MEMORY_RE, "golden Memory:", fails)
    r_mem, r_mm = find_line(r, MEMORY_RE, "replacement Memory:", fails)
    if g_mm and r_mm:
        # Structure: identical field ORDER is guaranteed by the regex;
        # compare the literal separators by re-emitting both with a
        # canonical template (bytes groups -> str for formatting).
        tmpl = ("Memory: {avail}K/{total}K available ({code}K kernel code, "
                "{rwdata}K rwdata, {rodata}K rodata, {init}K init, "
                "{bss}K bss, {res}K reserved, {cma}K cma-reserved)")
        g_s = {k: v.decode() for k, v in g_mm.groupdict().items()}
        r_s = {k: v.decode() for k, v in r_mm.groupdict().items()}
        if tmpl.format(**g_s) == g_mem.decode() and \
           tmpl.format(**r_s) == r_mem.decode():
            print("  PASS [2] Memory: format structure identical "
                  "(field order + separators)")
        else:
            fails.append("[2] Memory: line does not match the baseline "
                         "format template on one side")
        gt = int(g_mm.group("total"))
        rt = int(r_mm.group("total"))
        if gt == rt:
            print(f"  PASS [3] Memory: total identical: {rt}K "
                  f"(= {rt // 4} pages)")
        else:
            fails.append(f"[3] Memory: total differs: golden {gt}K vs "
                         f"replacement {rt}K")

    # [4] total == e820-derived physpages, BOTH sides, same capture.
    for side, data in (("golden", g), ("replacement", r)):
        before = len(fails)
        pages, p0 = physpages_from_e820(data, fails)
        mm = MEMORY_RE.search(data)
        if len(fails) == before and mm:
            total_k = int(mm.group("total"))
            if total_k == pages * 4:
                print(f"  PASS [4/{side}] total {total_k}K == "
                      f"{pages} pages derived from this log's own e820 "
                      f"map (page0 trim {'applied' if p0 else 'n/a'})")
            else:
                fails.append(
                    f"[4/{side}] total {total_k}K != e820-derived "
                    f"{pages} pages ({pages * 4}K)")

    # [5] F.3d migrated contract (see module docstring): hard
    # buddy-era invariants on the replacement side (page-quantized
    # figures; nr_free <= totalram), deltas REPORTED for both sides.
    for side, mm in (("replacement", r_mm), ("golden", g_mm)):
        if not mm:
            continue
        av, rs, tt = (int(mm.group(k)) for k in ("avail", "res", "total"))
        delta = tt - av - rs
        figs_ok = all(v % 4 == 0 for v in (av, rs, tt))
        detail = (f"delta {delta}K = {delta // 4} pages busy-managed "
                  f"(allocations since the boot free)")
        if side == "golden":
            notes.append(
                f"[5/golden] available+reserved = {av + rs}K vs total "
                f"{tt}K — {detail}; recorded divergence (§3.4/§3.5)")
        elif not figs_ok:
            fails.append(
                f"[5] Memory: figures not page-quantized: {av}/{rs}/{tt}")
        elif delta < 0:
            fails.append(
                f"[5] nr_free {av}K > totalram {tt - rs}K "
                f"(delta {delta}K < 0)")
        else:
            print(f"  PASS [5/replacement] {detail}, nr_free <= totalram, "
                  f"figures page-quantized ({av}K/{rs}K/{tt}K; F.3d "
                  f"live-counter contract)")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--golden", required=True)
    ap.add_argument("--replacement", required=True)
    ap.add_argument("--report")
    args = ap.parse_args()

    fails, notes = [], []
    print(f"[pair] golden      = {args.golden}")
    print(f"[pair] replacement = {args.replacement}")
    check_pair(args.golden, args.replacement, fails, notes)
    for n in notes:
        print(f"  NOTE {n}")
    for f in fails:
        print(f"  FAIL {f}")
    verdict = "DIFF-PASS" if not fails else "DIFF-FAIL"
    print(f"\nVERDICT: {verdict} ({len(fails)} hard-check failure(s); "
          f"checks [1]-[4] both sides)")
    if args.report:
        with open(args.report, "w") as fh:
            fh.write(f"golden={args.golden}\nreplacement={args.replacement}\n")
            for n in notes:
                fh.write(f"NOTE {n}\n")
            for f in fails:
                fh.write(f"FAIL {f}\n")
            fh.write(f"VERDICT {verdict}\n")
    return 0 if not fails else 1


if __name__ == "__main__":
    sys.exit(main())
