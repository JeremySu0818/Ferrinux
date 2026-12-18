#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.24 window checker: the start_kernel mid-window emission.

The boot-protocol comparator (compare_boot.py) covers the EARLY protocol
block; check_meminfo.py the RAMDISK/Memory: content. The M-B.24 emission
(golden defconfig L104-L115 — "Dynamic Preempt:" through "clocksource:
jiffies:", the sched_init/rcu_init/init_IRQ/srcu_init/time_init announce
stretch; design docs/design/boot-mid-window-slice.md) is content-checked
here.

Equivalence policy (documented, per the slice's ts=0 record invariant —
the payload models no timekeeping, every record prints 0.000000):

  [1] Both logs contain the window: the consecutive protocol messages
      AFTER the "SLUB:" line and BEFORE the "Memory:" line. The
      REPLACEMENT window must be exactly the MODELED SEQUENCE (today 40
      lines: the golden L104-L115 twelve-line mid-window PLUS the
      M-B.25 pair L116-L117 — "Console: colour ..."/"printk: console
      [ttyS0] enabled" — PLUS the M-B.29 four-line window L118-L121
      (ACPI Core revision / clocksource hpet / APIC symmetric I/O /
      ..TIMER) PLUS the M-B.30 pair L124-L125 (Last level iTLB/dTLB
      entries) PLUS the M-B.32 five-line window L126-L130
      (mitigations attack vectors / Spectre V2 Retpolines / Spectre
      V1 / SpectreRSB RSB-filling / x87 FPU FXSAVE) PLUS the M-B.26
      seven-line window L131-L137
      (pid_max / SELinux / Disk quotas / Dquot-cache / Mount-cache /
      Mountpoint-cache / nullfs) PLUS the M-B.31 line L138 (smpboot
      CPU0) PLUS the M-B.25 SRCU pair L141-L142 PLUS the M-B.33
      five-line smpbringup window L143/L144-L146/L150 (Timer
      migration / smp Bringing up / smpboot Booting SMP configuration
      / .... node / smp Brought up);
      the remaining golden lines L122-L123/L139-L140 plus the
      calibrate_delay_direct drops + the "Total of ... BogoMIPS"
      line of the L143-L151 block are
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
      message bodies are significant and compared).
  [3] Cross-side invariants: the window-terminating "Memory:" line and
      window-introducing "SLUB:" line each present exactly once on both
      sides BEFORE comparison scope (guard against window drift).

Exit: 0 = all hard checks pass (VERDICT: DIFF-PASS), 1 = any failure,
2 = usage error.
"""

import argparse
import re
import sys

PREFIX_RE = re.compile(r"^\[\s*\d+\.\d+\] ")

MID_WINDOW_LEN = 12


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
            (b"rcu: Hierarchical SRCU", 2),
            (b"Timer migration: ", 1),
            (b"smp: Bringing up secondary CPUs", 1),
            (b"smpboot: x86: Booting SMP configuration:", 1),
            (b".... node", 1),
            (b"smp: Brought up", 1),
        ]
        last_anchor = MID_WINDOW_LEN - 1
        seq = list(mid)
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

        # [2] byte-identical, in order.
        if anchor_ok and len(r_window) == len(seq):
            mism = 0
            for i in range(len(seq)):
                if seq[i] != r_window[i]:
                    mism += 1
                    fails.append(
                        f"[2] window line {i}: golden {seq[i]!r} != "
                        f"replacement {r_window[i]!r}"
                    )
                else:
                    log(f"[2] line {i:2d}: OK  {seq[i]!r}")
            if mism == 0:
                log(f"[2] all {len(seq)} window messages byte-identical "
                    f"(tab bytes included)")

    # [4] the post-Memory initcalls window (M-B.34/M-B.35; design
    # §15/§16). The golden side: messages after "Memory:" up to the
    # end anchor "ACPI: 1 ACPI AML tables" (inclusive window end,
    # exclusive slice), assembled by the content anchors (the
    # 7 M-B.34 lines + the 9 M-B.35 device-probe lines; the deferred
    # lines — "PM: RTC time:", the "audit: type=2000" timestamp line
    # and the five mtrr: cross-CPU-MSR lines — are NOT anchored). The
    # replacement side: ALL protocol messages after "Memory:" (the
    # replacement emits nothing past the modeled sequence today —
    # this is the strict current-state invariant, to be extended as
    # later windows land).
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
            r2_window = [
                m for m in repl[bounds["replacement"][1] + 1:]
                if not m.startswith(b"FERRINUX")
            ]
            post_anchors = [
                (b"devtmpfs: initialized", 1),
                (b"posixtimers hash table entries: ", 1),
                (b"futex hash table entries: ", 1),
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
                    if seq2[i] != r2_window[i]:
                        mism2 += 1
                        fails.append(
                            f"[4] post-Memory line {i}: golden {seq2[i]!r} "
                            f"!= replacement {r2_window[i]!r}"
                        )
                if mism2 == 0:
                    log(f"[4] all {len(seq2)} post-Memory messages "
                        f"byte-identical (replacement tail == sequence)")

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
