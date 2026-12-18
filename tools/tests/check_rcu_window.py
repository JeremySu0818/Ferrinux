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
      REPLACEMENT window must be exactly 12 lines (all not-yet-emitted
      golden lines L116-L151 — console enable, VFS, smp bringup, ... —
      are RECORDED deferrals of later windows; see the design note).
  [2] The golden window's FIRST 12 lines must match the replacement
      window BYTE-IDENTICALLY in order, after stripping only the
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

WINDOW_LEN = 12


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

    if all(v is not None for v in bounds.values()) or (
        bounds["golden"] is not None and bounds["replacement"] is not None
    ):
        g_window = golden[bounds["golden"][0] + 1:bounds["golden"][1]]
        r_window = repl[bounds["replacement"][0] + 1:bounds["replacement"][1]]

        # [1] the replacement window is exactly 12 lines.
        if len(r_window) != WINDOW_LEN:
            fails.append(
                f"[1] replacement window has {len(r_window)} lines, "
                f"expected {WINDOW_LEN}"
            )
        log(f"[1] replacement window: {len(r_window)} line(s) "
            f"(expected {WINDOW_LEN})")
        if len(g_window) < WINDOW_LEN:
            fails.append(
                f"[1] golden window has only {len(g_window)} lines before "
                f"Memory: (expected >= {WINDOW_LEN})"
            )
        log(f"[1] golden window: {len(g_window)} line(s) between SLUB and Memory:")

        # [2] byte-identical first 12.
        if len(g_window) >= WINDOW_LEN and len(r_window) == WINDOW_LEN:
            mism = 0
            for i in range(WINDOW_LEN):
                if g_window[i] != r_window[i]:
                    mism += 1
                    fails.append(
                        f"[2] window line {i}: golden {g_window[i]!r} != "
                        f"replacement {r_window[i]!r}"
                    )
                else:
                    log(f"[2] line {i:2d}: OK  {g_window[i]!r}")
            if mism == 0:
                log(f"[2] all {WINDOW_LEN} window messages byte-identical "
                    f"(tab bytes included)")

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
