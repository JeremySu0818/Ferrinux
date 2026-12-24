#!/usr/bin/env python3
"""Convert a backing-corpus differential DUMP (the oracle/mirror
record stream — the O/Q/V/L/N/Z grammar, tools/oracle/slub-init/
oracle_main.c) into the JSONL observations the context verifier
compares (tools/tests/context.py observations(): one object per
input, exactly {"input","internal","external"}, internal.path = the
ordered measured records INCLUDING the failed transitions).

The INPUT is the scenario identity (the S record name + family from
the corpus file); the dump blocks appear in corpus order (K Q-records
for K S-records — the count is a fail-loud drift gate).

  internal.path  — the per-scenario state records (Q/V/L/N) in dump
                   order + the E (expected-NULL alloc) transitions —
                   the allocator's internal state after the scenario,
                   measured through the oracle/mirror dump surfaces.
  external       — the consumer-visible op results: the O records
                   (alloc/free object identities, the -1 exhaustion
                   NULL) + the Z records (ksize answers).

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


def state_record(line):
    """One Q/V/L/N dump line → a typed event dict (field names from
    the dump grammar comment in oracle_main.c)."""
    tok = line.split()
    kind = tok[0]
    if kind == "Q":  # <slabs> <o0_left> <o1_left>
        return {"rec": "Q", "slabs": int(tok[1]), "o0_left": int(tok[2]),
                "o1_left": int(tok[3])}
    if kind == "V":  # <unreclaimable> <reclaimable>
        return {"rec": "V", "unreclaimable": int(tok[1]),
                "reclaimable": int(tok[2])}
    if kind == "L":  # <pfn> <order> <objects> <inuse> <on_partial> <name> <head>
        return {"rec": "L", "pfn": int(tok[1]), "order": int(tok[2]),
                "objects": int(tok[3]), "inuse": int(tok[4]),
                "on_partial": int(tok[5]), "cache": tok[6],
                "freelist_head": int(tok[7])}
    if kind == "N":  # <name> <nr_partial> <nr_slabs> <total_objects> <pfn>...
        return {"rec": "N", "cache": tok[1], "nr_partial": int(tok[2]),
                "nr_slabs": int(tok[3]), "total_objects": int(tok[4]),
                "partial_pfns": [int(p) for p in tok[5:]]}
    raise ValueError(f"unknown state record: {line!r}")


def op_record(line):
    """One O/Z line → (event, external) dicts. O <op> <name> <obj>
    (op A/F/E — E carries the -1 NULL sentinel); Z <name> <obj>
    <size>."""
    tok = line.split()
    if tok[0] == "O":
        op, name, obj = tok[1], tok[2], int(tok[3])
        external = {"op": op, "cache": name, "obj": obj}
        internal = ({"rec": "alloc-fail", "cache": name} if op == "E"
                    else {"rec": "op-" + op, "cache": name, "obj": obj})
        return internal, external
    if tok[0] == "Z":  # ksize answer (the consumer-visible size)
        name, obj, size = tok[1], int(tok[2]), int(tok[3])
        return ({"rec": "op-Z", "cache": name, "obj": obj},
                {"op": "Z", "cache": name, "obj": obj, "ksize": size})
    raise ValueError(f"unknown op record: {line!r}")


def main():
    scen_path, dump_path, out_path = sys.argv[1:4]
    cases = parse_scenarios(scen_path)
    with open(dump_path) as f:
        lines = [ln.rstrip("\n") for ln in f if ln.strip()]

    # the block walk: scenario k's dump = its O/Z lines THEN its state
    # records (Q,V,L,N); a new block starts at the first O/Z line seen
    # after the previous block's state records.
    blocks = [{"ops": [], "state": []} for _ in cases]
    k, seen_state = 0, False
    for ln in lines:
        if ln[0] in "OZ":
            if seen_state:
                k += 1
                seen_state = False
            if k >= len(blocks):
                raise ValueError(f"dump has more scenarios than the corpus "
                                 f"({len(cases)}): {ln!r}")
            blocks[k]["ops"].append(ln)
        elif ln[0] in "QVLN":
            blocks[k]["state"].append(ln)
            seen_state = True
        else:
            raise ValueError(f"unknown record: {ln!r}")
    if k + 1 != len(cases):
        raise ValueError(f"dump has {k + 1} scenarios, corpus has {len(cases)}")

    with open(out_path, "w") as out:
        for (name, family), blk in zip(cases, blocks):
            events, external_ops = [], []
            for ln in blk["ops"]:
                internal, external = op_record(ln)
                events.append(internal)
                external_ops.append(external)
            for ln in blk["state"]:
                events.append(state_record(ln))
            if not events or not external_ops:
                raise ValueError(f"scenario {name}: empty internal/external")
            out.write(json.dumps({
                "input": {"scenario": name, "family": family},
                "internal": {"path": events},
                "external": {"ops": external_ops},
            }, allow_nan=False) + "\n")
    print(f"observations: {len(cases)} scenarios -> {out_path}")


if __name__ == "__main__":
    main()
