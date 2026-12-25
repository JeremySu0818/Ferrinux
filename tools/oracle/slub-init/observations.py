#!/usr/bin/env python3
"""Convert a slub-init oracle/mirror DUMP (tools/oracle/slub-init/
oracle_main.c record stream: the per-op O (alloc/free echo <op>
<name> <obj>, E carries -1) and Z (ksize) lines, then the per-scenario
state dump — Q (the one global slab count line, EXACTLY one per
scenario — the block anchor; verified 22/22), V (the vmstat counters),
L (every slab: pfn/order/objects/inuse/on_partial/name/head), N (the
partial-list walk per cache), S (the per-cache sheaf/barn state)) into
the JSONL observations the context verifier compares
(tools/tests/context.py observations(): one object per input, exactly
{"input","internal","external"}).

The dump carries NO scenario markers (unlike the rcu corpora), so the
blocks are the Q-anchored state dumps in corpus order; a scenario's
O/Z op echoes precede its Q line. Scenarios whose op is the CACHE
CREATE itself (the create/verify families) emit no O/Z lines — their
consumer-visible outcome IS the registry/state walk (the N records),
which serves as their external echo.

The DISCARD row's claim (__slab_free, barn flush, flagged and plain
caches, page reuse and counters through actual callers) is carried by
the O (free ops) + L (page/slab state incl. the freelist heads) + N
(page reuse through the partial lists) + V (counters) + S (barn flush)
records of every free-leg scenario.

usage: observations.py <scenarios.txt> <dump.txt> <out.jsonl>
"""
import json
import sys


def parse_scenarios(path):
    cases = []
    with open(path) as f:
        for line in f:
            if line.startswith("S "):
                parts = line[2:].rstrip("\n").split(" ", 1)
                cases.append((parts[0], parts[1] if len(parts) > 1 else ""))
    return cases


def typed(tok):
    try:
        return int(tok, 10)
    except ValueError:
        return tok


def event(line):
    tok = line.split()
    if tok[0] not in ("O", "Z", "Q", "V", "L", "N", "S"):
        raise ValueError(f"unknown record: {line!r}")
    return {"rec": tok[0], "args": [typed(t) for t in tok[1:]]}


def main():
    scen_path, dump_path, out_path = sys.argv[1:4]
    cases = parse_scenarios(scen_path)
    with open(dump_path) as f:
        lines = [ln.rstrip("\n") for ln in f if ln.strip()]

    # Block walk: every scenario's dump block STARTS at its single Q
    # line; the block's O/Z op echoes precede the Q.
    blocks, pend_ops = [], []
    for ln in lines:
        if ln[0] in "OZ":
            pend_ops.append(ln)
        elif ln[0] == "Q":
            blocks.append({"ops": pend_ops, "state": [ln]})
            pend_ops = []
        else:
            if not blocks:
                raise ValueError(f"record before the first Q: {ln!r}")
            blocks[-1]["state"].append(ln)
    if pend_ops:
        raise ValueError("op echoes after the last Q (truncated dump)")
    if len(blocks) != len(cases):
        raise ValueError(f"dump has {len(blocks)} Q-anchored blocks, "
                         f"corpus has {len(cases)} scenarios")

    with open(out_path, "w") as out:
        for (name, family), blk in zip(cases, blocks):
            events = [event(ln) for ln in blk["ops"] + blk["state"]]
            external = [e for e in events if e["rec"] in ("O", "Z")]
            if not external:
                # a create/verify scenario: the registry walk IS the
                # observable create outcome.
                external = [e for e in events if e["rec"] == "N"]
            if not events or not external:
                raise ValueError(f"scenario {name}: empty internal/external")
            out.write(json.dumps({
                "input": {"scenario": name, "family": family},
                "internal": {"path": events},
                "external": {"ops": external},
            }, allow_nan=False) + "\n")
    print(f"observations: {len(cases)} scenarios -> {out_path}")


if __name__ == "__main__":
    main()
