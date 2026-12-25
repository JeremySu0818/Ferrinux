# The grace/reclaim/discard cycle closure (M-B.36)

Historical evidence. [Reopened checks and current limits](../repair/README.md).

All three register rows of the cycle carry landed rechecks
(grace: M-B.26..M-B.33; reclaim: M-B.34; discard: M-B.35) and every
edge direction has been exercised: grace's machine consumes the
closed smp/task rows and feeds both partners; reclaim's recheck ran
over the live grace machine; discard's recheck ran over the upgraded
queue machine (the mixed-kind quantum scenarios dispatch Slab and
SheafNoBarn entries through one quantum). The impact rechecks ran
after each input change (`python3 tools/tests/dependencies.py
discard|reclaim|grace`; `--reopen discard` wrote no change — every
consumer is itself an open recheck, nothing closed was invalidated).
Each row closes against a fresh `context.py --verify` run at
Revision 172ae88 below; the runners honor the observations contract
(tools commits 359d9bf + 172ae88). The historical per-unit evidence remains
linked from the register's prior cells (git history) and the
docs/evidence/grace/, docs/evidence/reclaim/ trees.

## Acceptance grace

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision 172ae8810eb0d92d738d5cdb45df856b30caa469
Command tools/oracle/rcu/run.sh
Log docs/evidence/grace-cycle/verify-grace-20261225.log
Gaps none

Upstream kernel/rcu/tree.c:2372-2427 rcu_report_qs_rnp
Implementation rust/kernel/rcu/src/gp.rs:1188-1240 report_qs_rnp
Consumer rust/kernel/rcu/src/gp.rs:1632-1710 force_qs_rnp

Configuration the four corpora of tools/oracle/rcu (legacy 23,
GP 20, xa 4, task 14 scenarios; dumps 8724/1386/740/1337 lines) over
the pinned config (CONFIG_XARRAY_MULTI, CONFIG_PREEMPT_RCU,
CONFIG_PREEMPT_COUNT — the frozen tree.c/tree_plugin.h fragments plus
the production rcu/task/xarray crates on the mirror side.
Counterexample the retired injected-progress model (pre-M-B.26): no
gp_seq pair, no FQS forcing; gp-fqs-*/gp-tick-* distinguish real
quiescence, task-block-spans-gp and slub-reader-gated-slab
distinguish a reader spanning enqueues (the blocked reader keeps the
GP open through cblist enqueues — the R/K records).
Failure the C harness fail-loud seams (exit 3, e.g. "F without a
GP") run inside every scenario; the Rust interpreters run
assert_seams_quiet; the verifier raises on any internal or external
observation disagreement.
Internal per-op GP-machine P lines, the callback-chain K walks
(incl. the xa_node n<id> heads), the G-4b V invoke traces, the xa T
tree walks and the task R rosters — identical C-vs-Rust for all 61
scenarios.
External the O echoes (xa operation return values with the
rcu_state/rnp gp_seq pair; the legacy post-op cblist counters) and
the task rosters — identical.
Constants blimit DEFAULT_RCU_BLIMIT=10 (tree.c:417), the quantum
divisor 7 (tree.c:438), NUM_CPUS=4, the callback pool 512 — all
match the pin (the runners cross-check FERRINUX_REFERENCE against the
reference tree).
Result verify exit 0: six-observation-set equality plus x8
determinism per corpus on both sides; dumps byte-identical to the
M-B.34 regression baselines.

## Acceptance reclaim

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision 172ae8810eb0d92d738d5cdb45df856b30caa469
Command tools/oracle/reclaim/run.sh
Log docs/evidence/grace-cycle/verify-reclaim-20261225.log
Gaps none

Upstream mm/slub.c:4130-4149 flush_rcu_sheaf
Implementation rust/mm/slub/src/rcu.rs:109-155 call_rcu
Consumer rust/mm/slub/src/flush.rs:46-101 pcs_flush_all

Configuration the 9-scenario corpus tools/oracle/reclaim/scenarios.txt
(rc-advance-nobarn, rc-bulk-defer-drain, rc-nested-advance,
rc-nested-drain, rc-advance-empty, rc-quantum-carry/edge/mixed/
interleave) drives the frozen slub.c sheaf/slab callback bodies and,
on the mirror, the PRODUCTION slub::rcu machine (stamped RcuQueue,
done_prefix, the blimit quantum, the per-kind dispatch arms).
Counterexample the retired injected-progress FIFO dispatches the
whole queue per advance — rc-quantum-carry predicts X 10/X 3/X 0 and
the full-drain model predicts X 13/X 0 (the first X line
discriminates; M-B.34 probes P-A/P-B/P-C all DETECTED,
docs/evidence/reclaim/m34-probes-20261225.log). The ownership legs
(overflow retention, callback-failure requeue, nested drain) keep
their unit pins (rcu_tests.rs, before-overflow-ownership.log lineage)
— the corpus cannot fake a rejected enqueue without the queue cap.
Failure enqueue rejection retains the sheaf/slab (flush.rs:80/91
restore; rc.rs requeue-after-failure docstring legs); the C harness
and the mirror both panic non-quietly on any seam violation.
Internal the Q/V/L/N/S/W state records per scenario plus the X
dispatched-count echoes — identical C-vs-Rust for all 9 scenarios
(including the 10-entry quantum batches with a kind transition
inside one batch).
External the O/Z op echoes and the X dispatch counts — identical.
Constants DEFAULT_RCU_BLIMIT=10 (tree.c:417), divisor 7
(tree.c:438), RCU_QUEUE_CAP=32 (harness and model both fail loud on
overflow), min_partial=200 for rcu120 as scripted.
Result verify exit 0; observations byte-identical; the register's
obligation legs (overflow/failure/requeue) stay unit-pinned and
re-passed inside the workspace run.

## Acceptance discard

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision 172ae8810eb0d92d738d5cdb45df856b30caa469
Command tools/oracle/slub-init/run.sh
Log docs/evidence/grace-cycle/verify-discard-20261225.log
Gaps none

Upstream mm/slub.c:3555-3580 free_slab
Implementation rust/mm/slub/src/slab.rs:1337-1360 free_slab
Consumer rust/mm/slub/src/rcu.rs:281-291 rcu_free_slab

Configuration the 22-scenario slub-init corpus (ic6, of1-of6, cm1,
cm2, vs1-vs8, vb1-vb3, vk1, vk2) drives kmem_cache_alloc/
kmem_cache_free through __slab_free, the sheaf/barn flush legs and
the per-cpu free paths for PLAIN and TYPESAFE_BY_RCU caches (filp,
bfilp, vk2); the mirror interprets through the production slub free
machine with the Q/N page witnesses, V counters and S sheaf/barn
records; the deferred-discard split itself (free_slab_deferred →
call_rcu vs inline) is additionally corpus-pinned by the reclaim
corpus's rc-bulk-defer-drain and the M-B.35 mixed-kind quantum
scenarios.
Counterexample the plain branch applied to a TYPESAFE cache frees
the slab before its GP (wrong V/Q/N witnesses — the discard_* units
discard_typesafe_last_free_queue_full_rejects_then_defers_once and
discard_plain_last_free_ignores_full_queue pin the split's capacity
legs); M-B.35's probes pinned the per-entry callback arms (P-A
wrong-arm panic, P-C big-batch kind shortcut VACUOUS pre-interleave
then DETECTED, docs/evidence/reclaim/m35-probes-20261225.log).
Failure a failed detach retains ownership (queue overflow rejects
with the sheaf/slab restored — unit-pinned); the harness O -1
exhaustion echo and the loud panics run on both sides.
Internal the Q/V/L/N/S per-scenario state records — identical
C-vs-Rust for all 22 scenarios (19 distinct outcome signatures).
External the O alloc/free echoes (incl. the -1 sentinel) and the Z
ksize answers — identical; the create-leg scenarios externalise
through the N registry walk (their operation IS the create).
Constants SLAB_TYPESAFE_BY_RCU semantics (slub.h), the min_partial
discard gate (free_to_partial_list tail leg, this pin), the
freeptr offsets 136/176 of filp/bfilp as created by the corpus —
match the pin's vfs_caches_init parameters.
Result verify exit 0; observations byte-identical; the M-B.35
recheck (mixed-kind quantum legs, production diff ZERO) plus the
historical free/shrink unit gates (after-discard-recheck-*.log
lineage, re-passed under M-B.33/34/35) discharge the row. The
shrink corpus leg through the offline caller is the flush row's own
gate (its register text), not a gap here.

## Acceptance task

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision 172ae8810eb0d92d738d5cdb45df856b30caa469
Command tools/oracle/rcu/run.sh
Log docs/evidence/grace-cycle/verify-task-20261225.log
Gaps none

Upstream kernel/rcu/tree_plugin.h:386-420 rcu_preempt_read_exit
Implementation rust/kernel/rcu/src/reader.rs:104-127 rcu_read_unlock
Consumer rust/kernel/task/src/lib.rs:357-364 rcu_read_unlock

Configuration the 14-scenario corpus-task grammar (nesting-balance,
nesting-unbalanced, cross-task, union-views, rest, task-block-basic/
spans-gp/order/twice/qsed-cpu, task-switch-no-block,
slub-slab-burst-quantum, slub-midgp-stamp-gate,
slub-reader-gated-slab): B task boot (GP boot model + 4-task pool,
current := slot 0), v/u = the FROZEN __rcu_read_lock/__rcu_read_-
unlock over the acting task, j switch, d the frozen depth_set with
the target swapped into current, p the union rcu_special.s script,
c the frozen rcu_note_context_switch; the C harness runs the frozen
tree_plugin.h reader pair (rcu_preempt_read_enter/exit/depth_set,
the rcupdate.h rcu_preempt_depth view), the mirror drives the
PRODUCTION task-crate entries through the rcu crate's reader legs.
Counterexample the retired single-reader env stub (pre-M-B.31)
collapses all tasks to one nesting cell — cross-task (a d write on
a non-current target) and the union-views 0x04030201 byte views
discriminate per-task storage; nesting-unbalanced pins the
UNCLAMPED negative nesting (the saturating_sub mutation was
VACUOUS — recorded, docs/design/task-rcu-state.md §5 R-2; the
clamp-at-0 probe was DETECTED). task-switch-no-block/task-block-
twice pin the current-identity legs; the M-B.32 probes
(HEAD/TAIL swap after the scenario fix, gp_tasks arm, blocked-bit)
all DETECTED.
Failure rcu_read_unlock_special runs the frozen M-B.32 leg over the
blocked family (the old g_special_calls/exit-3 seam retired); the
interpreters' assert_seams_quiet and the C exit-3 checks run every
scenario.
Internal the per-op R rosters (id, nesting, the union word, the
four u8 views, is-current, the blknode column) + the P machine line
+ the K chains + V invoke traces — identical C-vs-Rust for all 14
scenarios (verify embeds both observation sets).
External the per-op R roster echoes — identical.
Constants RCU_NEST_PMAX (INT_MAX/2, tree_plugin.h:387), this pin's
4-u8 union rcu_special.s layout (the byte views pinned by
union-views), NUM_CPUS=4, the 4-task pool.
Result verify exit 0 (FERRINUX_ID=task run, log records id: task);
corpus-task byte-identical to the M-B.34 regression baseline (1337
lines); the task Miri units stayed clean through M-B.32/33.
