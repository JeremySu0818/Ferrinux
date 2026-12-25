# irq row — kfree_nolock + deferred_percpu_work (M-B.37)

Historical evidence. [Reopened checks and current limits](../repair/README.md).

Register gate: "kfree_nolock and deferred_percpu_work. Connect
irq_work delivery, drain object and RCU queues, test requeue and
contention." Inputs reclaim + smp CLOSED (M-B.34, 92e231d). Scope,
contract and pre-recorded predictions P1-P8:
docs/design/irq-recheck.md (§1-§4); results §7 (geometry witness
capacity 28, the drain-order AUDIT FINDING + fix, the
`__kmalloc_nolock_noprof` fold, the retention deviation).

Differential: the C oracle (frozen slub.c extractions
`defer_free`/`kfree_nolock`/`__kfree_rcu_sheaf`/
`deferred_percpu_work_fn`/`rcu_free_sheaf` + the llist/irq_work/dpw
environment, tools/oracle/slub-init/oracle_main.c) vs the Rust
PRODUCTION mirror (rust/mm/slub/src/{defer,free,sheaf,slab}.rs) over
the 15-scenario corpus tools/oracle/reclaim/scenarios.txt — the six
`defer` scenarios (rd-nolock-fast, rd-defer-drain, rd-requeue,
rd-rcu-sheaf-callrcu, rd-rcu-sheaf-defer, rd-bootstrap-empty) are
this row's legs; the nine reclaim scenarios re-pass unchanged
(prefix byte-preserved at 7178 lines; slub-init 2583 unchanged).

Raw evidence (M-B.37 B, all at the staged snapshot of 871547c):
docs/evidence/irq/m37-dump-diff-b-20261225.log (P8 zero-diff +
witnesses), m37-probes-b-20261225.log (drain-FIFO DETECTED,
irqs-fork-swap DETECTED, always-queue VACUOUS-as-predicted, all
reverted byte-identical md5sum -c), m37-gates-b-20261225.log
(runners PASS, debug==release==C x2 corpora, first-9 prefix,
workspace 1806), m37-exercise-b-20261225.log (workspace gate exit
0, 1806). Closure verify (this revision, runner tools/oracle/
reclaim/run.sh widened for the ID at 58a04f2):
docs/evidence/irq/verify-irq-20261225.log. Unit pins for the
corpus-blind legs (was-empty-only queue, per-cpu slot isolation,
sheaves LIFO order, retention + re-arm, overflow bounds,
NULL/unknown-slab no-ops): rust/mm/slub/tests/defer_tests.rs (19).

Out of slice (recorded, not narrowed): obligations/2089 (batched
kvfree_call_rcu subsystem; the real irq_work machinery — the
delivery is the scripted M with the pin's queued-flag discipline;
the WARN_ONCE announcement). `deferred_work_barrier` is the flush
row's own input.

## Acceptance irq

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision 58a04f21ab1dbfb776540a078a1ae2ba9dc59f2b
Command tools/oracle/reclaim/run.sh
Log docs/evidence/irq/verify-irq-20261225.log
Gaps none

Upstream mm/slub.c:6509-6555 deferred_percpu_work_fn
Implementation rust/mm/slub/src/defer.rs:242-288 run_deferred_work
Consumer rust/mm/slub/src/free.rs:306-425 __kfree_rcu_sheaf

Configuration single-cpu scripted model, FERRINUX_SLUBINIT corpus
mode over tools/oracle/reclaim/scenarios.txt (15 scenarios; the six
`defer` tag rows carry the acting-cpu irq state scripted by Y, the
dpw D record per J/W/M op, the M delivery gated by the queued
flag); cache dfr460 size 460 flags 0 (NOT a kmalloc bucket), 8
objects/order-0, sheaf capacity 28, min_partial 3.

Counterexample the pre-existing production drift: del_all drained
the objects queue FIFO (oldest-first) while the pin's llist head is
the most-recent deferral (slub.c:6521-6522 llist_del_all order);
a FIFO mutant diverges the rd-defer-drain L-line freelist-head
index on slab 3204 (head 4 true vs 5 mutant) — probe DETECTED, the
fix landed with the mirror (design §7). The irqs-fork arm swap
diverges 8 lines across BOTH rcu-sheaf scenarios (probe 2
DETECTED); the always-queue mutant is corpus-blind AS PRE-PREDICTED
(the pending flag is already set) and stays unit-pinned (probe 3
VACUOUS, defer_tests was-empty returns).

Failure queue overflow is fail-loud (SlabError::
DeferredQueueOverflow / SheafDeferQueueOverflow, unit-pinned); a
sheaves-leg call_rcu Err RETAINS the entry and RE-ARMS pending
(the pin's infallible-call_rcu discipline, documented deviation,
retention_on_rcu_queue_overflow + requeue_after_delivery pins); the
corpus W `fail:` path is FATAL (the pin's fallback is the dead
batched-kvfree leg, obligations/2089); kfree_nolock's NULL and
virt_to_slab-miss legs return without freeing (unit-pinned).

Internal the per-op D records (objects/pending/rcu_sheaves walk
lengths of the acting cpu's deferred_percpu_work), Q/V/L/N/S state
records (the M-delivery moves the L-line freelist heads and the N
partial lists — the drain-then-free split), the X dispatch counts
and the S barn records (the call_rcu(rcu_free_sheaf) barn FULL
put) — identical in the JSONL observations (verify exit 0).

External the O echoes (J/W free addresses, A re-earnings — the
rd-defer-drain trailing A pops a FRESH third-slab pair, not the
deferred one), the D/Y/M op echoes and the X dispatch counts —
byte-identical between the oracle and the mirror dumps (8063
lines).

Constants SLAB_FREE_NOLOCK 0x01 / SLAB_FREE_DEFAULT 0x00
(mm/slab.h:27-28), to_alloc_flags / free_flags_allow_spinning
(mm/slab.h:30-46, verbatim), the blimit quantum (tree.c:417)
inherited from the reclaim corpus; DEFER_QUEUE_CAP 64 is the
bounded-llist model constant (the pin's llist is unbounded — the
corpus never reaches it; overflow behavior is a model limit,
fail-loud).

Result verify exit 0 at 58a04f2: the fifteen-scenario observation
sets byte-equal C-vs-mirror (15 scenarios, deferred_percpu_work
family); the four defer predictions P2/P4/P3 probe-resolved as
recorded; debug==release==C dumps on both slub corpora; workspace
1806 tests (defer_tests 19).
