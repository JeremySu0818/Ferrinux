#!/usr/bin/env python3
"""Convert a differential DUMP from the slub-init oracle/mirror
record stream (the O/Q/V/L/N/Z/S grammar + the smp additions
P/U/T + the offline additions D/R/W + the reclaim addition X + the
irq-row additions the J/W free echoes, the Y/M op echoes and the
4-token D deferred_percpu_work record —
tools/oracle/slub-init/oracle_main.c) into the JSONL observations the context
verifier compares (tools/tests/context.py observations(): one object
per input, exactly {"input","internal","external"}, internal.path =
the ordered measured records INCLUDING the failed transitions).

X reports dispatched callbacks or -1 for a blocked wait. W identifies survivors.

The INPUT is the scenario identity (the S record name + family from
the corpus file); the dump blocks appear in corpus order (K Q-records
for K S-records — the count is a fail-loud drift gate).

  internal.path  — the per-scenario state records (Q/V/L/N/S/W) in
                   dump order + the E (expected-NULL alloc)
                   transitions — the allocator's internal state after
                   the scenario, measured through the oracle/mirror
                   dump surfaces.
                   The S record (M-B.23 smp) carries the per-cache
                   sheaf sizes + barn queues — the lock-contention
                   route witness (a declined trylock leaves the sheaf
                   untouched while the slow path serves the op).
                   The W record (M-B.24 offline) is the pending RCU
                   FIFO — the drain's handoff order (the
                   slub_cpu_dead registry walk, newest-first).
  external       — the consumer-visible op results: the O records
                   (alloc/free object identities, the -1 exhaustion
                   NULL) + the Z records (ksize answers) + the P/U/T
                   lock pre-hold / release / cpu-switch echoes + the
                   D (cpuhp DEAD drain) / R (rcu_free promotion)
                   echoes.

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
    """One Q/V/L/N/S dump line → a typed event dict (field names from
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
    if kind == "S":  # <name> (<main> <spare>)×NR_CPU_IDS <nr_full> <nr_empty> <partial>
        # M-B.23 smp — the per-cache sheaf/barn state (sizes -1 = the
        # NULL pointer; the per-(cache,cpu) slot pairs in cpu order).
        toks = tok[2:]
        pairs = [int(t) for t in toks[:-3]]
        return {"rec": "S", "cache": tok[1], "sheaf_sizes": pairs,
                "nr_full": int(toks[-3]), "nr_empty": int(toks[-2]),
                "sheaf_partial": int(toks[-1])}
    if kind == "W":  # <cb> <name> <size|pfn>
        # M-B.24 offline — the pending RCU-work FIFO (the entry ORDER
        # is the slub_cpu_dead registry walk order, newest-first —
        # the walk-order witness; cb = nobarn|sheaf|slab).
        return {"rec": "W", "cb": tok[1], "cache": tok[2], "val": int(tok[3])}
    raise ValueError(f"unknown state record: {line!r}")


def op_record(line):
    """One O/Z/P/U/T line → (event, external) dicts. O <op> <name>
    <obj> (op A/F/E — E carries the -1 NULL sentinel); Z <name> <obj>
    <size>; P/U <name> <lock> (the smp pre-hold / release — the
    simulated holder the pin declines); T <cpu> (the current-cpu
    switch)."""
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
    if tok[0] in ("P", "U"):  # the lock pre-hold / release (smp)
        name, lock = tok[1], tok[2]
        return ({"rec": "op-" + tok[0], "cache": name, "lock": lock},
                {"op": tok[0], "cache": name, "lock": lock})
    if tok[0] == "T":  # the current-cpu switch (smp migration leg)
        cpu = int(tok[1])
        return {"rec": "op-T", "cpu": cpu}, {"op": "T", "cpu": cpu}
    if tok[0] == "D":  # two shapes sharing the letter (the S-record
        # precedent): the cpuhp DEAD callback echo (offline drain,
        # "D <cpu>") vs the M-B.37 deferred_percpu_work STATE record
        # "D <objects> <pending> <rcu_sheaves>" of the acting cpu.
        if len(tok) == 2:
            cpu = int(tok[1])
            return {"rec": "op-D", "cpu": cpu}, {"op": "D", "cpu": cpu}
        objs, pend, sheaves = int(tok[1]), int(tok[2]), int(tok[3])
        return ({"rec": "dpw", "objects": objs, "pending": pend,
                 "rcu_sheaves": sheaves},
                {"op": "D-state", "objects": objs, "pending": pend,
                 "rcu_sheaves": sheaves})
    if tok[0] == "Y":  # M-B.37 — the scripted irq state (the
        # irqs_disabled() source of the rcu_sheaves defer arm).
        irqs = int(tok[1])
        return {"rec": "op-Y", "irqs": irqs}, {"op": "Y", "irqs": irqs}
    if tok[0] == "M":  # M-B.37 — the irq_work DELIVERY: the echo
        # carries the per-queue lengths WALKED before the body (the
        # following D record carries the post-state).
        objs, sheaves = int(tok[1]), int(tok[2])
        return ({"rec": "op-M", "objs": objs, "sheaves": sheaves},
                {"op": "M", "objs": objs, "sheaves": sheaves})
    if tok[0] == "R":  # the rcu_free promotion seed (offline leg)
        name, cpu = tok[1], int(tok[2])
        return ({"rec": "op-R", "cache": name, "cpu": cpu},
                {"op": "R", "cache": name, "cpu": cpu})
    if tok[0] == "X":  # M-B.25 reclaim — the grace-period advance:
        # the dispatched-count snapshot echo (the queue behind it is
        # the next batch — the final W records carry its contents).
        n = int(tok[1])
        if n == -1:
            return {"rec": "op-X", "blocked": True}, {"op": "X", "blocked": True}
        if n < 0:
            raise ValueError(f"invalid dispatch count: {line!r}")
        return {"rec": "op-X", "dispatched": n}, {"op": "X", "dispatched": n}
    if tok[0] == "s":  # M-B.38 flush — the kmem_cache_shrink driver:
        # ret = the pin's "a node still holds slabs" leg; drained =
        # the online cpus the has_pcs_used gate did NOT skip (the
        # skip-decision witness, flush-recheck.md §4 P3).
        name, ret, drained = tok[1], int(tok[2]), int(tok[3])
        return ({"rec": "op-s", "cache": name, "ret": ret, "drained": drained},
                {"op": "s", "cache": name, "ret": ret, "drained": drained})
    if tok[0] == "r":  # M-B.38 flush — flush_all_rcu_sheaves: the
        # rcu_barrier dispatched total across the barrier window
        # (the following D record carries the post-barrier dpw).
        n = int(tok[1])
        return {"rec": "op-r", "dispatched": n}, {"op": "r", "dispatched": n}
    if tok[0] == "o":  # M-B.38 flush — the mem-offline sweep echo
        # (the callback's constant return; the state records carry
        # the sweep).
        ret = int(tok[1])
        return {"rec": "op-o", "ret": ret}, {"op": "o", "ret": ret}
    raise ValueError(f"unknown op record: {line!r}")


def main():
    scen_path, dump_path, out_path = sys.argv[1:4]
    cases = parse_scenarios(scen_path)
    with open(dump_path) as f:
        lines = [ln.rstrip("\n") for ln in f if ln.strip()]

    # the block walk: scenario k's dump = its op lines THEN
    # its state records (Q,V,L,N,S,W); a new block starts at the first
    # op line seen after the previous block's state records.
    # M-B.37 adds the Y/M op echoes + the 4-token D state record
    # (op-stream letters; the 2-token D stays the cpuhp DEAD echo).
    # M-B.38 adds the LOWERCASE s/r/o op echoes (the shrink/flush
    # family — case-distinct from the S/W state records).
    blocks = [{"ops": [], "state": []} for _ in cases]
    k, seen_state = 0, False
    for ln in lines:
        if ln[0] in "OZPUTDRXYMsro":
            if seen_state:
                k += 1
                seen_state = False
            if k >= len(blocks):
                raise ValueError(f"dump has more scenarios than the corpus "
                                 f"({len(cases)}): {ln!r}")
            blocks[k]["ops"].append(ln)
        elif ln[0] in "QVLNSW":
            blocks[k]["state"].append(ln)
            seen_state = True
        else:
            raise ValueError(f"unknown record: {ln!r}")
    if k + 1 != len(cases):
        raise ValueError(f"dump has {k + 1} scenarios, corpus has {len(cases)}")

    with open(out_path, "w") as out:
        for (name, family), blk in zip(cases, blocks):
            if sum(ln.startswith("Q ") for ln in blk["state"]) != 1:
                raise ValueError(f"scenario {name}: missing or duplicate Q")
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
