#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Differential boot-log comparison: golden (baseline) vs replacement.

Compares baseline-observable early-boot facts between a golden capture
(baseline C kernel; tests/golden/reference-defconfig-boot.log) and a
replacement capture (Ferrinux Rust payload), per the equivalence contract
in tests/README.md and the milestone scopes in
docs/design/x86-boot-slice.md.

Comparisons
  1. Conditions equivalence (from the .meta files): qemu version, machine,
     cpu, mem, smp, initramfs, kernel append line. A differential run is
     only meaningful under equivalent conditions; any mismatch fails the
     comparison (it invalidates the diff, it is not a kernel mismatch).
  2. Command-line echo. Dual source: legacy raw form
     "<prefix>: cmdline=<s>" (M-B.1/M-B.2 captures) or baseline protocol
     form "Command line: <s>" (M-B.3+; baseline setup.c:909).
  3. E820 entry counts. Dual source: legacy raw "<prefix>: e820
     entries=N" + "<prefix>: e820[N] ..." lines, or baseline protocol
     "BIOS-e820: [mem ...]" lines (count = number of mem lines).
  4. Per-entry comparison (start, end-inclusive, type) with baseline
     type-name normalization (e820.c e820_print_type :190-203; enum
     values arch/x86/include/asm/e820/types.h:10-38).
  5. Gap sequences derived identically on both sides with baseline
     e820__print_table semantics (range_end_prev starts at 0; a gap
     [range_end_prev .. start-1] is emitted when start > range_end_prev;
     range_end_prev = addr + size after each entry).
  6. LINE PROTOCOL (M-B.3+, byte-exact when the replacement emits the
     baseline protocol): the replacement's protocol lines (time-prefixed
     "[ %5lu.%06lu] " records, CRLF-terminated) are compared against the
     golden's contiguous protocol subset (banner -> Command line -> RAM
     map header -> BIOS-e820 table):
       - banner: version identity ("Linux version 7.3.9") exact; build
         metadata fields (by@host, compiler, version string) pattern-
         checked, NOT byte-compared (per-build metadata; recorded
         identity/metadata policy in the design doc).
       - Command line / RAM map header / every BIOS-e820 line: byte-exact
         (format, spacing, type names, order).
       - CRLF termination on every protocol line; the exact
         "[    0.000000] " prefix required on the golden-subset
         records on BOTH sides (the pre-`__use_tsc` sched-clock
         window, F.6d contract — later replacement records carry
         real measured timestamps, gated by check_rcu_window [18]).
     Skipped (with note) for legacy raw-format captures.

Verdict: DIFF-PASS (every check passes) / DIFF-FAIL (any mismatch).
Exit code 0/1. Logs are never modified; the report goes to stdout and
optionally --report PATH.

Usage:
  compare_boot.py --golden LOG --replacement LOG [--prefix FERRINUX-MB2]
                  [--golden-meta META] [--replacement-meta META]
                  [--report PATH] [--self-test]

Meta defaults to <LOG-without-.log-suffix>.meta (curated golden
convention; for raw harness logs named "<x>.log", pass --*-meta
explicitly since the harness writes "<x>.log.meta").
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
# golden log parsing (text mode; CRLF handled by universal newlines here —
# the byte-exact protocol check reads the raw bytes separately)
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
# replacement log parsing (dual mode: legacy raw entries OR baseline
# protocol lines)
# --------------------------------------------------------------------------
def replacement_patterns(prefix: str):
    entry = re.compile(
        rf"{re.escape(prefix)}: e820\[(\d+)\] base=(0x[0-9a-f]+) size=(0x[0-9a-f]+) type=(\d+) (.+?)\s*$"
    )
    count = re.compile(rf"{re.escape(prefix)}: e820 entries=(\d+)")
    cmdline = re.compile(rf"{re.escape(prefix)}: cmdline=(.*)$")
    return entry, count, cmdline


def parse_replacement(text: str, prefix: str):
    """Return (mode, entries, count_field, cmdline).

    mode: "raw" (legacy M-B.1/M-B.2 captures) or "protocol" (M-B.3+
    baseline-format lines) — raw wins when present.
    entries: list of (start, end_inclusive, type_num, type_name).
    count_field: int or None (protocol mode has no explicit count line).
    cmdline: str or None.
    """
    entry_re, count_re, cmdline_re = replacement_patterns(prefix)
    raw_entries, count_field, raw_cmdline = [], None, None
    proto_entries, proto_cmdline = [], None
    for line in text.splitlines():
        m = entry_re.search(line)
        if m:
            base, size = int(m.group(2), 16), int(m.group(3), 16)
            raw_entries.append((base, base + size - 1, int(m.group(4)), m.group(5)))
            continue
        m = count_re.search(line)
        if m:
            count_field = int(m.group(1))
            continue
        if raw_cmdline is None:
            m = cmdline_re.search(line)
            if m:
                raw_cmdline = m.group(1)
                continue
        # baseline protocol forms (M-B.3+)
        m = GOLDEN_MEM.search(line)
        if m:
            s, e, name = int(m.group(1), 16), int(m.group(2), 16), m.group(3)
            proto_entries.append((s, e, type_name_to_num(name), name))
            continue
        if proto_cmdline is None:
            m = GOLDEN_CMDLINE.search(line)
            if m:
                proto_cmdline = m.group(1)
    if raw_entries:
        return "raw", raw_entries, count_field, raw_cmdline
    if proto_entries:
        return "protocol", proto_entries, None, proto_cmdline
    return "raw", [], count_field, raw_cmdline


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
# strict line-protocol comparison (M-B.3+; operates on raw bytes so CRLF
# termination is verified)
# --------------------------------------------------------------------------
PROTO_PREFIX = re.compile(rb"^\[\s*\d+\.\d{6}\] ")
PROTO_PREFIX_SEARCH = re.compile(rb"\[\s*\d+\.\d{6}\] ")
BANNER_MARK = b"Linux version "
CMDLINE_MARK = b"Command line: "
HEADER_MARK = b"BIOS-provided physical RAM map:"
MEM_MARK = re.compile(rb"^BIOS-e820: \[mem 0x[0-9a-f]{16}-0x[0-9a-f]{16}\]  .+$")
GAP_MARK = re.compile(rb"^BIOS-e820: \[gap 0x[0-9a-f]{16}-0x[0-9a-f]{16}\]$")
EARLY_TS = re.compile(rb"^\[    0\.000000\] ")


def _classify(body: bytes):
    """Classify a protocol-record body (prefix stripped)."""
    if body.startswith(BANNER_MARK):
        return "banner"
    if body.startswith(CMDLINE_MARK):
        return "cmdline"
    if body.startswith(HEADER_MARK):
        return "header"
    if MEM_MARK.match(body):
        return "mem"
    if GAP_MARK.match(body):
        return "gap"
    return "other"


def _strip_cr(line: bytes) -> bytes:
    return line[:-1] if line.endswith(b"\r") else line


def golden_protocol_subset(gbytes: bytes):
    """Extract the golden's contiguous protocol subset (banner -> Command
    line -> RAM map header -> BIOS-e820 table).

    The banner line may carry firmware text before the time prefix (the
    capture joins "Booting from ROM.."+escapes+first kernel record on one
    line), so the subset start uses a SEARCH for the prefix. Returns
    (records, prefixes, err) where records = list of (kind,
    body_without_cr) and prefixes[i] = record i's '[ts] ' prefix bytes
    (firmware text before the prefix excluded — F.6d's zero-ts gate
    needs it on the golden side too).
    """
    lines = gbytes.split(b"\n")
    start = None
    for i, l in enumerate(lines):
        if BANNER_MARK in l and PROTO_PREFIX_SEARCH.search(l):
            start = i
            break
    if start is None:
        return None, None, "no 'Linux version' protocol line found"
    records = []
    prefixes = []
    first = True
    for l in lines[start:]:
        l = _strip_cr(l)
        if l == b"":
            break
        m = PROTO_PREFIX.match(l)
        if m:
            body = l[m.end():]
            prefixes.append(l[:m.end()])
        elif first:
            # first line: firmware text may precede the time prefix
            pm = PROTO_PREFIX_SEARCH.search(l)
            if pm is None:
                break
            body = l[pm.end():]
            prefixes.append(l[pm.start():pm.end()])
        else:
            break
        first = False
        kind = _classify(body)
        if kind == "other":
            break
        records.append((kind, body))
    return records, prefixes, None


def replacement_protocol_records(rbytes: bytes, early_ts_count: int = 0):
    """All protocol records of the replacement. `early_ts_count` is the
    golden's compared-subset record count: F.6d's contract is that the
    FIRST `early_ts_count` records — the pre-`__use_tsc` window (all
    golden records through the e820 table print exactly 0.000000,
    tsc.c: the sched-clock enable is era-1, after the e820 prints) —
    carry the exact '[    0.000000] ' prefix; LATER records carry real
    sched_clock timestamps (measured values, non-comparable across
    boots — the ts-column gates live in check_rcu_window [18]; only
    the prefix SHAPE and CRLF discipline hold on them here).

    Firmware text may precede the time prefix on the FIRST protocol
    record: neither firmware nor the first kernel record emits a trailing
    newline, so the capture joins them on one line (observed in BOTH the
    golden and the replacement -nographic captures). Later records always
    start at line start (each record is LF-terminated), so the tolerant
    search applies to the first protocol line only."""
    lines = rbytes.split(b"\n")
    records, crlf_err, ts_err = [], 0, 0
    first_proto_seen = False
    for l in lines:
        if l == b"":
            continue
        m = PROTO_PREFIX.match(l)
        if m:
            body_line = l
        elif not first_proto_seen:
            pm = PROTO_PREFIX_SEARCH.search(l)
            if pm is None:
                continue  # firmware text / non-protocol line
            body_line = l[pm.start():]
            m = PROTO_PREFIX.match(body_line)
        else:
            continue  # non-protocol line (marker etc.) after the subset
        first_proto_seen = True
        if not l.endswith(b"\r"):
            crlf_err += 1
        body_line_nocr = _strip_cr(body_line)
        if len(records) < early_ts_count and not EARLY_TS.match(body_line_nocr):
            ts_err += 1
        records.append((_classify(body_line_nocr[m.end():]), body_line_nocr[m.end():]))
    return records, crlf_err, ts_err


def parse_banner(body: bytes):
    """Parse 'Linux version <rel> (<by>@<host>) (<compiler>) <version>'.
    The compiler field may contain parentheses; the version separator is
    the LAST ') #1 ' occurrence."""
    m = re.match(rb"^Linux version ([0-9][0-9.]*) \(([^()]*)\) \(", body)
    if not m:
        return None
    rest = body[m.end():]
    idx = rest.rfind(b") #1 ")
    if idx < 0:
        return None
    compiler = rest[:idx]
    version = rest[idx + 2:]
    return {
        "release": m.group(1),
        "byhost": m.group(2),
        "compiler": compiler,
        "version": version,
    }


def check_line_protocol(gbytes, rbytes, report, mode=None) -> bool:
    ok = True
    report.append("[6] line protocol (byte-exact subset; M-B.3+):")
    g_records, g_prefixes, g_err = golden_protocol_subset(gbytes)
    if g_err:
        report.append(f"  FAIL golden protocol subset: {g_err}")
        return False
    r_records, r_crlf, r_ts = replacement_protocol_records(
        rbytes, early_ts_count=len(g_records))
    if not r_records:
        if mode == "protocol":
            # Masking-class guard: text-mode parsing found protocol
            # content (search-based, mid-line) but NO line-start protocol
            # records — the line terminators are wrong (e.g., records
            # ending CR-without-LF collapse the whole block onto one
            # line). This is a protocol failure, not a legacy capture.
            report.append("  FAIL replacement: protocol-mode content present but no"
                          " line-start protocol records — line terminator mismatch"
                          " (records must be LF/CRLF-terminated)")
            return False
        report.append("  SKIP replacement emits no baseline-protocol lines"
                      " (legacy raw capture; checks [2]-[5] cover it)")
        return True

    # kinds present
    g_kinds = [k for (k, _) in g_records]
    r_kinds = [k for (k, _) in r_records]
    for name, kinds in (("golden", g_kinds), ("replacement", r_kinds)):
        if not kinds:
            report.append(f"  FAIL {name}: empty protocol subset")
            return False

    # replacement protocol lines: CRLF + the pre-enable zero-ts
    # discipline (F.6d migration: the exact '[    0.000000] ' prefix
    # is required on the golden-subset records — the pre-`__use_tsc`
    # window — on BOTH sides; later replacement records carry real
    # sched_clock timestamps, gated by check_rcu_window [18]).
    if r_crlf:
        report.append(f"  FAIL replacement: {r_crlf} protocol line(s) not CRLF-terminated")
        ok = False
    else:
        report.append("  PASS replacement: all protocol lines CRLF-terminated")
    g_ts = [i for i, pfx in enumerate(g_prefixes)
            if not pfx.startswith(b"[    0.000000] ")]
    if g_ts:
        report.append(f"  FAIL golden: {len(g_ts)} subset record(s) without the"
                      f" '[    0.000000] ' prefix (at {g_ts}) — the"
                      " compared window is pre-sched-clock-enable by construction")
        ok = False
    if r_ts:
        report.append(f"  FAIL replacement: {r_ts} subset-range protocol line(s) without"
                      " the '[    0.000000] ' early-ts prefix (pre-enable window)")
        ok = False
    else:
        report.append(f"  PASS zero-ts contract: golden subset + the first"
                      f" {len(g_records)} replacement protocol lines all carry"
                      " '[    0.000000] ' (later lines are the F.6d measured-ts"
                      " class — check_rcu_window [18])")

    # banner: version identity exact, metadata pattern-checked
    g_banner = [b for (k, b) in g_records if k == "banner"]
    r_banner = [b for (k, b) in r_records if k == "banner"]
    if len(g_banner) != 1 or len(r_banner) != 1:
        report.append(f"  FAIL banner count: golden={len(g_banner)} replacement={len(r_banner)}")
        ok = False
    else:
        gb, rb_ = parse_banner(g_banner[0]), parse_banner(r_banner[0])
        if gb is None or rb_ is None:
            report.append("  FAIL banner: unparseable (golden or replacement)")
            ok = False
        else:
            probs = []
            if gb["release"] != rb_["release"]:
                probs.append(f"version identity: golden={gb['release']!r} repl={rb_['release']!r}")
            if not rb_["byhost"] or b"@" not in rb_["byhost"]:
                probs.append(f"metadata by@host empty/malformed: {rb_['byhost']!r}")
            if not rb_["compiler"]:
                probs.append("metadata compiler empty")
            if not rb_["version"].startswith(b"#1 "):
                probs.append(f"version string lacks '#1 ' prefix: {rb_['version']!r}")
            if probs:
                report.append("  FAIL banner: " + "; ".join(probs))
                ok = False
            else:
                report.append(f"  PASS banner: version identity {rb_['release'].decode()} exact;"
                              f" metadata pattern-checked (by@host/compiler/version-string are"
                              f" per-build fields, normalized by policy)")

    # cmdline / header / e820 lines: byte-exact, same order, same counts
    for kind, label in (("cmdline", "Command line"), ("header", "RAM map header")):
        g_list = [b for (k, b) in g_records if k == kind]
        r_list = [b for (k, b) in r_records if k == kind]
        if len(g_list) != 1 or len(r_list) != 1:
            report.append(f"  FAIL {label} count: golden={len(g_list)} replacement={len(r_list)}")
            ok = False
        elif g_list[0] != r_list[0]:
            report.append(f"  FAIL {label}: golden={g_list[0]!r} replacement={r_list[0]!r}")
            ok = False
        else:
            report.append(f"  PASS {label} line: byte-exact")

    g_e820 = [b for (k, b) in g_records if k in ("mem", "gap")]
    r_e820 = [b for (k, b) in r_records if k in ("mem", "gap")]
    if len(g_e820) != len(r_e820):
        report.append(f"  FAIL e820 protocol lines: golden={len(g_e820)}"
                      f" replacement={len(r_e820)}")
        ok = False
    else:
        mism = sum(1 for a, b in zip(g_e820, r_e820) if a != b)
        if mism:
            for a, b in zip(g_e820, r_e820):
                if a != b:
                    report.append(f"    golden     : {a!r}")
                    report.append(f"    replacement: {b!r}")
            report.append(f"  FAIL e820 protocol lines: {mism} byte mismatch(es)")
            ok = False
        else:
            report.append(f"  PASS e820 protocol lines: all {len(r_e820)} byte-exact"
                          " (format, spacing, type names, order)")

    # order sanity: kinds sequence of the SUBSET (banner, cmdline, header,
    # mem/gap*) must match between sides (implied by element-wise compare
    # above, stated for the record). F.17b correction: the subset ENDS
    # with the e820 block (the documented contiguous window "banner ->
    # Command line -> RAM map header -> BIOS-e820 table"), so BOTH sides'
    # kind sequences are taken up to each side's last mem/gap record.
    # The pre-F.17b code compared ALL records, which silently demanded
    # the replacement emit NOTHING after the e820 table — an artifact of
    # the era when the mid-boot model was flag-gated; full-log content
    # parity is owned by the window checkers + the flag boots (see
    # docs/design/f17b-degate-mb5c.md). The uniqueness/count checks above
    # remain GLOBAL over the whole log (exactly-one cmdline/header,
    # e820 line sets), so the de-gated tail cannot smuggle protocol
    # re-emissions.
    def subset_seq(kinds):
        last = -1
        for i, k in enumerate(kinds):
            if k in ("mem", "gap"):
                last = i
        return [k for k in kinds[: last + 1] if k != "banner"]

    g_seq = subset_seq(g_kinds)
    r_seq = subset_seq(r_kinds)
    if g_seq != r_seq:
        report.append(f"  FAIL record order: golden={g_seq} replacement={r_seq}")
        ok = False
    else:
        report.append("  PASS record order: banner -> Command line -> RAM map header"
                      " -> BIOS-e820 table on both sides")
    return ok


# --------------------------------------------------------------------------
# comparison
# --------------------------------------------------------------------------
def compare(golden_text, repl_text, prefix, golden_meta=None, repl_meta=None,
            golden_bytes=None, repl_bytes=None):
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
    mode, r_entries, r_count, r_cmdline = parse_replacement(repl_text, prefix)
    report.append(f"[mode] replacement capture format: {mode}"
                  f" ({'legacy raw entries' if mode == 'raw' else 'baseline protocol lines'})")

    # 2. command line echo
    report.append("[2] command-line echo:")
    if g_cmdline is None:
        report.append("  FAIL golden: no 'Command line:' line found")
        ok = False
    elif r_cmdline is None:
        report.append("  FAIL replacement: no cmdline line found (raw or protocol form)")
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
    if mode == "raw":
        if r_count is None:
            report.append("  FAIL replacement: no 'e820 entries=' line found")
            ok = False
        elif r_count != len(r_entries):
            report.append(
                f"  FAIL replacement: entries field={r_count} but {len(r_entries)} e820[N] lines"
            )
            ok = False
    else:
        report.append("  note: protocol mode has no explicit count field;"
                      " count equality is checked against the golden mem-line count")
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
        rbase_end, rend, rtype, rname = r_entries[i]
        gtype = type_name_to_num(gname)
        probs = []
        if gs != rbase_end:
            probs.append(f"start golden=0x{gs:x} repl=0x{rbase_end:x}")
        if ge != rend:
            probs.append(f"end golden=0x{ge:x} repl=0x{rend:x}")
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
    if mismatches == 0 and len(g_entries) == len(r_entries) and g_entries:
        report.append(f"  PASS all {len(g_entries)} entries match (start/end/type)")
    elif mismatches:
        ok = False

    # 5. gap sequences (derived identically on both sides)
    report.append("[5] e820 gap sequences (e820__print_table semantics):")
    r_gaps, r_ooo = derive_gaps(
        [(s, e + 1) for (s, e, _, _) in r_entries]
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

    # 6. strict line protocol (byte-exact; needs raw bytes for CRLF)
    if golden_bytes is not None and repl_bytes is not None:
        if not check_line_protocol(golden_bytes, repl_bytes, report, mode=mode):
            ok = False
    else:
        report.append("[6] line protocol: SKIPPED (raw bytes not supplied)")

    verdict = "DIFF-PASS" if ok else "DIFF-FAIL"
    report.append("")
    report.append(f"VERDICT: {verdict}")
    return ok, report


# --------------------------------------------------------------------------
# self-test: parser + comparison round-trips without a boot
# --------------------------------------------------------------------------
def _synth_protocol_replacement(gbytes: bytes, release=b"7.3.9",
                                byhost=b"ferrinux@testhost",
                                compiler=b"rustc 0.0-test", version=b"#1 test-ts"):
    """Synthesize an M-B.3-format replacement capture from the golden's
    protocol subset (banner metadata replaced; other lines byte-copied)."""
    g_records, _, err = golden_protocol_subset(gbytes)
    assert err is None, err
    out = []
    for kind, body in g_records:
        if kind == "banner":
            body = (b"Linux version " + release + b" (" + byhost + b") ("
                    + compiler + b") " + version)
        out.append(b"[    0.000000] " + body + b"\r\n")
    out.append(b"FERRINUX-MB3: done, requesting orderly shutdown\n")
    return b"".join(out)


def self_test():
    """Round-trip tests using the real golden log (if present): legacy raw
    mode, protocol mode, strict byte-exact checks, and defect injection."""
    golden_path = Path(__file__).resolve().parents[2] / "tests/golden/reference-defconfig-boot.log"
    if not golden_path.exists():
        print(f"self-test: golden log not found at {golden_path}; skipping")
        return 0
    gbytes = golden_path.read_bytes()
    gtext = gbytes.decode("utf-8", errors="replace")
    g_entries, g_gaps, g_cmdline, g_header = parse_golden(gtext)
    assert g_header, "golden: RAM map header not found"
    assert g_cmdline is not None, "golden: 'Command line:' not found"
    assert len(g_entries) >= 5, f"golden: expected several mem entries, got {len(g_entries)}"
    print(f"self-test: golden parsed: {len(g_entries)} mem entries, {len(g_gaps)} gaps, "
          f"cmdline={g_cmdline!r}")

    # ---- legacy raw mode (M-B.1/M-B.2 capture format) ----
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
    assert ok, "self-test: correct raw-mode round-trip must PASS:\n" + "\n".join(report)
    print("self-test: raw-mode round-trip -> DIFF-PASS (as expected)")

    # defect injection 1: truncate a 64-bit size to 32 bits (M-B.1 defect class)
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

    # ---- protocol mode (M-B.3 format) + strict byte-exact checks ----
    rbytes = _synth_protocol_replacement(gbytes)
    ok5, report5 = compare(gtext, rbytes.decode(), "FERRINUX-MB3",
                           golden_bytes=gbytes, repl_bytes=rbytes)
    assert ok5, "self-test: correct protocol-mode round-trip must PASS:\n" + "\n".join(report5)
    print("self-test: protocol-mode round-trip -> DIFF-PASS (as expected;"
          " banner metadata normalized, e820/cmdline byte-exact)")

    # defect injection 4: banner version identity mismatch
    rbytes_bad = _synth_protocol_replacement(gbytes, release=b"7.3.8")
    ok6, _ = compare(gtext, rbytes_bad.decode(), "FERRINUX-MB3",
                     golden_bytes=gbytes, repl_bytes=rbytes_bad)
    assert not ok6, "self-test: banner version mismatch must be caught"
    print("self-test: banner version mismatch -> DIFF-FAIL (caught, as expected)")

    # defect injection 5: LF instead of CRLF on one e820 line
    idx = rbytes.find(b"BIOS-e820: [mem")
    assert idx != -1
    rbytes_lf = rbytes[:idx] + rbytes[idx:].replace(b"\r\n", b"\n", 1)
    ok7, _ = compare(gtext, rbytes_lf.decode(), "FERRINUX-MB3",
                     golden_bytes=gbytes, repl_bytes=rbytes_lf)
    assert not ok7, "self-test: missing CRLF must be caught"
    print("self-test: missing CRLF on one line -> DIFF-FAIL (caught, as expected)")

    # defect injection 6: one e820 protocol line altered (spacing)
    rbytes_sp = rbytes.replace(b"]  System RAM", b"] System RAM", 1)
    assert rbytes_sp != rbytes, "self-test: spacing fixture not applied"
    ok8, _ = compare(gtext, rbytes_sp.decode(), "FERRINUX-MB3",
                     golden_bytes=gbytes, repl_bytes=rbytes_sp)
    assert not ok8, "self-test: altered e820 line must be caught"
    print("self-test: altered e820 spacing -> DIFF-FAIL (caught, as expected)")

    # defect injection 7: CR-only record terminators — the M-B.3 initial
    # ConsoleOut bug class (records ending CR-without-LF collapse the
    # protocol block onto one line). Text-mode search still finds the
    # e820 content (mode=protocol), but no line-start records exist:
    # the masking guard in [6] must FAIL, not SKIP.
    g_records2, _, err2 = golden_protocol_subset(gbytes)
    assert err2 is None
    parts = []
    for kind, body in g_records2:
        if kind == "banner":
            body = b"Linux version 7.3.9 (ferrinux@testhost) (rustc 0.0-test) #1 test-ts"
        parts.append(b"[    0.000000] " + body + b"\r")
    rbytes_cr = (b"Booting from ROM..\x1b[c" + b"".join(parts)
                 + b"FERRINUX-MB3: done\n")
    ok9, report9 = compare(gtext, rbytes_cr.decode(errors="replace"), "FERRINUX-MB3",
                           golden_bytes=gbytes, repl_bytes=rbytes_cr)
    assert not ok9, "self-test: CR-only terminators must be caught:\n" + "\n".join(report9)
    # The CR-only block collapses onto the firmware-joined first line:
    # either the zero-record masking guard fires, or the collapsed body
    # fails the banner/cmdline/header count+content checks. Either way
    # the [6] section must report FAIL.
    assert any(("terminator mismatch" in l) or l.startswith("  FAIL")
               for l in report9), "self-test: expected FAIL diagnostics"
    print("self-test: CR-only terminators (masking class) -> DIFF-FAIL"
          " (caught, as expected)")

    print("self-test: ALL OK")
    return 0


# --------------------------------------------------------------------------
def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--golden", help="golden (baseline) log")
    ap.add_argument("--replacement", help="replacement log")
    ap.add_argument("--prefix", default="FERRINUX-MB2",
                    help="legacy raw-mode line prefix (default FERRINUX-MB2;"
                         " irrelevant for protocol-mode captures)")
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
        golden_bytes=gpath.read_bytes(),
        repl_bytes=rpath.read_bytes(),
    )
    out = "\n".join(report)
    print(out)
    if args.report:
        Path(args.report).parent.mkdir(parents=True, exist_ok=True)
        Path(args.report).write_text(out + "\n")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
