#!/usr/bin/env python3
"""Convert ONE corpus dump of the rcu-oracle harness
(tools/oracle/rcu/oracle_main.c + run.sh) into the JSONL observations
the context verifier compares (tools/tests/context.py observations():
one object per input, exactly {"input","internal","external"},
internal.path = the ordered measured records INCLUDING every op's
transition echo).

The dumps carry one block per scenario, opened by the echoed
`# scenario[-family] <name>` marker (the corpus comments are echoed
verbatim and skipped). Record grammar (per-op echoes unless noted):

  O  the operation echo — legacy/GP: <idx> <opchar> + the cpu0 cblist
     counters, segment counts and the gp_seq pair; xa: <idx> <op>
     ret <return> head <token> + the machine counters + the
     rcu_state/rnp gp_seq PAIR (the consumer-visible return of the
     xarray op). EXTERNAL.
  R  the M-B.31/M-B.32 per-task roster — id, nesting, the union
     rcu_special word, the four u8 views, is-current, the blknode
     column (n<slot> / -). EXTERNAL for the task grammar (the task
     ops have no other consumer-visible echo).
  K  the callback chain walk of cpu0's (or the active object's)
     cblist: " -" empty, else head-ordered "id:gp" pairs (n<id>:gp =
     an xa_node-embedded head, M-B.30).
  V  the G-4b invoke trace of the batch (trace_rcu_invoke_callback
     pairs "idx:fn", "-" none) — internal only.
  P  the GP machine line (gp_seq, gp_seq_needed, rnp flags/counters,
     the sw raise bit, seam counters — the per-op witness of REAL
     quiescence progress; emitted for GP/task grammars and legacy
     post-kick). Internal only.
  E  the xa entry walk (corpus-xa). Internal only.
  T  one line per node of the full xarray tree walk (node id, shift,
     slot counts, the slot tokens — N<id> nodes / . empty, corpus-xa).
     Internal only.

The INPUT is the scenario identity plus the corpus (the four corpora
concatenate into one observation set; case names repeat across
corpora). usage: observations.py <corpus-name> <scenarios.txt>
<dump.txt> <out.jsonl> (appends; truncate the output once per run).
"""
import json
import sys

EXTERNAL = {"O", "R"}  # per-grammar: O for legacy/GP/xa, R for task


def scenarios(path):
    """The `# scenario[-family] <name>` markers, in order."""
    out = []
    with open(path) as f:
        for line in f:
            tok = line.split()
            if len(tok) >= 3 and tok[0] == "#" and tok[1].startswith("scenario"):
                out.append((tok[1].removeprefix("scenario").removeprefix("-"),
                            tok[2]))
    return out


def typed(tok):
    try:
        return int(tok, 10)
    except ValueError:
        return tok


def event(line):
    tok = line.split()
    if not tok or line.startswith("#"):
        return None
    if tok[0] not in ("O", "R", "K", "V", "P", "E", "T"):
        raise ValueError(f"unknown record: {line!r}")
    return {"rec": tok[0], "args": [typed(t) for t in tok[1:]]}


def main():
    corpus, scen_path, dump_path, out_path = sys.argv[1:5]
    cases = scenarios(scen_path)
    with open(dump_path) as f:
        lines = [ln.rstrip("\n") for ln in f if ln.strip()]

    blocks = []
    for ln in lines:
        tok = ln.split()
        if len(tok) >= 3 and tok[0] == "#" and tok[1].startswith("scenario"):
            blocks.append({"name": tok[2], "family":
                           tok[1].removeprefix("scenario").removeprefix("-"),
                           "records": []})
        elif ln.startswith("#"):
            continue  # the echoed corpus comment
        else:
            if not blocks:
                raise ValueError(f"record before any scenario: {ln!r}")
            blocks[-1]["records"].append(ln)
    if [(b["family"], b["name"]) for b in blocks] != cases:
        raise ValueError(f"dump scenarios {len(blocks)} != corpus "
                         f"{len(cases)} (drift: {[b['name'] for b in blocks]} "
                         f"vs {[c[1] for c in cases]})")

    with open(out_path, "a") as out:
        for blk in blocks:
            events = [event(ln) for ln in blk["records"]]
            events = [e for e in events if e]
            external = [e for e in events if e["rec"] in EXTERNAL]
            # the roster R is only the task grammar's external echo; the
            # legacy/GP/xa grammars externalise the O echoes.
            if any(e["rec"] == "O" for e in external):
                external = [e for e in external if e["rec"] == "O"]
            if not events or not external:
                raise ValueError(f"scenario {blk['name']}: empty "
                                 f"internal/external")
            out.write(json.dumps({
                "input": {"corpus": corpus, "scenario": blk["name"],
                          "family": blk["family"]},
                "internal": {"path": events},
                "external": {"ops": external},
            }, allow_nan=False) + "\n")
    print(f"observations: {len(blocks)} scenarios ({corpus}) -> {out_path}")


if __name__ == "__main__":
    main()
