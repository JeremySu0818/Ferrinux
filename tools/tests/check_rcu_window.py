#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.24 window checker: the start_kernel mid-window emission.

The boot-protocol comparator (compare_boot.py) covers the EARLY protocol
block; check_meminfo.py the RAMDISK/Memory: content. The M-B.24 emission
(golden defconfig L104-L115 — "Dynamic Preempt:" through "clocksource:
jiffies:", the sched_init/rcu_init/init_IRQ/srcu_init/time_init announce
stretch; design docs/design/boot-mid-window-slice.md) is content-checked
here.

Equivalence policy (documented; F.6d era: timestamps are REAL
sched_clock measurements on both sides — measured-quantity values,
never byte-compared across boots; the ts-column CONTRACT — zeros
through the era-1 pair, non-zero after, boot-CPU monotonic — is
owned by check [18]):

  [1] Both logs contain the window: the consecutive protocol messages
      AFTER the "SLUB:" line and BEFORE the "Memory:" line. The
      REPLACEMENT window must be exactly the MODELED SEQUENCE (today 44
      lines: the golden L104-L115 twelve-line mid-window PLUS the
      M-B.25 pair L116-L117 — "Console: colour ..."/"printk: console
      [ttyS0] enabled" — PLUS the M-B.29 four-line window L118-L121
      (ACPI Core revision / clocksource hpet / APIC symmetric I/O /
      ..TIMER) PLUS the F.6b pair L127-L128 (clocksource tsc-early
      registration + calibrate_delay lpj_fine "skipped" leg —
      STRUCTURALLY compared, see [2]) PLUS the M-B.30 pair L124-L125
      (Last level iTLB/dTLB
      entries) PLUS the M-B.32 five-line window L126-L130
      (mitigations attack vectors / Spectre V2 Retpolines / Spectre
      V1 / SpectreRSB RSB-filling / x87 FPU FXSAVE) PLUS the M-B.26
      seven-line window L131-L137
      (pid_max / SELinux / Disk quotas / Dquot-cache / Mount-cache /
      Mountpoint-cache / nullfs) PLUS the M-B.31 line L138 (smpboot
      CPU0) PLUS the F.18a line L139 (Performance Events: — the
      init_hw_perf_events era, live MSR probe + live HV bit; design
      f18a-perf-events.md) PLUS the F.18b line L140 (signal: max
      sigframe size — init_sigframe_size over the live FPU/FXSR/
      XSAVE bits; design f18b-sigframe.md) PLUS the M-B.25 SRCU pair
      L141-L142 PLUS the M-B.33
      five-line smpbringup window L143/L144-L146/L150 (Timer
      migration / smp Bringing up / smpboot Booting SMP configuration
      / .... node / smp Brought up) PLUS the F.21b calibrate family
      handled STRUCTURALLY (check [2c], not the byte-exact
      sequence): the calibrate_delay_direct drop lines + the "Total
      of ... BogoMIPS" line — measurement-derived on both sides,
      shape/position/count-pinned;
      the remaining golden lines L122-L123 are
      RECORDED deferrals of later windows — see the design note). The
      golden-side lines of the sequence are LOCATED BY CONTENT ANCHORS
      inside the golden window (first 12 after SLUB; then the unique
      anchor prefixes of each later pair/window line, in order, plus
      the line following the SRCU announce) — the anchors select, the
      comparison stays byte-exact, and the anchor ORDER must be
      strictly increasing (the modeled sequence's order).
  [2] The replacement window must match the assembled golden sequence
      BYTE-IDENTICALLY in order, after stripping only the
      "[    0.000000] " timestamp prefix (TAB bytes inside/leading the
      message bodies are significant and compared). EXCEPT the two
      F.6b host-measured lines (tsc-early registration, delay loop):
      they carry the PIT-calibrated TSC frequency, which is measured
      fresh per boot (ppm-level spread — the golden records
      3686.233 MHz, the same golden host's payload boot measured
      3686.27x); these are shape-checked on BOTH sides plus
      internally cross-checked (BogoMIPS formula, lpj == the detected
      kHz at HZ=1000) — see [17]; the framework formulas' BYTE-exact
      golden-L127 reproduction at the golden host's frequency lives
      in the rust tsc crate's host test
      (tsc_early_registration_matches_golden_l127).
  [3] Cross-side invariants: the window-terminating "Memory:" line and
      window-introducing "SLUB:" line each present exactly once on both
      sides BEFORE comparison scope (guard against window drift).
  [18] F.6d ts contract (per side, golden-validated at all four
      geometries): ts == 0.000000 through the era-1 pair (pre-
      __use_tsc jiffies fallback), never zero again after the
      tsc_enable_sched_clock epoch starts, and non-decreasing on the
      boot CPU (region det..smp-bringup anchor; the golden's own
      secondary-CPU records carry lower stamps — real multi-CPU
      sched-clock behavior, out of the contract by evidence).
   [19] F.11c i8042/serio family GAP-REGION contract (golden L338-
       L348 interleaved with not-yet-ported subsystems): the five
       family lines each present exactly once per side and byte-
       identical, relative order preserved across sides, and NO
       '/input/input2' line (the doomed atkbd-AUX attempt consumes
       the golden's input2 index without registering a device).

Exit: 0 = all hard checks pass (VERDICT: DIFF-PASS), 1 = any failure,
2 = usage error.
"""

import argparse
import re
import sys

PREFIX_RE = re.compile(r"^\[\s*\d+\.\d+\] ")

# F.6d: the ts field capture (print_time's "[%5lu.%06lu]" + ' ').
TS_PREFIX_RE = re.compile(r"^\[\s*(\d+)\.(\d{6})\] ")

# M-B.37-F PCI device-line anchor ([5] cut, [6] window start).
DEV_RE = re.compile(
    rb"^pci [0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-7]: "
    rb"\[[0-9a-f]{4}:[0-9a-f]{4}\] type "
)

MID_WINDOW_LEN = 12

# F.21b: the calibrate_delay_direct drop family + the impress_friends
# "Total of ... processors activated" line. These lines are
# MEASUREMENT-DERIVED ON BOTH SIDES: the drop-line COUNT and every
# VALUE depend on the host's timing noise inside the AP bring-up
# window (the four pinned goldens already disagree among themselves:
# 2-3 drop lines, estimate values 4.3M-16.9M, BogoMIPS totals
# 31446.54/34505.41/38112.37/32165.96). The contract EXTRACTS them
# from the byte-exact modeled sequence (like the two F.6b
# host-measured lines are extracted for structural comparison) and
# HARD-checks them in [2c]: exact shape regex per line, the
# node-line..Brought-up position window for the drop-family lines,
# exactly one Total line per side strictly between Brought-up and
# Memory:, and EQUAL processor counts across the sides. This is a
# permitted-OUTCOME comparison, never a silent skip: a malformed,
# misplaced or missing family line fails loudly.
CALIB_DROP_RE = re.compile(
    rb"^calibrate_delay_direct\(\) dropping (?:min|max) bogoMips estimate \d+ = \d+$"
)
CALIB_WRAP_RE = re.compile(
    rb"^calibrate_delay_direct\(\) ignoring timer_rate as we had a TSC "
    rb"wrap around start=\d+ >=post_end=\d+$"
)
CALIB_FAIL1_RE = re.compile(
    rb"^calibrate_delay_direct\(\) failed to get a good estimate for loops_per_jiffy\.$"
)
CALIB_FAIL2_RE = re.compile(
    rb'^Probably due to long platform interrupts\. Consider using "lpj=" boot option\.$'
)
CALIB_TOTAL_RE = re.compile(
    rb"^smpboot: Total of (\d+) processors activated \((\d+)\.(\d{2}) BogoMIPS\)$"
)
CALIB_FAMILY_RES = (CALIB_DROP_RE, CALIB_WRAP_RE, CALIB_FAIL1_RE, CALIB_FAIL2_RE, CALIB_TOTAL_RE)


def calib_family_kind(msg: bytes):
    """0-4 = which CALIB_FAMILY_RES matched, None = not family."""
    for k, rx in enumerate(CALIB_FAMILY_RES):
        if rx.fullmatch(msg):
            return k
    return None


# F.22: the mtrr_state_warn quintet (generic.c:730-745) — five EXACT
# lines in fixed order, printed by mtrr_init_finalize when the APs'
# MSRs had to be corrected. Byte-exact on BOTH sides (the mask pin
# 0x07 guarantees all three inconsistency lines); position is the
# hard invariant: contiguously strictly between the "PCI: Using
# configuration type 1" and "kprobes:" anchors of the post-Memory
# window. Extracted from the [4] byte-exact sequence and checked in
# [4m] (like the calib family in [2c]).
MTRR_QUINTET_RES = (
    re.compile(rb"^mtrr: your CPUs had inconsistent fixed MTRR settings$"),
    re.compile(rb"^mtrr: your CPUs had inconsistent variable MTRR settings$"),
    re.compile(rb"^mtrr: your CPUs had inconsistent MTRRdefType settings$"),
    re.compile(rb"^mtrr: probably your BIOS does not setup all CPUs\.$"),
    re.compile(rb"^mtrr: corrected configuration\.$"),
)


def mtrr_quintet_kind(msg: bytes):
    """0-4 = which MTRR_QUINTET_RES matched, None = not quintet."""
    for k, rx in enumerate(MTRR_QUINTET_RES):
        if rx.fullmatch(msg):
            return k
    return None


# F.6b host-measured line shapes ([2] structural comparison, [17]).
# The tsc-early registration line: mask is CLOCKSOURCE_MASK(64)
# (tsc.c:1158-1160 identity — byte-pinned); max_cycles/max_idle_ns
# are derived from the LIVE PIT-calibrated frequency (framework
# formulas, golden-proven; their byte-exact golden-L127 values at the
# golden host's 3686233 kHz are re-earned by the rust tsc crate's
# tsc_early_registration_matches_golden_l127 host test).
TSC_EARLY_RE = re.compile(
    rb"^clocksource: tsc-early: mask: 0xffffffffffffffff "
    rb"max_cycles: 0x([0-9a-f]+), max_idle_ns: (\d+) ns$"
)
# The calibrate_delay lpj_fine leg (init/calibrate.c:294-296 +
# :313-316): "%lu.%02lu BogoMIPS (lpj=%lu)" with bogo = lpj/(500000/HZ)
# and frac = (lpj/(5000/HZ)) % 100.
DELAY_RE = re.compile(
    rb"^Calibrating delay loop \(skipped\), value calculated using "
    rb"timer frequency\.\. (\d+)\.(\d{2}) BogoMIPS \(lpj=(\d+)\)$"
)
# The era-1 "Detected %lu.%03lu MHz processor" (tsc.c:1469-1471).
DETECTED_RE = re.compile(
    rb"^tsc: Detected (\d+)\.(\d{3}) MHz processor$"
)


def host_measured_issues(line):
    """Shape + internal-consistency checks for the two F.6b
    window lines carrying the host-measured TSC frequency (which
    cannot byte-match across boots: the PIT calibration measures
    fresh each time, ppm-level spread)."""
    errs = []
    if line.startswith(b"clocksource: tsc-early:"):
        if not TSC_EARLY_RE.match(line):
            errs.append(f"tsc-early registration shape {line!r}")
    else:
        m = DELAY_RE.match(line)
        if not m:
            errs.append(f"delay-loop line shape {line!r}")
        else:
            bogo, frac, lpj = int(m[1]), int(m[2]), int(m[3])
            if bogo != lpj // 500:  # lpj/(500000/HZ), HZ=1000
                errs.append(f"bogo {bogo} != lpj {lpj}//500")
            if frac != (lpj // 5) % 100:  # (lpj/(5000/HZ))%100
                errs.append(f"bogo-frac {frac} != ({lpj}//5)%100")
    return errs


def read_messages(path):
    """Protocol messages (timestamp prefix + CR stripped), in order."""
    msgs = []
    with open(path, "rb") as f:
        for raw in f:
            line = raw.decode("latin-1").rstrip("\r\n")
            m = PREFIX_RE.match(line)
            if m:
                line = line[m.end():]
            elif not line.startswith("FERRINUX") and "\x1b" in line:
                continue
            elif not line.startswith("FERRINUX"):
                # Non-prefixed line (BIOS banner, shutdown markers, ...)
                # — out of the protocol stream.
                continue
            msgs.append(line.encode("latin-1"))
    return msgs


def find_unique(msgs, prefix):
    idxs = [i for i, m in enumerate(msgs) if m.startswith(prefix)]
    return idxs


def read_ts(path):
    """F.6d: the protocol records WITH their timestamps — list of
    (ts_usec, message_without_prefix) in stream order, over the lines
    carrying the '[ts] ' prefix (non-prefixed lines are not part of
    the ts contract and are skipped; alignment is by content anchor,
    never by index)."""
    recs = []
    with open(path, "rb") as f:
        for raw in f:
            line = raw.decode("latin-1").rstrip("\r\n")
            m = TS_PREFIX_RE.match(line)
            if m:
                ts = int(m[1]) * 1_000_000 + int(m[2])
                recs.append((ts, line[m.end():].encode("latin-1")))
    return recs


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--golden", required=True)
    ap.add_argument("--replacement", required=True)
    ap.add_argument("--report", default=None)
    args = ap.parse_args()

    out = []
    fails = []

    def log(s):
        out.append(s)
        print(s)

    golden = read_messages(args.golden)
    repl = read_messages(args.replacement)

    # [3] window delimiters exactly once each, correctly ordered.
    bounds = {}
    for name, msgs in (("golden", golden), ("replacement", repl)):
        slub = find_unique(msgs, b"SLUB:")
        mem = find_unique(msgs, b"Memory:")
        if len(slub) != 1 or len(mem) != 1 or not (slub[0] < mem[0]):
            fails.append(
                f"[3] {name}: window delimiters not exactly one each in "
                f"order (SLUB at {slub}, Memory at {mem})"
            )
            bounds[name] = None
        else:
            bounds[name] = (slub[0], mem[0])
        log(
            f"[3] {name}: SLUB line #{slub[0] if slub else '-'}, "
            f"Memory line #{mem[0] if mem else '-'}, window span "
            f"{(mem[0] - slub[0] - 1) if slub and mem and mem[0] > slub[0] else '-'}"
        )

    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g_window = golden[bounds["golden"][0] + 1:bounds["golden"][1]]
        r_window = repl[bounds["replacement"][0] + 1:bounds["replacement"][1]]

        # F.21b: split the calibrate/impress FAMILY out of both raw
        # windows (the [2c] block below owns it, structurally); the
        # [1]/[2] byte-exact contract then runs on the modeled
        # remainder (the rebinding keeps every downstream reference
        # meaningful — indices in the fam tuples stay RAW-window, so
        # the [2c] position checks see the true stream order).
        def split_calib(win):
            fam, keep = [], []
            for i, m in enumerate(win):
                k = calib_family_kind(m)
                if k is None:
                    keep.append(m)
                else:
                    fam.append((i, k, m))
            return fam, keep

        g_raw_window = g_window
        r_raw_window = r_window
        g_fam, g_window = split_calib(g_raw_window)
        r_fam, r_window = split_calib(r_raw_window)
        log(
            f"[1] calib family (F.21b — structural contract [2c]): golden "
            f"{len(g_fam)} line(s) / replacement {len(r_fam)} line(s) "
            f"extracted; modeled window {len(g_window)} vs {len(r_window)}"
        )

        # Assemble the golden's modeled sequence (design §6): the
        # MID-WINDOW block (first 12) + the two M-B.25 pair lines + the
        # SRCU announce pair, located by content anchors.
        mid = g_window[:MID_WINDOW_LEN]
        if len(g_window) < MID_WINDOW_LEN:
            fails.append(
                f"[1] golden window has only {len(g_window)} lines before "
                f"Memory: (expected >= {MID_WINDOW_LEN})"
            )
        anchors = [
            (b"Console: colour", 1),
            (b"printk: console [", 1),
            (b"ACPI: Core revision ", 1),
            (b"clocksource: hpet: ", 1),
            (b"APIC: Switch to symmetric I/O mode setup", 1),
            (b"..TIMER: vector=", 1),
            (b"clocksource: tsc-early: mask: ", 1),
            (b"Calibrating delay loop (skipped), value calculated using timer frequency", 1),
            (b"Last level iTLB entries: ", 1),
            (b"Last level dTLB entries: ", 1),
            (b"mitigations: Enabled attack vectors: ", 1),
            (b"Spectre V2 : Mitigation: ", 1),
            (b"Spectre V1 : ", 1),
            (b"Spectre V2 : Spectre v2 / SpectreRSB", 1),
            (b"x86/fpu: x87 FPU will use ", 1),
            (b"pid_max: default: ", 1),
            (b"SELinux:  Initializing.", 1),
            (b"VFS: Disk quotas ", 1),
            (b"VFS: Dquot-cache hash table entries: ", 1),
            (b"Mount-cache hash table entries: ", 1),
            (b"Mountpoint-cache hash table entries: ", 1),
            (b"VFS: Finished mounting rootfs on nullfs", 1),
            (b"smpboot: CPU0: ", 1),
            # F.18a: the Performance Events era line (live probe +
            # live HV bit; the modeled window grows — unweakening).
            (b"Performance Events: ", 1),
            # F.18b: the init_sigframe_size era line (live
            # FPU/FXSR/XSAVE sizing; window 43 -> 44).
            (b"signal: max sigframe size: ", 1),
            (b"rcu: Hierarchical SRCU", 2),
            (b"Timer migration: ", 1),
            (b"smp: Bringing up secondary CPUs", 1),
            (b"smpboot: x86: Booting SMP configuration:", 1),
            (b".... node", 1),
            (b"smp: Brought up", 1),
        ]
        last_anchor = MID_WINDOW_LEN - 1
        seq = list(mid)
        # F.6b: the two host-measured lines are STRUCTURALLY
        # compared (see [2] and the helper) — their seq positions.
        structural_anchors = (
            b"clocksource: tsc-early: mask: ",
            b"Calibrating delay loop (skipped), value calculated "
            b"using timer frequency",
        )
        struct_idx = set()
        anchor_ok = True
        for prefix, take in anchors:
            hits = [i for i, m in enumerate(g_window) if m.startswith(prefix)]
            if len(hits) != 1:
                fails.append(
                    f"[1] golden anchor {prefix!r}: expected exactly 1 hit "
                    f"in the window, found {len(hits)}"
                )
                anchor_ok = False
                continue
            i = hits[0]
            if i <= last_anchor:
                fails.append(
                    f"[1] golden anchor {prefix!r} at {i} overlaps an "
                    f"earlier modeled block (last at {last_anchor})"
                )
                anchor_ok = False
                continue
            last_anchor = i + take - 1
            if prefix in structural_anchors:
                struct_idx.update(range(len(seq), len(seq) + take))
            seq.extend(g_window[i:i + take])
        log(f"[1] golden window: {len(g_window)} line(s); modeled sequence "
            f"assembled: {len(mid)} + " +
            " + ".join(str(t) for _, t in anchors) +
            f" = {len(seq)}" if anchor_ok else "[1] anchor assembly failed")

        # [1] the replacement window must be exactly the sequence length.
        if len(r_window) != len(seq):
            fails.append(
                f"[1] replacement window has {len(r_window)} lines, "
                f"expected {len(seq)}"
            )
        log(f"[1] replacement window: {len(r_window)} line(s) "
            f"(expected {len(seq)})")

        # [2] byte-identical, in order (the F.6b host-measured pair
        # shape-checked per [2]'s policy).
        if anchor_ok and len(r_window) == len(seq):
            mism = 0
            for i in range(len(seq)):
                if i in struct_idx:
                    errs = host_measured_issues(seq[i])
                    errs += host_measured_issues(r_window[i])
                    if errs:
                        mism += 1
                        for e in errs:
                            fails.append(f"[2] window line {i}: {e}")
                    else:
                        log(
                            f"[2] line {i:2d}: OK  host-measured "
                            f"(structural)  golden {seq[i]!r} "
                            f"replacement {r_window[i]!r}"
                        )
                elif seq[i] != r_window[i]:
                    mism += 1
                    fails.append(
                        f"[2] window line {i}: golden {seq[i]!r} != "
                        f"replacement {r_window[i]!r}"
                    )
                else:
                    log(f"[2] line {i:2d}: OK  {seq[i]!r}")
            if mism == 0:
                log(
                    f"[2] all {len(seq)} window messages match "
                    f"({len(struct_idx)} structural host-measured lines; "
                    f"byte-identical, tab bytes included, for the rest)"
                )

    # [2c] F.21b: the calibrate family STRUCTURAL contract (see the
    # CALIB_FAMILY_RES block). Hard invariants on BOTH sides: every
    # extracted line matched its exact shape regex (by construction of
    # the split); the drop/ignore/failed lines sit strictly between the
    # node line and "smp: Brought up" (golden: the AP records land in
    # that bring-up window — replacement by construction, the commit
    # order documented at f21_bringup_secondary_cpus); exactly one
    # "Total of ... processors activated" line per side strictly
    # between Brought-up and the window end (Memory:); the processor
    # COUNT is equal across the sides (the golden pins 4 — a live
    # num_online_cpus() agreement, while the BogoMIPS VALUE and the
    # drop COUNT/VALUES stay free measurement outcomes).
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        totals = {}
        for name, fam, win in (
            ("golden", g_fam, g_raw_window),
            ("replacement", r_fam, r_raw_window),
        ):
            node = [i for i, m in enumerate(win) if m.startswith(b".... node")]
            brought = [i for i, m in enumerate(win) if m.startswith(b"smp: Brought up")]
            if len(node) != 1 or len(brought) != 1 or node[0] >= brought[0]:
                fails.append(
                    f"[2c] {name}: node/Brought-up anchors not exactly one "
                    f"each in order (node {node}, brought {brought})"
                )
                continue
            tot = [
                CALIB_TOTAL_RE.fullmatch(m) for _, k, m in fam if k == 4
            ]
            if len(tot) != 1:
                fails.append(
                    f"[2c] {name}: expected exactly one 'Total of ... "
                    f"activated' line, found {len(tot)}"
                )
            else:
                totals[name] = int(tot[0].group(1))
            for i, k, m in fam:
                if k != 4 and not (node[0] < i < brought[0]):
                    fails.append(
                        f"[2c] {name}: calib family line #{i} outside the "
                        f"node..Brought-up window: {m!r}"
                    )
                if k == 4 and not (brought[0] < i < len(win)):
                    fails.append(
                        f"[2c] {name}: Total line #{i} outside "
                        f"Brought-up..Memory: {m!r}"
                    )
            log(
                f"[2c] {name}: {sum(1 for _, k, _ in fam if k != 4)} "
                f"direct-calibration line(s), "
                f"processors={totals.get(name, '?')}"
            )
        if (
            "golden" in totals
            and "replacement" in totals
            and totals["golden"] != totals["replacement"]
        ):
            fails.append(
                f"[2c] processor-count drift: golden {totals['golden']} != "
                f"replacement {totals['replacement']}"
            )

    # [4] the post-Memory initcalls window (M-B.34/M-B.35; design
    # §15/§16). The golden side: messages after "Memory:" up to the
    # end anchor "ACPI: 1 ACPI AML tables" (exclusive slice at BOTH
    # ends since M-B.36-F — the replacement now emits that anchor and
    # the section [5] window after it), assembled by the content
    # anchors (the 7 M-B.34 lines + the 9 M-B.35 device-probe lines;
    # the "audit: type=2000" timestamp line is NOT anchored; the
    # PM: RTC time line is anchored but host-derived — shape-checked
    # in the comparison, F.26a; the five mtrr: lines are
    # extracted and HARD-checked structurally in [4m] (F.22)).
    # The replacement side: protocol messages after
    # "Memory:" CUT AT the replacement's own "ACPI: 1 ACPI AML
    # tables" anchor (the [5] window covers from there on).
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g2_end = find_unique(golden, b"ACPI: 1 ACPI AML tables")
        if len(g2_end) != 1 or g2_end[0] <= bounds["golden"][1]:
            fails.append(
                "[4] golden post-Memory end anchor 'ACPI: 1 ACPI AML "
                f"tables' not exactly one after Memory (hits {g2_end})"
            )
        else:
            g2_window = golden[bounds["golden"][1] + 1:g2_end[0]]
            # The payload's marker/sentinel protocol lines are not
            # baseline messages: exclude them from the tail (they are
            # timestamped, so the raw-line FERRINUX filter above does
            # not catch them).
            r2_cut = find_unique(repl, b"ACPI: 1 ACPI AML tables")
            if len(r2_cut) != 1:
                fails.append(
                    "[4] replacement 'ACPI: 1 ACPI AML tables' cut "
                    f"anchor hits {r2_cut} — [4] tail comparison skipped"
                )
                r2_window = []
            else:
                r2_window = [
                    m for m in repl[bounds["replacement"][1] + 1:r2_cut[0]]
                    if not m.startswith(b"FERRINUX")
                ]
            # F.22: split the mtrr quintet out of both raw windows
            # (checked structurally in [4m] below); the byte-exact
            # [4] comparison then runs on the modeled remainder.
            def split_mtrr(win):
                fam, keep = [], []
                for i, m in enumerate(win):
                    if mtrr_quintet_kind(m) is not None:
                        fam.append((i, m))
                    else:
                        keep.append(m)
                return fam, keep

            g2_raw_window = g2_window
            r2_raw_window = r2_window
            g2_fam, g2_window = split_mtrr(g2_raw_window)
            r2_fam, r2_window = split_mtrr(r2_raw_window)
            log(
                f"[4] mtrr quintet (F.22 — structural contract [4m]): golden "
                f"{len(g2_fam)} line(s) / replacement {len(r2_fam)} line(s) "
                f"extracted; modeled window {len(g2_window)} vs {len(r2_window)}"
            )
            post_anchors = [
                (b"devtmpfs: initialized", 1),
                (b"posixtimers hash table entries: ", 1),
                (b"futex hash table entries: ", 1),
                # F.26a: early_resume_init (core_initcall) — the
                # PM: RTC time print (the magic-number hash's
                # source read; the RTC time itself is
                # host-derived, a permitted-drift class).
                (b"PM: RTC time: ", 1),
                (b"NET: Registered PF_NETLINK/PF_ROUTE", 1),
                (b"audit: initializing netlink subsys ", 1),
                (b"thermal_sys: Registered thermal governor ", 1),
                (b"cpuidle: using governor ", 1),
                (b"PCI: ECAM [mem 0xb0000000-0xbfffffff] (base", 1),
                (b"PCI: ECAM [mem 0xb0000000-0xbfffffff] reserved as E820", 1),
                (b"PCI: Using configuration type 1 for base access", 1),
                (b"kprobes: kprobe jump-optimization is enabled", 1),
                (b"HugeTLB: registered ", 2),
                (b"ACPI: Added _OSI(Module Device)", 3),
            ]
            seq2 = []
            last2 = -1
            anchor2_ok = True
            struct_idx2 = set()
            for prefix, take in post_anchors:
                hits = [i for i, m in enumerate(g2_window)
                        if m.startswith(prefix)]
                if len(hits) != 1:
                    fails.append(
                        f"[4] golden anchor {prefix!r}: expected exactly 1 "
                        f"hit in the post-Memory window, found {len(hits)}"
                    )
                    anchor2_ok = False
                    continue
                i = hits[0]
                if i <= last2:
                    fails.append(
                        f"[4] golden anchor {prefix!r} at {i} not strictly "
                        f"after the previous modeled line ({last2})"
                    )
                    anchor2_ok = False
                    continue
                last2 = i + take - 1
                if prefix == b"PM: RTC time: ":
                    # F.26a: the RTC time is host-derived (the
                    # QEMU RTC follows the host clock) — shape-
                    # checked on BOTH sides, never byte-exact.
                    struct_idx2.update(range(len(seq2), len(seq2) + take))
                seq2.extend(g2_window[i:i + take])
            log(f"[4] golden post-Memory window: {len(g2_window)} line(s); "
                f"modeled sequence: " +
                " + ".join(str(t) for _, t in post_anchors) +
                f" = {len(seq2)}" if anchor2_ok
                else "[4] post-Memory anchor assembly failed")

            if len(r2_window) != len(seq2):
                fails.append(
                    f"[4] replacement post-Memory window has "
                    f"{len(r2_window)} lines, expected {len(seq2)}"
                )
            elif anchor2_ok:
                mism2 = 0
                for i in range(len(seq2)):
                    if i in struct_idx2:
                        # PM: RTC time — host-derived values; the
                        # shape is pinned on both sides.
                        if not (
                            re.fullmatch(rb"PM: RTC time: \d\d:\d\d:\d\d, date: \d{4}-\d\d-\d\d", seq2[i])
                            and re.fullmatch(rb"PM: RTC time: \d\d:\d\d:\d\d, date: \d{4}-\d\d-\d\d", r2_window[i])
                        ):
                            mism2 += 1
                            fails.append(
                                f"[4] post-Memory line {i}: RTC time shape "
                                f"mismatch: golden {seq2[i]!r} != "
                                f"replacement {r2_window[i]!r}"
                            )
                        else:
                            log(
                                f"[4] line {i:2d}: OK  host-derived RTC time "
                                f"(structural)  golden {seq2[i]!r} "
                                f"replacement {r2_window[i]!r}"
                            )
                    elif seq2[i] != r2_window[i]:
                        mism2 += 1
                        fails.append(
                            f"[4] post-Memory line {i}: golden {seq2[i]!r} "
                            f"!= replacement {r2_window[i]!r}"
                        )
                if mism2 == 0:
                    log(f"[4] all {len(seq2)} post-Memory messages "
                        f"byte-identical (replacement tail == sequence)")

            # [4m] F.22: the mtrr_state_warn quintet STRUCTURAL
            # contract (see MTRR_QUINTET_RES). Hard invariants on
            # BOTH sides: exactly the five shape-exact lines in the
            # fixed order, contiguously, strictly between the
            # "PCI: Using configuration type 1" and "kprobes:"
            # anchors of the RAW post-Memory window.
            for name, fam, win in (
                ("golden", g2_fam, g2_raw_window),
                ("replacement", r2_fam, r2_raw_window),
            ):
                kinds = [mtrr_quintet_kind(m) for _, m in fam]
                if kinds != [0, 1, 2, 3, 4]:
                    fails.append(
                        f"[4m] {name}: mtrr quintet kinds {kinds} "
                        f"(expected [0, 1, 2, 3, 4] in order)"
                    )
                    continue
                idxs = [i for i, _ in fam]
                pci = [i for i, m in enumerate(win)
                       if m.startswith(b"PCI: Using configuration type 1")]
                kp = [i for i, m in enumerate(win)
                      if m.startswith(b"kprobes: kprobe jump-optimization")]
                if len(pci) != 1 or len(kp) != 1 or not (
                    pci[0] < idxs[0] and idxs[-1] < kp[0]
                    and idxs == list(range(idxs[0], idxs[0] + 5))
                ):
                    fails.append(
                        f"[4m] {name}: mtrr quintet not contiguous "
                        f"between PCI-type-1 and kprobes "
                        f"(idxs {idxs}, pci {pci}, kprobes {kp})"
                    )
                else:
                    log(f"[4m] {name}: quintet at {idxs[0]}-{idxs[-1]} "
                        f"(PCI-type-1 #{pci[0]}, kprobes #{kp[0]})")

    # [5] the M-B.36-F ACPI table-load / namespace / PCI-root window
    # (design §17), CONTRACT MIGRATED for F.9c-1 (2026-12-19): the
    # formerly-deferred `_OSC` family is FUNCTIONAL now, so the
    # golden side spans "ACPI: 1 ACPI AML tables" (inclusive) through
    # the FIRST PCI device line (exclusive), assembled by ALL 21
    # content anchors — including the `\_SB_` platform `_OSC` support
    # mask, the `acpi PNP0A08:00: _OSC:` trio (OS supports / platform
    # does not support / OS now controls) and the `OS native
    # features` line (the pre-F.9c-1 contract stopped at the LAST
    # root-bus-resource line and left those five lines UNANCHORED).
    # Replacement side: protocol messages from the anchor to its
    # first device line, minus FERRINUX markers — now a 21-line
    # byte-exact comparison (was a 16-line tail-equals-sequence).
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g176 = find_unique(golden, b"ACPI: 1 ACPI AML tables")
        r176 = find_unique(repl, b"ACPI: 1 ACPI AML tables")
        if (len(g176) != 1 or len(r176) != 1
                or g176[0] <= bounds["golden"][1]
                or r176[0] <= bounds["replacement"][1]):
            fails.append(
                f"[5] 'ACPI: 1 ACPI AML tables' anchor: golden hits "
                f"{g176}, replacement hits {r176}"
            )
        else:
            res_prefix = b"pci_bus 0000:00: root bus resource"
            g5 = golden[g176[0]:]
            res_hits = [i for i, m in enumerate(g5)
                        if m.startswith(res_prefix)]
            g5_dev = [i for i, m in enumerate(g5) if DEV_RE.match(m)]
            if len(res_hits) != 7 or not g5_dev:
                fails.append(
                    f"[5] golden root-bus-resource lines: expected 7, "
                    f"found {len(res_hits)}; device-line cut "
                    f"{'missing' if not g5_dev else 'at ' + str(g5_dev[0])}"
                )
            else:
                # F.9c-1 contract: cut at the FIRST device line, so
                # the "OS native features" line is inside [5] (its
                # golden anchor is the sequence's last element).
                g5_window = g5[:g5_dev[0]]
                anchors5 = [
                    (b"ACPI: 1 ACPI AML tables successfully acquired "
                     b"and loaded", 1),
                    (b"ACPI: \\_SB_: platform _OSC: OS support mask [",
                     1),
                    (b"ACPI: Interpreter enabled", 1),
                    (b"ACPI: PM: (supports ", 1),
                    (b"ACPI: Using IOAPIC for interrupt routing", 1),
                    (b"PCI: Using host bridge windows from ACPI; if "
                     b'necessary, use "pci=nocrs" and report a bug', 1),
                    (b"PCI: Using E820 reservations for host bridge "
                     b"windows", 1),
                    (b"ACPI: Enabled ", 1),
                    (b"ACPI: PCI Root Bridge [", 1),
                    (b"acpi PNP0A08:00: _OSC: OS supports [", 1),
                    (b"acpi PNP0A08:00: _OSC: platform does not "
                     b"support [", 1),
                    (b"acpi PNP0A08:00: _OSC: OS now controls [", 1),
                    (b"PCI host bridge to bus ", 1),
                    (res_prefix, 7),
                    (b"acpi PNP0A08:00: OS native features: ", 1),
                ]
                seq5 = []
                last5 = -1
                anchor5_ok = True
                for prefix, take in anchors5:
                    hits = [i for i, m in enumerate(g5_window)
                            if m.startswith(prefix)]
                    if len(hits) != take or (
                            take > 1 and hits != list(
                                range(hits[0], hits[0] + take))):
                        fails.append(
                            f"[5] golden anchor {prefix!r}: expected "
                            f"{take} consecutive hit(s), found "
                            f"{len(hits)} at {hits}"
                        )
                        anchor5_ok = False
                        continue
                    i = hits[0]
                    if i <= last5:
                        fails.append(
                            f"[5] golden anchor {prefix!r} at {i} not "
                            f"strictly after the previous modeled line "
                            f"({last5})"
                        )
                        anchor5_ok = False
                        continue
                    last5 = i + take - 1
                    seq5.extend(g5_window[i:i + take])
                log(f"[5] golden ACPI window: {len(g5_window)} line(s); "
                    f"modeled sequence: "
                    + " + ".join(str(t) for _, t in anchors5)
                    + f" = {len(seq5)}" if anchor5_ok
                    else "[5] golden anchor assembly failed")

                # The replacement tail is CUT at the first PCI device
                # line (M-B.37-F extends the stream past the root
                # window; section [6] owns from there).
                dev_re = DEV_RE
                r_tail = [
                    m for m in repl[r176[0]:]
                    if not m.startswith(b"FERRINUX")
                ]
                r_dev = [i for i, m in enumerate(r_tail)
                         if dev_re.match(m)]
                r5_window = r_tail[:r_dev[0]] if r_dev else r_tail
                if len(r5_window) != len(seq5):
                    fails.append(
                        f"[5] replacement ACPI window has "
                        f"{len(r5_window)} lines, expected {len(seq5)}"
                    )
                elif anchor5_ok:
                    mism5 = 0
                    for i in range(len(seq5)):
                        if seq5[i] != r5_window[i]:
                            mism5 += 1
                            fails.append(
                                f"[5] ACPI line {i}: golden "
                                f"{seq5[i]!r} != replacement "
                                f"{r5_window[i]!r}"
                            )
                    if mism5 == 0:
                        log(f"[5] all {len(seq5)} ACPI-window messages "
                            f"byte-identical (replacement tail == "
                            f"sequence)")

    # [6] the M-B.37-F PCI host-bridge / bus-0 enumeration window
    # (design §18): golden from the FIRST device line ("pci
    # %04x:%02x:%02x.%d: [%04x:%04x] type") through the line before
    # the first "ACPI: PCI: Interrupt link" (the 20-line L197-L216
    # block, byte-identical across all four goldens); the replacement
    # side: everything from its first device line through the line
    # before its first "ACPI: PCI: Interrupt link" (minus FERRINUX
    # markers) — the same strict current-state invariant as [4]/[5].
    # The device lines themselves are FUNCTIONAL (real conf1
    # config reads), so the window content varies with the VM's
    # firmware, like [5]'s resource lines.
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g6 = [i for i, m in enumerate(golden) if dev_re.match(m)]
        r6i = [i for i, m in enumerate(repl) if dev_re.match(m)]
        g_link = [i for i, m in enumerate(golden)
                  if m.startswith(b"ACPI: PCI: Interrupt link")]
        if not g6 or not r6i or not g_link or g_link[0] <= g6[0]:
            fails.append(
                f"[6] anchors: golden dev {g6[:1]}, link {g_link[:1]}, "
                f"replacement dev {r6i[:1]}"
            )
        else:
            g6_window = golden[g6[0]:g_link[0]]
            # Replacement tail now ends at the first "ACPI: PCI:
            # Interrupt link" line (the M-B.38-F window, section [7]).
            r_link = [i for i, m in enumerate(repl)
                      if m.startswith(b"ACPI: PCI: Interrupt link")]
            r6_end = r_link[0] if r_link else len(repl)
            r6_window = [
                m for m in repl[r6i[0]:r6_end] if not m.startswith(b"FERRINUX")
            ]
            if len(r6_window) != len(g6_window):
                fails.append(
                    f"[6] replacement window {len(r6_window)} lines, "
                    f"golden {len(g6_window)}"
                )
            else:
                mism6 = 0
                for i in range(len(g6_window)):
                    if g6_window[i] != r6_window[i]:
                        mism6 += 1
                        fails.append(
                            f"[6] line {i}: golden {g6_window[i]!r} != "
                            f"replacement {r6_window[i]!r}"
                        )
                if mism6 == 0:
                    log(f"[6] all {len(g6_window)} PCI-enumeration "
                        f"messages byte-identical")

    # [7] the M-B.38-F ACPI PCI interrupt-link window (design §19):
    # golden from the first "ACPI: PCI: Interrupt link" line through
    # the line before "iommu: Default domain type:" (the 16-line
    # L217-L232 block, byte-identical across all four goldens:
    # LNKA-H = 10,10,11,11,10,10,11,11 built live from the PIRQRC
    # PCI_Config registers through the IQCR()/IQST() AML programs,
    # GSIA-H = 16..23 from the static _CRS ExtIRQ descriptors); the
    # replacement side: everything from its first interrupt-link line
    # through the line before "iommu: Default domain type:" (minus
    # FERRINUX markers) — the same strict current-state invariant as
    # [4]/[5]/[6]. The LNK IRQs are
    # FUNCTIONAL (live conf1 reads of the VM's own routing
    # registers), like [6]'s device lines.
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g7 = [i for i, m in enumerate(golden)
              if m.startswith(b"ACPI: PCI: Interrupt link")]
        r7i = [i for i, m in enumerate(repl)
               if m.startswith(b"ACPI: PCI: Interrupt link")]
        g_iommu = [i for i, m in enumerate(golden)
                   if m.startswith(b"iommu: Default domain type:")]
        if not g7 or not r7i or not g_iommu or g_iommu[0] <= g7[0]:
            fails.append(
                f"[7] anchors: golden link {g7[:1]}, iommu {g_iommu[:1]}, "
                f"replacement link {r7i[:1]}"
            )
        else:
            g7_window = golden[g7[0]:g_iommu[0]]
            # Replacement tail now ends at the "iommu: Default domain
            # type:" line (the M-B.39-F window, section [8]).
            r_iommu = [i for i, m in enumerate(repl)
                       if m.startswith(b"iommu: Default domain type:")]
            r7_end = r_iommu[0] if r_iommu else len(repl)
            r7_window = [
                m for m in repl[r7i[0]:r7_end]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r7_window) != len(g7_window):
                fails.append(
                    f"[7] replacement window {len(r7_window)} lines, "
                    f"golden {len(g7_window)}"
                )
            else:
                mism7 = 0
                for i in range(len(g7_window)):
                    if g7_window[i] != r7_window[i]:
                        mism7 += 1
                        fails.append(
                            f"[7] line {i}: golden {g7_window[i]!r} != "
                            f"replacement {r7_window[i]!r}"
                        )
                if mism7 == 0:
                    log(f"[7] all {len(g7_window)} interrupt-link "
                        f"messages byte-identical")

    # [8] the M-B.39-F level-4 initcall window (design §20): golden
    # from "iommu: Default domain type:" through the end of the
    # "e820: register RAM buffer resource" run (19 lines: the
    # 17-line iommu/SCSI/USB/pps/ptp/ALSA/NetLabel/PCI-routing block
    # byte-identical across the four goldens, plus the per-VM e820
    # RAM-buffer lines derived from each VM's live e820 table via
    # e820__reserve_resources_late); the replacement side: everything
    # from its "iommu: Default domain type:" line through the line
    # before the vgaarb cluster (minus FERRINUX markers) — the same
    # strict current-state invariant as
    # [4]-[7].
    L4_PREFIXES = (
        b"iommu: ", b"SCSI subsystem initialized",
        b"ACPI: bus type USB registered", b"usbcore: ", b"pps_core: ",
        b"PTP clock support registered", b"Advanced Linux Sound",
        b"NetLabel: ", b"PCI: Using ACPI for IRQ routing",
        b"e820: register RAM buffer resource",
    )
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g8 = [i for i, m in enumerate(golden)
              if m.startswith(b"iommu: Default domain type:")]
        r8i = [i for i, m in enumerate(repl)
               if m.startswith(b"iommu: Default domain type:")]
        if not g8 or not r8i:
            fails.append(
                f"[8] anchors: golden {g8[:1]}, replacement {r8i[:1]}"
            )
        else:
            g8_end = g8[0]
            while (g8_end < len(golden)
                   and golden[g8_end].startswith(L4_PREFIXES)):
                g8_end += 1
            g8_window = golden[g8[0]:g8_end]
            # Replacement tail ends at the vgaarb cluster (section [9]).
            r_vga = [i for i, m in enumerate(repl)
                     if b"vgaarb: setting as boot VGA device" in m]
            r8_end = r_vga[0] if r_vga else len(repl)
            r8_window = [
                m for m in repl[r8i[0]:r8_end]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r8_window) != len(g8_window):
                fails.append(
                    f"[8] replacement window {len(r8_window)} lines, "
                    f"golden {len(g8_window)}"
                )
            else:
                mism8 = 0
                for i in range(len(g8_window)):
                    if g8_window[i] != r8_window[i]:
                        mism8 += 1
                        fails.append(
                            f"[8] line {i}: golden {g8_window[i]!r} != "
                            f"replacement {r8_window[i]!r}"
                        )
                if mism8 == 0:
                    log(f"[8] all {len(g8_window)} l4-initcall-window "
                        f"messages byte-identical")

    # [9] the M-B.40-F VGA-arbitration window (design §21): golden
    # from the "...: vgaarb: setting as boot VGA device" line through
    # "vgaarb: loaded" (4 lines, byte-identical across all four
    # goldens); the replacement side: from its vgaarb cluster start
    # to the HPET cluster (section [10]; minus FERRINUX markers).
    # Device identity, class match and the owns=io+mem string are
    # LIVE (fresh conf1 walk + PCI_COMMAND read in
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        def vga_start(g):
            return [i for i, m in enumerate(g)
                    if b"vgaarb: setting as boot VGA device" in m]

        g9 = vga_start(golden)
        r9 = vga_start(repl)
        g9e = [i for i, m in enumerate(golden) if m == b"vgaarb: loaded"]
        if not g9 or not r9 or not g9e or g9e[0] < g9[0]:
            fails.append(
                f"[9] anchors: golden {g9[:1]}/{g9e[:1]}, "
                f"replacement {r9[:1]}"
            )
        else:
            g9_window = golden[g9[0]:g9e[0] + 1]
            # Replacement tail ends at the HPET cluster (section [10]).
            r_hpet = [i for i, m in enumerate(repl)
                      if m.startswith(b"hpet: ")]
            r9_end = r_hpet[0] if r_hpet else len(repl)
            r9_window = [
                m for m in repl[r9[0]:r9_end]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r9_window) != len(g9_window):
                fails.append(
                    f"[9] replacement window {len(r9_window)} lines, "
                    f"golden {len(g9_window)}"
                )
            else:
                mism9 = 0
                for i in range(len(g9_window)):
                    if g9_window[i] != r9_window[i]:
                        mism9 += 1
                        fails.append(
                            f"[9] line {i}: golden {g9_window[i]!r} != "
                            f"replacement {r9_window[i]!r}"
                        )
                if mism9 == 0:
                    log(f"[9] all {len(g9_window)} vgaarb-window "
                        f"messages byte-identical")

    # [10] the M-B.41-F HPET cluster (design §22): golden from the
    # "hpet: 3 channels of 0 reserved for per-cpu timers" line
    # through "clocksource: Switched to clocksource tsc-early" (4
    # lines, byte-identical across all four goldens); the replacement
    # side: from its "hpet: " line to the SAME "clocksource:
    # Switched ..." terminator (inclusive, minus FERRINUX markers).
    # MIGRATED F.15b: the historical replacement terminator was the
    # "ACPI: HPET id:" line — that anchor existed only because the
    # print sat at a MISPLACED position in the post-clocksource
    # replay; F.15b moved the print to its true acpi_boot_init
    # position (verified byte-exact vs golden L59-L68 by [11], which
    # is position-independent), so the retired replay anchor is
    # replaced by the golden-symmetric line, making BOTH sides use
    # the identical inclusive window. The comparator count, the MMIO
    # base, the MHz figure and the IRQ routes are LIVE (ACPI
    # HPET-table walk + MMIO capability/config reads in
    # mb41f_hpet_cluster_window) — the comparison is unchanged,
    # strictly inclusive-of-terminator, never weakened.
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g10 = [i for i, m in enumerate(golden)
               if m.startswith(b"hpet: ")]
        r10 = [i for i, m in enumerate(repl) if m.startswith(b"hpet: ")]
        g10e = [i for i, m in enumerate(golden)
                if m == b"clocksource: Switched to clocksource tsc-early"]
        r10e = [i for i, m in enumerate(repl)
                if m == b"clocksource: Switched to clocksource tsc-early"]
        if not g10 or not r10 or not g10e or g10e[0] < g10[0] \
                or not r10e or r10e[0] < r10[0]:
            fails.append(
                f"[10] anchors: golden {g10[:1]}/{g10e[:1]}, "
                f"replacement {r10[:1]}/{r10e[:1]}"
            )
        else:
            g10_window = golden[g10[0]:g10e[0] + 1]
            r10_window = [
                m for m in repl[r10[0]:r10e[0] + 1]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r10_window) != len(g10_window):
                fails.append(
                    f"[10] replacement window {len(r10_window)} lines, "
                    f"golden {len(g10_window)}"
                )
            else:
                mism10 = 0
                for i in range(len(g10_window)):
                    if g10_window[i] != r10_window[i]:
                        mism10 += 1
                        fails.append(
                            f"[10] line {i}: golden {g10_window[i]!r} "
                            f"!= replacement {r10_window[i]!r}"
                        )
                if mism10 == 0:
                    log(f"[10] all {len(g10_window)} hpet-window "
                        f"messages byte-identical")

    # [11] the M-B.41-F HPET-table discovery line (golden L66
    # "ACPI: HPET id: 0x%08x base: 0x%lx", acpi_parse_hpet — a
    # pre-existing coverage gap closed by this unit; single
    # occurrence in each stream, both sides LIVE from the ACPI HPET
    # table walk).
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g11 = [m for m in golden if m.startswith(b"ACPI: HPET id: ")]
        r11 = [m for m in repl if m.startswith(b"ACPI: HPET id: ")]
        if len(g11) != 1 or len(r11) != 1:
            fails.append(
                f"[11] occurrences: golden {len(g11)}, "
                f"replacement {len(r11)}"
            )
        elif g11[0] != r11[0]:
            fails.append(
                f"[11] golden {g11[0]!r} != replacement {r11[0]!r}"
            )
        else:
            log("[11] HPET id/base line byte-identical")

    # [12] the M-B.42-F pnp resource window (design §23): golden from
    # the system-device claim line "acpi PNP0C01:00: Reserved [mem
    # ..." through "NET: Registered PF_INET protocol family" (6 lines,
    # byte-identical across all four goldens: claim, pnp init, the
    # single MADT-override IRQ line, pnp found-count, the acpi_pm
    # clocksource registration line, the PF_INET announcement); the
    # replacement side: same anchors (minus FERRINUX markers). The
    # claim identity/window, the found-count over the 251-id table
    # match, the override check (mp table synthesized from the live
    # MADT) and the acpi_pm mult/shift/max_* values are LIVE in
    # mb42f_pnp_resource_window.
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        def pnp_start(g):
            return [i for i, m in enumerate(g)
                    if m.startswith(b"acpi PNP0C01:00: Reserved [mem ")]

        g12 = pnp_start(golden)
        r12 = pnp_start(repl)
        g12e = [i for i, m in enumerate(golden)
                if m == b"NET: Registered PF_INET protocol family"]
        r12e = [i for i, m in enumerate(repl)
                if m == b"NET: Registered PF_INET protocol family"]
        if not g12 or not r12 or not g12e or g12e[0] < g12[0] \
                or not r12e or r12e[0] < r12[0]:
            fails.append(
                f"[12] anchors: golden {g12[:1]}/{g12e[:1]}, "
                f"replacement {r12[:1]}/{r12e[:1]}"
            )
        else:
            g12_window = golden[g12[0]:g12e[0] + 1]
            r12_window = [
                m for m in repl[r12[0]:r12e[0] + 1]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r12_window) != len(g12_window):
                fails.append(
                    f"[12] replacement window {len(r12_window)} lines, "
                    f"golden {len(g12_window)}"
                )
            else:
                mism12 = 0
                for i in range(len(g12_window)):
                    if g12_window[i] != r12_window[i]:
                        mism12 += 1
                        fails.append(
                            f"[12] line {i}: golden {g12_window[i]!r} "
                            f"!= replacement {r12_window[i]!r}"
                        )
                if mism12 == 0:
                    log(f"[12] all {len(g12_window)} pnp-window "
                        f"messages byte-identical")

    # [13] the M-B.43-F net-hashes window (design §24): golden from
    # "IP idents hash table entries: ..." through "NET: Registered
    # PF_UNIX/PF_LOCAL protocol family" (8 lines: the six
    # alloc_large_system_hash prints — THE FIRST MEMORY-SIZE-VARIABLE
    # window, so the four goldens differ and each is compared against
    # its own golden — plus "TCP: Hash tables configured" and the
    # PF_UNIX announcement); the replacement side: same anchors
    # (minus FERRINUX markers). The sizing model
    # (mb43f_hash_sizing/mb43f_hash_common over the mb14
    # nr_kernel_pages snapshot) is LIVE.
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        def hashes_start(g):
            return [i for i, m in enumerate(g)
                    if m.startswith(b"IP idents hash table entries: ")]

        g13 = hashes_start(golden)
        r13 = hashes_start(repl)
        g13e = [i for i, m in enumerate(golden)
                if m == b"NET: Registered PF_UNIX/PF_LOCAL "
                       b"protocol family"]
        r13e = [i for i, m in enumerate(repl)
                if m == b"NET: Registered PF_UNIX/PF_LOCAL "
                       b"protocol family"]
        if not g13 or not r13 or not g13e or g13e[0] < g13[0] \
                or not r13e or r13e[0] < r13[0]:
            fails.append(
                f"[13] anchors: golden {g13[:1]}/{g13e[:1]}, "
                f"replacement {r13[:1]}/{r13e[:1]}"
            )
        else:
            g13_window = golden[g13[0]:g13e[0] + 1]
            r13_window = [
                m for m in repl[r13[0]:r13e[0] + 1]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r13_window) != len(g13_window):
                fails.append(
                    f"[13] replacement window {len(r13_window)} lines, "
                    f"golden {len(g13_window)}"
                )
            else:
                mism13 = 0
                for i in range(len(g13_window)):
                    if g13_window[i] != r13_window[i]:
                        mism13 += 1
                        fails.append(
                            f"[13] line {i}: golden {g13_window[i]!r} "
                            f"!= replacement {r13_window[i]!r}"
                        )
                if mism13 == 0:
                    log(f"[13] all {len(g13_window)} net-hashes-window "
                        f"messages byte-identical")

    # [14] the M-B.44-F sunrpc/PCI-resources run (design §25): golden
    # from the first "RPC: Registered ..." transport line through the
    # "PCI: CLS ..." line (12 lines: 5 RPC transport announcements,
    # the six bus-0 window dumps at indices 4..9 — NOTE resource 7
    # differs on m256 (0x10000000-0xafffffff) so each boot is again
    # compared against its OWN golden — plus the CLS fold line); the
    # replacement side: same anchors (minus FERRINUX markers). The
    # window list is re-derived LIVE (mb44f's _CRS walk).
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        def rpc_start(g):
            return [i for i, m in enumerate(g)
                    if m.startswith(b"RPC: Registered ")]

        g14 = rpc_start(golden)
        r14 = rpc_start(repl)
        g14e = [i for i, m in enumerate(golden)
                if m.startswith(b"PCI: CLS ")]
        r14e = [i for i, m in enumerate(repl)
                if m.startswith(b"PCI: CLS ")]
        if not g14 or not r14 or len(g14e) != 1 or len(r14e) != 1 \
                or g14e[0] < g14[0] or r14e[0] < r14[0]:
            fails.append(
                f"[14] anchors: golden {g14[:1]}/{g14e[:1]}, "
                f"replacement {r14[:1]}/{r14e[:1]}"
            )
        else:
            g14_window = golden[g14[0]:g14e[0] + 1]
            r14_window = [
                m for m in repl[r14[0]:r14e[0] + 1]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r14_window) != len(g14_window):
                fails.append(
                    f"[14] replacement window {len(r14_window)} lines, "
                    f"golden {len(g14_window)}"
                )
            else:
                mism14 = 0
                for i in range(len(g14_window)):
                    if g14_window[i] != r14_window[i]:
                        mism14 += 1
                        fails.append(
                            f"[14] line {i}: golden {g14_window[i]!r} "
                            f"!= replacement {r14_window[i]!r}"
                        )
                if mism14 == 0:
                    log(f"[14] all {len(g14_window)} rpc/pci-run "
                        f"messages byte-identical")

    # [15] the M-B.45-F initramfs/keyring/workingset run (design
    # §26): golden from the "Unpacking initramfs..." line through
    # the "workingset: timestamp_bits=" line (4 lines: the rootfs-
    # level populate_rootfs unpack announcement, the initrd free-
    # size line, the system-keyring announcement and the workingset
    # sizing line — NOTE max_order is memory-size-variable
    # (16/17/19/20 across the configs) so each boot is again
    # compared against its OWN golden); the replacement side: same
    # anchors (minus FERRINUX markers).
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        def unpack_start(g):
            return [i for i, m in enumerate(g)
                    if m.startswith(b"Unpacking initramfs...")]

        g15 = unpack_start(golden)
        r15 = unpack_start(repl)
        g15e = [i for i, m in enumerate(golden)
                if m.startswith(b"workingset: timestamp_bits=")]
        r15e = [i for i, m in enumerate(repl)
                if m.startswith(b"workingset: timestamp_bits=")]
        if not g15 or not r15 or len(g15e) != 1 or len(r15e) != 1 \
                or g15e[0] < g15[0] or r15e[0] < r15[0]:
            fails.append(
                f"[15] anchors: golden {g15[:1]}/{g15e[:1]}, "
                f"replacement {r15[:1]}/{r15e[:1]}"
            )
        else:
            g15_window = golden[g15[0]:g15e[0] + 1]
            r15_window = [
                m for m in repl[r15[0]:r15e[0] + 1]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r15_window) != len(g15_window):
                fails.append(
                    f"[15] replacement window {len(r15_window)} lines, "
                    f"golden {len(g15_window)}"
                )
            else:
                mism15 = 0
                for i in range(len(g15_window)):
                    if g15_window[i] != r15_window[i]:
                        mism15 += 1
                        fails.append(
                            f"[15] line {i}: golden {g15_window[i]!r} "
                            f"!= replacement {r15_window[i]!r}"
                        )
                if mism15 == 0:
                    log(f"[15] all {len(g15_window)} initramfs/"
                        f"keyring/workingset messages byte-identical")

    # [16] the M-B.46-F level-6 device-initcall run (design §27):
    # golden "NFS: Registering the id_resolver key type" through
    # "ACPI: bus type drm_connector registered" (17 lines, byte-
    # identical across all four configs); the replacement side: same
    # anchors (minus FERRINUX markers).
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        g16 = [i for i, m in enumerate(golden)
               if m.startswith(b"NFS: Registering the id_resolver key type")]
        r16 = [i for i, m in enumerate(repl)
               if m.startswith(b"NFS: Registering the id_resolver key type")]
        g16e = [i for i, m in enumerate(golden)
                if m.startswith(b"ACPI: bus type drm_connector registered")]
        r16e = [i for i, m in enumerate(repl)
                if m.startswith(b"ACPI: bus type drm_connector registered")]
        if not g16 or not r16 or len(g16e) != 1 or len(r16e) != 1 \
                or g16e[0] < g16[0] or r16e[0] < r16[0]:
            fails.append(
                f"[16] anchors: golden {g16[:1]}/{g16e[:1]}, "
                f"replacement {r16[:1]}/{r16e[:1]}"
            )
        else:
            g16_window = golden[g16[0]:g16e[0] + 1]
            r16_window = [
                m for m in repl[r16[0]:r16e[0] + 1]
                if not m.startswith(b"FERRINUX")
            ]
            if len(r16_window) != len(g16_window):
                fails.append(
                    f"[16] replacement window {len(r16_window)} lines, "
                    f"golden {len(g16_window)}"
                )
            else:
                mism16 = 0
                for i in range(len(g16_window)):
                    if g16_window[i] != r16_window[i]:
                        mism16 += 1
                        fails.append(
                            f"[16] line {i}: golden {g16_window[i]!r} "
                            f"!= replacement {r16_window[i]!r}"
                        )
                if mism16 == 0:
                    log(f"[16] all {len(g16_window)} level-6 device-run "
                        f"messages byte-identical")

    # [17] the F.6b era-1 pair (golden L31-L32 — the tsc_early_init
    # window, far BEFORE this checker's SLUB→Memory span, checked
    # here as the checker that owns the TSC-era contract): "Fast TSC
    # calibration using PIT" is byte-stable (byte-compared); the
    # "Detected %lu.%03lu MHz processor" line carries the
    # host-measured frequency (shape-compared per side) and must
    # equal the side's own delay-loop lpj (get_loops_per_jiffy at
    # HZ=1000 is the identity: lpj = tsc_khz*1000/HZ).
    khz = {}
    for name, msgs in (("golden", golden), ("replacement", repl)):
        cal = [i for i, m in enumerate(msgs)
               if m == b"tsc: Fast TSC calibration using PIT"]
        det = [i for i, m in enumerate(msgs)
               if m.startswith(b"tsc: Detected ")]
        if len(cal) != 1 or len(det) != 1 or not (cal[0] < det[0]):
            fails.append(
                f"[17] {name}: era-1 pair missing/dup/out-of-order "
                f"(cal {len(cal)}, det {len(det)})"
            )
            continue
        m = DETECTED_RE.match(msgs[det[0]])
        if not m:
            fails.append(f"[17] {name}: Detected shape {msgs[det[0]]!r}")
            continue
        khz[name] = int(m[1]) * 1000 + int(m[2])
        log(f"[17] {name}: calibration line exact; detected "
            f"{khz[name]} kHz")
    if "golden" in khz and "replacement" in khz:
        # The byte-stable leg compared across sides.
        g_cal = next(m for m in golden if m.startswith(b"tsc: Fast TSC"))
        r_cal = next(m for m in repl if m.startswith(b"tsc: Fast TSC"))
        if g_cal != r_cal:
            fails.append(
                f"[17] calibration line differs: golden {g_cal!r} != "
                f"replacement {r_cal!r}"
            )
    # lpj == the side's own detected khz (HZ=1000 identity).
    for name, msgs in (("golden", golden), ("replacement", repl)):
        if name not in khz:
            continue
        for m0 in msgs:
            if m0.startswith(
                b"Calibrating delay loop (skipped), value calculated"
            ):
                md = DELAY_RE.match(m0)
                if md and int(md[3]) != khz[name]:
                    fails.append(
                        f"[17] {name}: delay-loop lpj {md[3].decode()} "
                        f"!= detected {khz[name]} kHz"
                    )
                break

    # [18] the F.6d timestamp contract (validated against the golden
    # itself, all four geometries): (a) every record through the
    # era-1 pair (the `tsc: Detected` line) prints ts 0 — the
    # pre-`__use_tsc` jiffies fallback (native_sched_clock == 0 with
    # jiffies_64 == INITIAL_JIFFIES, timer.c:61), byte-shape
    # '[    0.000000] '; (b) NO later record is zero — the enable
    # starts a monotonic ns epoch (golden's first non-zero is the
    # next line, 'last_pfn'); (c) the boot-CPU region (just after
    # the pair through the record preceding 'smp: Bringing up
    # secondary CPUs', anchor-excluded) is non-decreasing — after
    # that anchor the golden's own secondary-CPU boot records carry
    # lower stamps (a real multi-CPU sched-clock artifact, present
    # identically at all four golden geometries), so cross-CPU
    # ordering is deliberately OUT of the contract; and (d) at least
    # one non-zero record exists (the enable leg truly ran).
    for name, path in (("golden", args.golden), ("replacement", args.replacement)):
        recs = read_ts(path)
        det = [i for i, (_, b) in enumerate(recs)
               if b.startswith(b"tsc: Detected ")]
        smp = [i for i, (_, b) in enumerate(recs)
               if b.startswith(b"smp: Bringing up secondary CPUs")]
        if len(det) != 1:
            fails.append(f"[18] {name}: Detected anchor count {len(det)}")
            continue
        det = det[0]
        zeros_bad = [i for i in range(det + 1) if recs[i][0] != 0]
        if zeros_bad:
            fails.append(
                f"[18] {name}: {len(zeros_bad)} non-zero ts at or before the "
                f"era-1 pair (first at record {zeros_bad[0]}: {recs[zeros_bad[0]][0]} us)"
            )
        nz_bad = [i for i in range(det + 1, len(recs)) if recs[i][0] == 0]
        if nz_bad:
            fails.append(
                f"[18] {name}: {len(nz_bad)} zero ts after the enable "
                f"(first at record {nz_bad[0]})"
            )
        if len(recs) <= det + 1:
            fails.append(
                f"[18] {name}: stream ends at the era-1 pair "
                f"({len(recs)} records) — no post-enable records"
            )
        if len(smp) == 1:
            lo, hi = det + 1, smp[0]
            seq = [t for t, _ in recs[lo:hi]]
            drops = [(lo + i, seq[i - 1], seq[i]) for i in range(1, len(seq))
                     if seq[i] < seq[i - 1]]
            if drops:
                fails.append(
                    f"[18] {name}: boot-CPU ts decreases ({len(drops)}, "
                    f"first {drops[0]})"
                )
            log(f"[18] {name}: zero-ts through era-1 pair (records 0..{det}), "
                f"non-zero after, boot-CPU monotonic records {lo}..{hi - 1} "
                f"({recs[det + 1][0]} us first non-zero, {seq[-1]} us last)")
        else:
            log(f"[18] {name}: zero/non-zero contract checked "
                f"(smp anchor count {len(smp)} — monotonic region skipped)")

    # [19] the F.11c i8042/serio/ps2 family (golden L338-L348
    # defconfig-class): the five family lines are INTERLEAVED in the
    # golden with other subsystems' announcements (rtc_cmos,
    # i801_smbus, device-mapper, hid — units not yet ported), while
    # the replacement emits them as the documented GAP REGION right
    # after the level-6 window ([16]'s tail). Contract (gap-region,
    # NOT a contiguous-window compare): each family line present
    # EXACTLY once on BOTH sides and byte-identical after the
    # timestamp strip; the five occurrences' relative order identical
    # across the sides (self-validated on the golden); and the
    # input-numbering gap: NO line names `/input/input2` — the
    # golden's input2 index is consumed by atkbd's doomed AUX-port
    # attempt (ps2_is_keyboard_id rejects the mouse answer, no device
    # registers), so a replacement input2 means the keyboard/mouse
    # numbering diverged.
    if bounds["golden"] is not None and bounds["replacement"] is not None:
        fam = [
            b"i8042: PNP: PS/2 Controller [PNP0303:KBD,PNP0f13:MOU]"
            b" at 0x60,0x64 irq 1,12",
            b"serio: i8042 KBD port at 0x60,0x64 irq 1",
            b"serio: i8042 AUX port at 0x60,0x64 irq 12",
            b"input: AT Translated Set 2 keyboard as"
            b" /devices/platform/i8042/serio0/input/input1",
            b"input: ImExPS/2 Generic Explorer Mouse as"
            b" /devices/platform/i8042/serio1/input/input3",
        ]
        gi, ri = [], []
        for line in fam:
            gk = [i for i, m in enumerate(golden) if m == line]
            rk = [i for i, m in enumerate(repl) if m == line]
            if len(gk) != 1 or len(rk) != 1:
                fails.append(
                    f"[19] {line!r}: golden x{len(gk)}, "
                    f"replacement x{len(rk)}"
                )
            else:
                gi.append(gk[0])
                ri.append(rk[0])
        if len(gi) == len(fam):
            if gi != sorted(gi) or ri != sorted(ri):
                fails.append(
                    f"[19] family order broken (golden {gi}, "
                    f"replacement {ri})"
                )
            else:
                log("[19] all 5 i8042-family lines byte-identical, "
                    "in order (gap region after the level-6 window)")
        for name, msgs in (("golden", golden), ("replacement", repl)):
            bad = [m for m in msgs if b"/input/input2" in m]
            if bad:
                fails.append(f"[19] {name}: input2 appears ({bad[0]!r})")

    verdict = "DIFF-PASS" if not fails else "DIFF-FAIL"
    for f_ in fails:
        log("FAIL " + f_)
    log(f"VERDICT: {verdict} ({len(fails)} hard-check failure(s); "
        f"window [{args.golden} | {args.replacement}])")

    if args.report:
        with open(args.report, "w") as f:
            f.write("\n".join(out) + "\n")

    return 0 if not fails else 1


if __name__ == "__main__":
    sys.exit(main())
