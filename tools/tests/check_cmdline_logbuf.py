#!/usr/bin/env python3
"""M-B.27/M-B.28 content-parity checker: the setup_percpu announce +
(the M-B.28 line's producer MIGRATED 2026-12-20 to the functional
F.17a setup_per_cpu_areas era — live nr_cpu_ids/nr_node_ids state,
docs/design/f17a-setup-percpu.md; the anchor contract below is
unchanged and unweakened) the "Kernel command line:" echo + the
printk log-buffer stats
the "Kernel command line:" echo + the printk log-buffer stats line
(golden L93-L96; design note docs/design/boot-mid-window-slice.md §8
and §9).

These two lines sit BEFORE the SLUB->Memory window the
check_rcu_window.py checker covers and BEFORE ... they are emitted by
mb27_cmdline_logbuf inside the ferrinux.meminfo flag gate; the golden
side is the reference boot log. Equivalence policy (documented):

  [1] "Kernel command line: <cmdline>": EXACTLY one on each side. The
      replacement's token sequence must be the golden's tokens
      (position-for-position, byte-identical) PLUS trailing tokens
      that start with "ferrinux." (the slice's OWN instrumentation
      flags appended by the boot runner — the echo MECHANISM is
      modeled; the extra bytes are ours, not a behavioral difference).
      Any other deviation is a hard failure.
  [2] "printk: log buffer data + meta data: ...": EXACTLY one on each
      side; BYTE-IDENTICAL after the timestamp prefix.
  [3] (M-B.28 scope extension, design §9) "setup_percpu: NR_CPUS:..."
      announce: EXACTLY one on each side; BYTE-IDENTICAL after the
      timestamp prefix. The golden's "percpu: Embedded ..." line
      between [3] and [1] is the documented image-specific deferral
      and is NOT compared (anchor-based, not adjacency-based).

Verdict: DIFF-PASS iff all hard checks pass; exit 0.
"""

import argparse
import re
import sys

PREFIX_RE = re.compile(r"^\[\s*\d+\.\d+\] ")

CMDLINE_PREFIX = b"Kernel command line: "
LOGBUF_PREFIX = b"printk: log buffer data + meta data: "
SETUP_PREFIX = b"setup_percpu: "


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
                continue
            msgs.append(line.encode("latin-1"))
    return msgs


def find_unique(msgs, prefix):
    return [i for i, m in enumerate(msgs) if m.startswith(prefix)]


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

    # --- [1] the command-line echo.
    gi = find_unique(golden, CMDLINE_PREFIX)
    ri = find_unique(repl, CMDLINE_PREFIX)
    if len(gi) != 1:
        fails.append(f"[1] golden: expected exactly 1 command-line echo, found {len(gi)}")
    if len(ri) != 1:
        fails.append(f"[1] replacement: expected exactly 1 command-line echo, found {len(ri)}")
    if len(gi) == 1 and len(ri) == 1:
        g_tokens = golden[gi[0]][len(CMDLINE_PREFIX):].split(b" ")
        r_all = repl[ri[0]][len(CMDLINE_PREFIX):].split(b" ")
        g_tokens = [t for t in g_tokens if t]
        r_tokens = [t for t in r_all if t]
        ok = len(r_tokens) >= len(g_tokens)
        if ok:
            for k in range(len(g_tokens)):
                if g_tokens[k] != r_tokens[k]:
                    ok = False
                    break
        extra = r_tokens[len(g_tokens):] if ok else r_tokens
        bad = [t for t in extra if not t.startswith(b"ferrinux.")]
        if not ok:
            fails.append(
                f"[1] golden cmdline tokens {g_tokens!r} are not the "
                f"replacement's exact prefix: {r_tokens!r}"
            )
        elif bad:
            fails.append(
                f"[1] replacement carries non-ferrinux extra cmdline "
                f"tokens: {bad!r}"
            )
        else:
            log(f"[1] cmdline echo: golden tokens {g_tokens!r} matched; "
                f"replacement extras {extra!r} (instrumentation only)")

    # --- [2] the log-buffer stats.
    gi = find_unique(golden, LOGBUF_PREFIX)
    ri = find_unique(repl, LOGBUF_PREFIX)
    if len(gi) != 1:
        fails.append(f"[2] golden: expected exactly 1 log-buffer stats line, found {len(gi)}")
    if len(ri) != 1:
        fails.append(f"[2] replacement: expected exactly 1 log-buffer stats line, found {len(ri)}")
    if len(gi) == 1 and len(ri) == 1:
        if golden[gi[0]] == repl[ri[0]]:
            log(f"[2] log-buffer stats byte-identical: {golden[gi[0]]!r}")
        else:
            fails.append(
                f"[2] golden {golden[gi[0]]!r} != replacement {repl[ri[0]]!r}"
            )

    # --- [3] the setup_percpu announce (M-B.28).
    gi = find_unique(golden, SETUP_PREFIX)
    ri = find_unique(repl, SETUP_PREFIX)
    if len(gi) != 1:
        fails.append(f"[3] golden: expected exactly 1 setup_percpu announce, found {len(gi)}")
    if len(ri) != 1:
        fails.append(f"[3] replacement: expected exactly 1 setup_percpu announce, found {len(ri)}")
    if len(gi) == 1 and len(ri) == 1:
        if golden[gi[0]] == repl[ri[0]]:
            log(f"[3] setup_percpu announce byte-identical: {golden[gi[0]]!r}")
        else:
            fails.append(
                f"[3] golden {golden[gi[0]]!r} != replacement {repl[ri[0]]!r}"
            )
        # The announce must PRECEDE the cmdline echo in each log (the
        # golden's relative order — guards accidental payload
        # placement drift).
        ci_r = find_unique(repl, CMDLINE_PREFIX)
        ci_g = find_unique(golden, CMDLINE_PREFIX)
        if len(ci_r) == 1 and ri[0] >= ci_r[0]:
            fails.append(
                f"[3] replacement setup_percpu at {ri[0]} does not precede "
                f"the cmdline echo at {ci_r[0]}"
            )
        if len(ci_g) == 1 and gi[0] >= ci_g[0]:
            fails.append(
                f"[3] golden setup_percpu at {gi[0]} does not precede the "
                f"cmdline echo at {ci_g[0]} (fixture drift?)"
            )

    verdict = "DIFF-PASS" if not fails else "DIFF-FAIL"
    for f in fails:
        log("FAIL " + f)
    log(f"VERDICT: {verdict} ({len(fails)} hard-check failure(s); "
        f"[{args.golden} | {args.replacement}])")
    if args.report:
        with open(args.report, "w") as f:
            f.write("\n".join(out) + "\n")
    return 0 if not fails else 1


if __name__ == "__main__":
    sys.exit(main())
