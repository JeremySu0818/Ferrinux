# M-B.21c — the RCU callback-slice oracle differential

The C-oracle differential for the Rust RCU callback-queuing mirror
(`kernel/rcu/`, M-B.21a–21c; design `docs/design/rcu-callback-slice.md`):
the frozen baseline `kernel/rcu/rcu_segcblist.c` +
`include/linux/rcu_segcblist.h` + `kernel/rcu/rcu_segcblist.h`
(whole-file, `#include` lines stripped) + the `kernel/rcu/tree.c`
enqueue set (`__call_rcu_common` (backfunc), `call_rcu_core`,
`call_rcu`, `rcutree_enqueue` span (rcu_ret dirty-tracking +
segblist enqueue), `check_cb_ovld{,_locked}`, `rcu_gp_in_progress`,
`poll_state_synchronize_rcu` pair, `rcu_rdp_is_offloaded` (#else
CONFIG_RCU_NOCB_CPU=n branch), `rcu_async_should_hurry`,
`debug_rcu_head_queue`) + the `rcu_segcblist` layout/constants/flags +
`rcu_seq_*`/`rcu_gp_seq` arithmetic + `struct callback_head` —
compiled verbatim on the host against a minimal environment model and
driven through the SAME concrete scenario corpus as the Rust mirror.

## Determinism model (why a single-threaded byte-diff is exact here)

The slice under test is the PER-CPU callback list + the enqueue path —
all of it runs under `local_irq_save` in the baseline with exactly one
mutator, so the host replay needs no virtual cpus: the harness pins
`g_caller_irqs` per op, `this_cpu_ptr ≡ &g_rcu_data`, and every op is
followed by an `O`/`K` state dump both sides must agree on byte-for-
byte. `run.sh` re-runs BOTH sides ×8 and asserts bit-identical repeats.

The GP machinery the enqueue path can KICK (`note_gp_changes`,
`rcu_accelerate_cbs_unlocked`, `invoke_rcu_core`,
`rcu_force_quiescent_state`, `call_rcu_nocb`) is the design §3 seam:
harness counters, dumped and compared — the reference config's
qhimark = 10000 means the corpus never fires the kick except in the
synthetic `W <negative qlen>` guard scenarios. GP *timing* is out of
model by construction (design §3): `rcu_segcblist_advance` takes the
GP poll state as INJECTED data (the `A <root> <exp>` op mirrors
`poll_state_synchronize_rcu_full` + `rcu_seq_done_exact` — including
the ≥2·RCU_SEQ_GP guard-band "reads completed" quirk the frozen C has).

## Corpus grammar (scenarios.txt; fuzz blocks expanded concretely by
generate_oracle.py from pinned seeds, so both sides replay the same
text — no runtime-dependent corpus)

    N            rcu_segcblist_init
    X            rcu_segcblist_disable            (both WARN sites fire)
    W <qlen>     rdp.qlen_last_fqs_check = qlen   (synthetic kick-guard knob)
    E <id>       call_rcu(head[id], id&1 ? cb_b : cb_a), irqs ON
    I <id>       call_rcu(...), irqs OFF          (the tree.c:3072 gate)
    U <id>       call_rcu(head[id], NULL)         (WARN_ON_ONCE(!func); no enqueue)
    T <id>       rcu_segcblist_entrain
    A <root> <exp>  advance with the injected GpPollState
    C <norm> [exp]  accelerate (exp defaults RCU_GET_STATE_NOT_TRACKED)
    M            CPU-hotplug merge sweep (init fresh; merge both ways)

Every op line emits: `O <i> <op> <n_cbs> <seglen0..3> <enabled>
<tail0..3 as chain positions> <gp_seq[1].norm> <gp_seq[2].norm>
<retval> <note_gp counter> <warn counter>` and `K <chain dump>`
(`<id>:<fnid>` per head; fnid 0 = cb_a, 1 = cb_b, 2 = other/None;
`-` for the empty list).

WARN model: per-site ONCE statics persist globally across scenarios
while the harness counter resets per scenario — sites 0 =
`__call_rcu_common !func`, 1 = `disable !empty`, 2 = `disable n_cbs`;
the mirror interpreter (rust/kernel/rcu/tests/oracle_dump.rs) models the same
bitmask semantics.

## Files

- `generate_oracle.py` — extracts the 27 frozen fragments from the
  pinned tree (anchors + occurrence picks recorded in
  `out/provenance.json` with line ranges + sha256), validates the
  reference-config pins, expands the fuzz scenarios from pinned seeds
  into `out/corpus.txt`.
- `oracle_main.c` — the C environment model (structs, macros that
  DISCARD lockdep args, the seam stubs, the driver + dump grammar).
  Include order matters: layout types before env structs;
  `frag_call_rcu.h` AFTER `frag_call_rcu_common.h`.
- `scenarios.txt` — the staged corpus source (18 hand-written
  scenarios + 5 fuzz seed blocks; fuzz blocks must start `N` — the
  baseline assumes an inited cblist, a zeroed one NULL-derefs tails).
- `run.sh` — generate → gcc → oracle → Rust mirror (`cargo test -p rcu
  --test oracle_dump` with FERRINUX_RCU_CORPUS/FERRINUX_RCU_DUMP) →
  ×8 determinism → byte-diff.

## Running

    tools/oracle/rcu/run.sh

Expected: `DIFF-PASS: 5830 dump lines identical (x8 repeats)` (23
scenarios, 2887 ops). Evidence: `docs/evidence/mb21c-rcu-oracle-20261217/`.
