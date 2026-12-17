#!/usr/bin/env python3
"""Differential boot-log comparison: golden (baseline) vs replacement.

Compares baseline-observable early-boot facts between a golden capture
(baseline C kernel; tests/golden/reference-defconfig-boot.log) and a
replacement capture (Ferrinux Rust payload), per the equivalence contract
in tests/README.md and the M-B.2 scope in docs/design/x86-boot-slice.md.

Comparisons
  1. Conditions equivalence (from the .meta files): qemu version, machine,
     cpu, mem, smp, initramfs, kernel append line. A differential run is
     only meaningful under equivalent conditions; any mismatch fails the
     comparison (it invalidates the diff, it is not a kernel mismatch).
  2. Command-line echo: golden "Command line: <s>" (printed by the
     baseline at arch/x86/kernel/setup.c:909 from boot_command_line,
     consumed per head64.c:185-211) vs replacement "<prefix>: cmdline=<s>".
  3. E820 memory map: golden "BIOS-e820: [mem S-E]  <type>" lines plus the
     synthesized "[gap S-E]" lines (arch/x86/kernel/e820.c
     e820__print_table) vs replacement raw entries
     "<prefix>: e820[N] base=B size=S type=T <name>". Gap lines are
     derived identically on both sides with e820__print_table semantics:
     range_end_prev starts at 0; a gap [range_end_prev .. start-1] is
     emitted when start > range_end_prev; range_end_prev = addr + size
     after each entry. Type names are normalized to numbers with the
     baseline naming table (e820.c e820_print_type, :190-203; enum values
     in arch/x86/include/asm/e820/types.h:10-38).
  4. Entry-count consistency: golden mem-line count vs replacement
     "<prefix>: e820 entries=N" field vs number of e820[N] lines.

Verdict: DIFF-PASS (every check passes) / DIFF-FAIL (any mismatch).
Exit code 0/1. Logs are never modified; the report goes to stdout and
optionally --report PATH.

Usage:
  compare_boot.py --golden LOG --replacement LOG [--prefix FERRINUX-MB2]
                  [--golden-meta META] [--replacement-meta META]
                  [--report PATH] [--self-test]

Meta defaults to <LOG>.meta when that file exists.
"""

import argparse
import re
import sys
from pathlib import Path

# --------------------------------------------------------------------------
# baseline e820 type naming (arch/x86/kernel/e820.c e820_print_type :190-203;
# enum values arch/x86/include/asm/e820/types.h:10-38)
# --------------------------------------------------------------------------
TYPE_NAME_TO_NUM = {
    "System RAM": 1,
    "device reserved": 2,
    "ACPI data": 3,
    "ACPI NVS": 4,
    "unusable": 5,
    "soft reserved": 0xEFFFFFFF,
}
TYPE_NUM_TO_NAME = {v: k for k, v in TYPE_NAME_TO_NUM.items()}


def type_name_to_num(name: str):
    """Map a printed e820 type name to its number; None if unrecognized.

    Handles the baseline fall-through forms 'persistent RAM (type N)' and
    'type N' (e820.c e820_print_type)."""
    name = name.strip()
    if name in TYPE_NAME_TO_NUM:
        return TYPE_NAME_TO_NUM[name]
    m = re.fullmatch(r"persistent RAM \(type (\d+)\)", name)
    if m:
        return int(m.group(1))
    m = re.fullmatch(r"type (\d+)", name)
    if m:
        return int(m.group(1))
    return None


# --------------------------------------------------------------------------
# meta parsing (tools/qemu/run_kernel.sh writes "# key: value" / "# k=v" lines)
# --------------------------------------------------------------------------
def parse_meta(path: Path) -> dict:
    conds = {}
    for line in path.read_text().splitlines():
        if not line.startswith("#"):
            continue
        body = line.lstrip("#").strip()
        if "=" in body and ":" not in body.split("=")[0]:
            # space-separated k=v pairs (machine/cpu/mem/smp line)
            for tok in body.split():
                if "=" in tok:
                    k, _, v = tok.partition("=")
                    conds[k] = v
        elif ":" in body:
            k, _, v = body.partition(":")
            conds[k.strip()] = v.strip()
    return conds


# keys whose equality is required for a meaningful differential
COND_KEYS = ("qemu", "machine", "cpu", "mem", "smp", "initramfs", "append")


def check_conditions(golden_meta: dict, repl_meta: dict, report: list) -> bool:
    ok = True
    for k in COND_KEYS:
        g, r = golden_meta.get(k), repl_meta.get(k)
        if g is None or r is None:
            report.append(f"  SKIP conditions[{k}]: missing in meta (golden={g!r} repl={r!r})")
            ok = False  # missing condition data => diff not fully validated
            continue
        # compare the full recorded value (qemu line included verbatim:
        # a different emulator build is a different condition)
        match = g == r
        status = "PASS" if match else "FAIL"
        if not match:
            ok = False
        report.append(f"  {status} conditions[{k}]: golden={g!r} replacement={r!r}")
    return ok


# --------------------------------------------------------------------------
# golden log parsing
# --------------------------------------------------------------------------
GOLDEN_MEM = re.compile(r"BIOS-e820: \[mem (0x[0-9a-f]+)-(0x[0-9a-f]+)\]\s+(.+?)\s*$")
GOLDEN_GAP = re.compile(r"BIOS-e820: \[gap (0x[0-9a-f]+)-(0x[0-9a-f]+)\]\s*$")
GOLDEN_CMDLINE = re.compile(r"\bCommand line: (.*)$")
GOLDEN_MAP_HEADER = "BIOS-provided physical RAM map:"


def parse_golden(text: str):
    """Return (entries, gaps, cmdline, map_header_seen).

    entries: list of (start, end_inclusive, type_name) in print order.
    gaps:    list of (start, end_inclusive) as printed by e820__print_table.
    cmdline: the string from the first 'Command line:' line, or None.
    """
    entries, gaps = [], []
    cmdline = None
    header_seen = GOLDEN_MAP_HEADER in text
    for line in text.splitlines():
        m = GOLDEN_MEM.search(line)
        if m:
            entries.append((int(m.group(1), 16), int(m.group(2), 16), m.group(3)))
            continue
        m = GOLDEN_GAP.search(line)
        if m:
            gaps.append((int(m.group(1), 16), int(m.group(2), 16)))
            continue
        if cmdline is None:
            m = GOLDEN_CMDLINE.search(line)
            if m:
                cmdline = m.group(1)
    return entries, gaps, cmdline, header_seen


# --------------------------------------------------------------------------
# replacement log parsing
# --------------------------------------------------------------------------
def replacement_patterns(prefix: str):
    entry = re.compile(
        rf"{re.escape(prefix)}: e820\[(\d+)\] base=(0x[0-9a-f]+) size=(0x[0-9a-f]+) type=(\d+) (.+?)\s*$"
    )
    count = re.compile(rf"{re.escape(prefix)}: e820 entries=(\d+)")
    cmdline = re.compile(rf"{re.escape(prefix)}: cmdline=(.*)$")
    return entry, count, cmdline


def parse_replacement(text: str, prefix: str):
    """Return (entries, count_field, cmdline).

    entries: list of (index, base, size, type_num, type_name).
    """
    entry_re, count_re, cmdline_re = replacement_patterns(prefix)
    entries, count_field, cmdline = [], None, None
    for line in text.splitlines():
        m = entry_re.search(line)
        if m:
            entries.append(
                (int(m.group(1)), int(m.group(2), 16), int(m.group(3), 16),
                 int(m.group(4)), m.group(5))
            )
            continue
        m = count_re.search(line)
        if m:
            count_field = int(m.group(1))
            continue
        if cmdline is None:
            m = cmdline_re.search(line)
            if m:
                cmdline = m.group(1)
    return entries, count_field, cmdline


# --------------------------------------------------------------------------
# gap derivation (e820.c e820__print_table semantics)
# --------------------------------------------------------------------------
def derive_gaps(entries):
    """entries: list of (start, end_exclusive, ...). Returns (gaps, ooo).

    gaps: [(gap_start, gap_end_inclusive)] following e820__print_table:
    range_end_prev starts at 0; when range_start > range_end_prev a gap
    [range_end_prev .. range_start-1] is printed; range_end_prev becomes
    addr + size after each entry. ooo: True if any entry starts before
    range_end_prev (baseline prints FW_BUG 'out of order E820 entry!').
    """
    gaps = []
    ooo = False
    range_end_prev = 0
    for e in entries:
        start = e[0]
        end_excl = e[1]
        if start > range_end_prev:
            gaps.append((range_end_prev, start - 1))
        if start < range_end_prev:
            ooo = True
        range_end_prev = end_excl
    return gaps, ooo


# --------------------------------------------------------------------------
# comparison
# --------------------------------------------------------------------------
def compare(golden_text, repl_text, prefix, golden_meta=None, repl_meta=None):
    """Run all checks; return (ok, report_lines)."""
    report = []
    ok = True

    # 1. conditions
    if golden_meta is not None and repl_meta is not None:
        report.append("[1] conditions equivalence (run_kernel.sh .meta):")
        if not check_conditions(golden_meta, repl_meta, report):
            ok = False
    else:
        report.append("[1] conditions equivalence: SKIPPED (meta not supplied)")

    g_entries, g_gaps, g_cmdline, g_header = parse_golden(golden_text)
    r_entries, r_count, r_cmdline = parse_replacement(repl_text, prefix)

    # 2. command line echo
    report.append("[2] command-line echo:")
    if g_cmdline is None:
        report.append("  FAIL golden: no 'Command line:' line found")
        ok = False
    elif r_cmdline is None:
        report.append("  FAIL replacement: no 'cmdline=' line found")
        ok = False
    elif g_cmdline == r_cmdline:
        report.append(f"  PASS cmdline: {g_cmdline!r}")
    else:
        report.append(f"  FAIL cmdline: golden={g_cmdline!r} replacement={r_cmdline!r}")
        ok = False

    # 3. e820 entry counts
    report.append("[3] e820 entry counts:")
    if not g_header:
        report.append("  FAIL golden: 'BIOS-provided physical RAM map:' header absent")
        ok = False
    if r_count is None:
        report.append("  FAIL replacement: no 'e820 entries=' line found")
        ok = False
    elif r_count != len(r_entries):
        report.append(
            f"  FAIL replacement: entries field={r_count} but {len(r_entries)} e820[N] lines"
        )
        ok = False
    if len(g_entries) != len(r_entries):
        report.append(
            f"  FAIL counts: golden mem lines={len(g_entries)} replacement entries={len(r_entries)}"
        )
        ok = False
    else:
        report.append(f"  PASS counts: {len(g_entries)} entries on both sides")

    # 4. per-entry comparison (start, end inclusive, type)
    report.append("[4] e820 entries (start, end-inclusive, type):")
    mismatches = 0
    for i in range(min(len(g_entries), len(r_entries))):
        gs, ge, gname = g_entries[i]
        _, rbase, rsize, rtype, rname = r_entries[i]
        rend = rbase + rsize - 1
        gtype = type_name_to_num(gname)
        probs = []
        if gs != rbase:
            probs.append(f"start golden=0x{gs:x} repl=0x{rbase:x}")
        if ge != rend:
            probs.append(f"end golden=0x{ge:x} repl=0x{rend:x} (size=0x{rsize:x})")
        if gtype is None:
            probs.append(f"type golden name unrecognized: {gname!r}")
        elif gtype != rtype:
            probs.append(f"type golden={gname!r}({gtype}) repl={rname!r}({rtype})")
        expected_name = TYPE_NUM_TO_NAME.get(rtype)
        if expected_name is not None and rname != expected_name:
            probs.append(f"repl name {rname!r} != baseline name {expected_name!r} for type {rtype}")
        if probs:
            mismatches += 1
            report.append(f"  FAIL entry[{i}]: " + "; ".join(probs))
    if mismatches == 0 and len(g_entries) == len(r_entries):
        report.append(f"  PASS all {len(g_entries)} entries match (start/end/type)")
    elif mismatches:
        ok = False

    # 5. gap sequences (derived identically on both sides)
    report.append("[5] e820 gap sequences (e820__print_table semantics):")
    r_gaps, r_ooo = derive_gaps(
        [(b, b + s) for (_, b, s, _, _) in r_entries]
    )
    g_gaps_derived, g_ooo = derive_gaps(
        [(s, e + 1) for (s, e, _) in g_entries]
    )
    if g_ooo or r_ooo:
        report.append(
            f"  FAIL out-of-order entries (baseline prints FW_BUG): golden={g_ooo} repl={r_ooo}"
        )
        ok = False
    if g_gaps != g_gaps_derived:
        report.append(
            f"  FAIL golden gaps vs derived-from-golden-entries differ "
            f"(internal golden inconsistency): printed={g_gaps} derived={g_gaps_derived}"
        )
        ok = False
    elif g_gaps != r_gaps:
        report.append(f"  FAIL gaps: golden={g_gaps} replacement={r_gaps}")
        ok = False
    else:
        report.append(f"  PASS gaps: {len(r_gaps)} gap ranges identical")

    verdict = "DIFF-PASS" if ok else "DIFF-FAIL"
    report.append("")
    report.append(f"VERDICT: {verdict}")
    return ok, report


# --------------------------------------------------------------------------
# self-test: parser + comparison round-trip without a boot
# --------------------------------------------------------------------------
def self_test():
    """Round-trip test using the real golden e820 block (if present) plus a
    synthesized replacement log; also verifies that a truncated size (the
    M-B.1 defect class) is caught."""
    golden_path = Path(__file__).resolve().parents[2] / "tests/golden/reference-defconfig-boot.log"
    if not golden_path.exists():
        print(f"self-test: golden log not found at {golden_path}; skipping")
        return 0
    gtext = golden_path.read_text(errors="replace")
    g_entries, g_gaps, g_cmdline, g_header = parse_golden(gtext)
    assert g_header, "golden: RAM map header not found"
    assert g_cmdline is not None, "golden: 'Command line:' not found"
    assert len(g_entries) >= 5, f"golden: expected several mem entries, got {len(g_entries)}"
    print(f"self-test: golden parsed: {len(g_entries)} mem entries, {len(g_gaps)} gaps, "
          f"cmdline={g_cmdline!r}")

    # synthesize a replacement log from the golden entries (correct behavior)
    prefix = "FERRINUX-MB2"
    lines = [f"{prefix}: e820 entries={len(g_entries)}"]
    for i, (s, e, name) in enumerate(g_entries):
        size = e - s + 1
        tnum = type_name_to_num(name)
        assert tnum is not None, f"self-test: unrecognized golden type {name!r}"
        tname = TYPE_NUM_TO_NAME[tnum]
        lines.append(
            f"{prefix}: e820[{i}] base=0x{s:016x} size=0x{size:016x} type={tnum} {tname}"
        )
    lines.append(f"{prefix}: cmdline={g_cmdline}")
    rtext = "\n".join(lines) + "\n"

    ok, report = compare(gtext, rtext, prefix)
    assert ok, "self-test: correct round-trip must PASS:\n" + "\n".join(report)
    print("self-test: correct round-trip -> DIFF-PASS (as expected)")

    # defect injection 1: truncate a 64-bit size to 32 bits (M-B.1 class)
    big = [i for i, (s, e, _) in enumerate(g_entries) if (e - s + 1) > 0xFFFFFFFF]
    if big:
        i = big[0]
        lines2 = lines[:]
        s, e, _ = g_entries[i]
        size = e - s + 1
        tnum = type_name_to_num(g_entries[i][2])
        lines2[i + 1] = (
            f"{prefix}: e820[{i}] base=0x{s:016x} size=0x{(size & 0xFFFFFFFF):016x} "
            f"type={tnum} {TYPE_NUM_TO_NAME[tnum]}"
        )
        ok2, _ = compare(gtext, "\n".join(lines2) + "\n", prefix)
        assert not ok2, "self-test: truncated size must be caught"
        print(f"self-test: truncated size (entry {i}) -> DIFF-FAIL (caught, as expected)")

    # defect injection 2: wrong type name/number
    lines3 = lines[:]
    m = re.search(r"type=(\d+) ", lines3[1])
    lines3[1] = lines3[1].replace(m.group(0), "type=99 ", 1)
    ok3, _ = compare(gtext, "\n".join(lines3) + "\n", prefix)
    assert not ok3, "self-test: wrong type must be caught"
    print("self-test: wrong type -> DIFF-FAIL (caught, as expected)")

    # defect injection 3: cmdline mismatch
    lines4 = lines[:]
    lines4[-1] = f"{prefix}: cmdline=other=1"
    ok4, _ = compare(gtext, "\n".join(lines4) + "\n", prefix)
    assert not ok4, "self-test: cmdline mismatch must be caught"
    print("self-test: cmdline mismatch -> DIFF-FAIL (caught, as expected)")

    print("self-test: ALL OK")
    return 0


# --------------------------------------------------------------------------
def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--golden", help="golden (baseline) log")
    ap.add_argument("--replacement", help="replacement log")
    ap.add_argument("--prefix", default="FERRINUX-MB2",
                    help="replacement log line prefix (default FERRINUX-MB2)")
    ap.add_argument("--golden-meta", default=None)
    ap.add_argument("--replacement-meta", default=None)
    ap.add_argument("--report", default=None, help="also write the report to PATH")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        return self_test()

    if not args.golden or not args.replacement:
        ap.error("--golden and --replacement are required (or use --self-test)")

    gpath, rpath = Path(args.golden), Path(args.replacement)
    # meta convention: <log-without-.log-suffix>.meta (run_kernel.sh writes
    # "<tag>-<stamp>.log" + "<tag>-<stamp>.log.meta"; curated goldens drop
    # the extra .log, e.g. reference-defconfig-boot.log -> .meta)
    gmeta_path = Path(args.golden_meta) if args.golden_meta else gpath.with_suffix(".meta")
    rmeta_path = (Path(args.replacement_meta) if args.replacement_meta
                  else rpath.with_suffix(".meta"))
    golden_meta = parse_meta(gmeta_path) if gmeta_path.exists() else None
    repl_meta = parse_meta(rmeta_path) if rmeta_path.exists() else None
    if golden_meta is None:
        print(f"warning: golden meta not found ({gmeta_path}); conditions unchecked", file=sys.stderr)
    if repl_meta is None:
        print(f"warning: replacement meta not found ({rmeta_path}); conditions unchecked", file=sys.stderr)

    ok, report = compare(
        gpath.read_text(errors="replace"),
        rpath.read_text(errors="replace"),
        args.prefix,
        golden_meta,
        repl_meta,
    )
    out = "\n".join(report)
    print(out)
    if args.report:
        Path(args.report).parent.mkdir(parents=True, exist_ok=True)
        Path(args.report).write_text(out + "\n")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())