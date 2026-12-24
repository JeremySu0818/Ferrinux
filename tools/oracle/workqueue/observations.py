#!/usr/bin/env python3
"""Convert a differential DUMP from the WORKERS oracle/mirror record
stream (the O/D/Q/P/S/R/B grammar — tools/oracle/workqueue/
oracle_main.c) into the JSONL observations the context verifier
compares (tools/tests/context.py observations(): one object per
input, exactly {"input","internal","external"}, internal.path = the
ordered measured records INCLUDING the failed/no-op transitions).

The INPUT is the scenario identity (the S record name from the corpus
file); the dump blocks appear in corpus order. The corpus drives the
scenario split: every non-comment corpus op that produces an O echo
(everything except M) matches the O records in order (fail-loud on
any drift: the op letter and its first argument must agree); the
state records (D/Q/P/S/R/B) between two echoes belong to the earlier
echo's scenario.

  internal.path — the per-scenario state records (D the work_data
                  decomposition per declared work, Q the pool
                  worklists FIFO, P the pwq accounting, S the
                  pool/worker bookkeeping, R the deferred-vfree
                  chains newest-first, B the release counters) in
                  dump order — the full internal state after every
                  transition.
  external      — the consumer-visible op results: the O records
                  (queue/cancel/flush/disable/enable returns, the
                  worker_run executed count, the vfree_atomic
                  first-add witness, the area/raw registrations).

usage: observations.py <scenarios.txt> <dump.txt> <out.jsonl>
"""
import json
import sys

# Corpus ops that echo an O record (M/S do not echo; S opens a new
# scenario).
ECHO_OPS = set("XQVWCDFENRA")

OP_FIELDS = {
    "Q": "queue_work",
    "V": "vfree_atomic",
    "W": "worker_run",
    "C": "cancel_work_sync",
    "F": "flush_work",
    "D": "disable_work",
    "E": "enable_work",
    "A": "declare_area",
    "N": "declare_raw",
    "X": "set_cpu",
    "R": "rearm_requeue",
}


def parse_scenarios(path):
    """(name, [op-lines]) per scenario; op-lines are the token lists
    of the echoing ops, in order."""
    cases = []  # (name, ops)
    with open(path) as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            toks = line.split()
            if toks[0] == "S":
                cases.append((toks[1] if len(toks) > 1 else "", []))
            elif toks[0] in ECHO_OPS:
                if not cases:
                    raise ValueError(f"op before any S: {line!r}")
                cases[-1][1].append(toks)
    return cases


def state_event(tok):
    kind = tok[0]
    if kind == "D":  # <work> <lo4> <form> ...
        return {"rec": "D", "work": tok[1], "lo4": tok[2], "rest": tok[3:]}
    if kind == "Q":  # <pool> <item>...
        return {"rec": "Q", "pool": int(tok[1]), "worklist": tok[2:]}
    if kind == "P":  # <pwq> <nif0> <na> <ref> <work_color> <flush_color>
        return {"rec": "P", "pwq": int(tok[1]), "nr_in_flight0": int(tok[2]),
                "nr_active": int(tok[3]), "refcnt": int(tok[4]),
                "work_color": int(tok[5]), "flush_color": int(tok[6])}
    if kind == "S":  # <pool> <nr_idle> <nr_running> <idle> <flags>
        return {"rec": "S", "pool": int(tok[1]), "nr_idle": int(tok[2]),
                "nr_running": int(tok[3]), "idle": int(tok[4]),
                "worker_flags": tok[5]}
    if kind == "R":  # <cpu> <area>...
        return {"rec": "R", "cpu": int(tok[1]), "chain": tok[2:]}
    if kind == "B":  # <freed_areas> <freed_pages> <nonexistent_warn>
        return {"rec": "B", "freed_areas": int(tok[1]),
                "freed_pages": int(tok[2]), "nonexistent_warn": int(tok[3])}
    raise ValueError(f"unknown state record: {' '.join(tok)!r}")


def main():
    scenarios_path, dump_path, out_path = sys.argv[1:4]
    cases = parse_scenarios(scenarios_path)
    with open(dump_path) as f:
        lines = [ln.strip() for ln in f if ln.strip()]

    # Walk the dump, assigning state records to scenarios via the O
    # echoes (echo i of the whole dump = echoing op i of the whole
    # corpus, scenarios in order).
    flat_ops = []
    for si, (_, ops) in enumerate(cases):
        for otoks in ops:
            flat_ops.append((si, otoks))

    objects = [{"input": {"scenario": name, "family": ""},
                "internal": {"path": []}, "external": {"ops": []}}
               for name, _ in cases]
    op_idx = 0
    cur = None  # scenario index of the open block
    for ln in lines:
        tok = ln.split()
        if tok[0] == "O":
            if op_idx >= len(flat_ops):
                raise ValueError(f"extra O echo: {ln!r}")
            si, otoks = flat_ops[op_idx]
            if tok[1] != otoks[0]:
                raise ValueError(f"echo/corpus op drift: {ln!r} vs {otoks}")
            ret = tok[-1]
            args = otoks[1:]
            objects[si]["external"]["ops"].append({
                "op": OP_FIELDS[otoks[0]], "args": args, "ret": ret,
            })
            op_idx += 1
            cur = si
            continue
        if cur is None:
            raise ValueError(f"state record before any op: {ln!r}")
        objects[cur]["internal"]["path"].append(state_event(tok))
    if op_idx != len(flat_ops):
        raise ValueError(f"O-echo drift: {op_idx} echoes, {len(flat_ops)} "
                         f"corpus ops")

    with open(out_path, "w") as f:
        for obj in objects:
            if (not obj["internal"]["path"]
                    or not obj["external"]["ops"]):
                raise ValueError(f"scenario {obj['input']['scenario']}: "
                                 "empty internal/external")
            f.write(json.dumps(obj, sort_keys=True, allow_nan=False) + "\n")
    print(f"observations: {len(objects)} scenarios -> {out_path}")


if __name__ == "__main__":
    main()
