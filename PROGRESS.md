# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `irq`** (M-B.37 — the irq row recheck; the
grace/reclaim/discard/task cycle CLOSED behind it). M-B.30 (G-4d(i) of
docs/design/rcu-grace-slice.md §7) landed the xarray `call_rcu`
END-TO-END over the real GP machine: the xarray-under-test merged
INTO tools/oracle/rcu (13 fragments + gfp enumspan + FRAGMENT_PADS +
5 config pins + `-DCONFIG_XARRAY_MULTI=1`); the corpus-xa grammar is
lowercase xarray ops + `B <cap>` boot over the machine verbs; the K
record EXTENDS (xa_node heads print n<id>, pool heads unchanged) and
the O line carries the sw raise bit plus the rcu_state/rnp gp_seq
PAIR (the scripted collapse is retired IN THIS CORPUS — the
standalone tools/oracle/xarray/ oracle stays untouched, its 21410
lines re-verified byte-identical after the xarray-crate rcu_data
env grew to the g_rcu_cpus[] geometry). Rust mirror
rust/kernel/rcu/tests/oracle_dump_xa.rs drives the PRODUCTION xarray
over the machine globals (rcu crate + xarray crate dev-dep cycle).
Predictions verified: quantum R#1=10/R#2=3 of 13 frees with sw
0→1→0; the mid-GP erase is NOT DONE at its own GP's C (stamp 8 >
endval 4, first R frees only the pre-GP gen) and the mid-GP kick's
force_qs is skipped by the frozen first_pend_cb==head guard; G with
no producer is the pin's Spurious-wakeup bail (the drafted scenarios
carried that bug — scenarios-xa.txt records the FIRST-RUN CONFLICTS
& RESOLUTIONS R-1..R-4; the gp_seq pair never diverges at op
boundaries under the cpu0-kthread model). FIRST-RUN Rust-vs-C diff:
ZERO lines. Probes P-A cache-LIFO, P-B kick-guard off-by-one, P-C
K container_of all detected, reverted byte-identical (md5). Three
corpora byte-identical x8: 8724 legacy + 1386 GP + 740 corpus-xa;
41 rcu host tests, workspace 1784. M-B.31 (the `task`
row) landed the per-task PREEMPT_RCU reader state END-TO-END: the
C harness runs the frozen tree_plugin.h reader pair
(rcu_preempt_read_enter/exit/depth_set + __rcu_read_lock/
__rcu_read_unlock + the rcupdate.h:100 rcu_preempt_depth macro
REPLACING the old env-0 stub) over a 4-task pool
(`current` := g_task_pool slot 0 — legacy identity preserved, the
rcu_preempt_depth stub swap gated by the 8724/1386/740 byte
identity vs a HEAD-built binary); the corpus-task grammar is the
fourth in the same harness (B <n> task boot; v/u; j switch; d
frozen-setter-on-swapped-current; p union-word script; the R
roster + P rest-witness per op); the Rust mirror
rust/kernel/rcu/tests/oracle_dump_task.rs drives the task crate's
production entries through rcu::reader (RcuTaskState trait, the
M-B.26 precedent; union rcu_special is THIS pin's 4-u8 form).
Predictions P1-P5 verified (unclamped negative nesting; per-task
isolation incl. the non-current d swap; the 0x04030201 byte views
1/2/3/4; the seam stayed unreachable; every P line constant).
FIRST-RUN C-vs-Rust diff ZERO (162 lines; the one conflict was the
`# scenarios` comment tripping the strict interpreter marker —
R-1..R-3 in design §5). rcu_read_unlock_special (G-3) is a
fail-loud seam BOTH sides (g_special_calls/exit-3, reader panic).
Probes clamp-at-0 / union swap_bytes / d-ignores-target detected
(saturating_sub found VACUOUS — i32 saturates at MIN, §5 R-2),
reverted byte-identical. corpus-task 162 x8 identical; rcu host 42
+ task 5 units (Miri clean), workspace 1790. M-B.32 (the grace
row's G-2/G-3 blocked-reader machinery) STARTED: scope + pinned
contract (rcu_preempt_ctxt_queue decision table,
rcu_read_unlock_special/deferred_qs_irqrestore/report_unblock_qs_rnp
replacing the special+dqs+boost seams; grace-slice §7's G-2
sketch names do NOT exist in this pin — superseded) + corpus
grammar extension (c op, R blknode column, K record, E op) +
predictions P1-P5: docs/design/rcu-reader-block.md. Commit A (C side)
LANDED (this commit): 11 frozen fragments (ctxt_queue decision table,
note_context_switch, next_node_entry, deferred_qs_irqrestore,
unlock_needs_exp_handling, read_unlock_special occ 1,
report_unblock_qs_rnp, sync_exp_done, defer_qs consts+clear, the
!RCU_BOOST initiate_boost stub), the g_special_calls/g_boost/dqs
seams retired, live blkd_tasks + list ops, rdp.defer_qs_pending/
defer_qs_iw, rnp expmask/boost mirror fields, rcu_tasks_qs faithful
TASKS_RCU=y macro, -DCONFIG_PREEMPT_RCU=1 -DCONFIG_PREEMPT_COUNT=1
(pinned config), c <id> <preempt> <cpu> op; all four corpora
BYTE-IDENTICAL vs the HEAD-built binary (8724/1386/740/162,
x8+diff-PASS); C-only probes recorded in rcu-reader-block.md §3
(GP boot model QSes cpu0 at init — the reader blocks a GP only on
cpu1..3; gp_tasks arms 0->1, C gated, unblock -> report_qs_rsp
gp_flags |= FQS; boost leg old-exit3/new-exit0). Probe sensitivity
verified (activation-removal DETECTED, reverted). Commit B landed
(this commit): the corpus grammar extension (R blknode column,
K/V records, E op, SIX scenarios) + the full Rust mirror
together (gp.rs frozen blocked-family legs — ctxt_queue
decision table, note_context_switch, deferred_qs_irqrestore,
read_unlock_special, report_unblock_qs_rnp, the blkd list ops —
over the RCU-crate globals + the RcuBlockedTask contract; task
crate storage + impl + trait views; reader.rs special/dqs/boost
seam retirements; CONFIG_PREEMPT_COUNT const flip;
RcuData.defer_qs_pending; xarray globals re-exported;
oracle_dump_task interpreter rewritten). FIRST-RUN Rust-vs-C
diff ZERO; corpus-task 162→577→692 lines (prefix
byte-preserved, sixth scenario task-block-order added to close a
probe DETECTED-vacuity — P11 pins the decision-table HEAD/TAIL
arms); legacy trio byte-identical vs the Commit-A-era C dumps;
workspace 1791; task Miri clean; debug==release all four
corpora. Probes P-1 (HEAD/TAIL swap: VACUOUS first → scenario
added → DETECTED), P-2 (gp_tasks arm dropped: DETECTED 56),
P-3 (blocked-bit ignored: DETECTED 12) all reverted
byte-identical; a git-checkout probe-revert incident destroyed
and BYTE-IDENTICALLY RECOVERED gp.rs (session-storage edit
replay; md5 e1e5f770); the interpreters' Stacked-Borrows
global-accessor gap is PRE-EXISTING (M-B.30) and recorded as a
future raw-provenance hardening obligation. Full record:
docs/design/rcu-reader-block.md §5,
docs/evidence/grace/m32-blocked-readers-b-20261225.log. M-B.33
(the grace row's LAST input, G-4d(ii) the slub RcuQueue binding)
LANDED (this commit; scope docs/design/slub-rcuqueue-machine.md +
results §5). The pinned binding (slub.c:2713/:3070/:3090/:3566/
:4149 call_rcu: rcu_seq_snap stamp, GP kick, DONE-gated
rcu_do_batch blimit quanta) replaced the injected-progress FIFO
on BOTH model sides: RcuQueue entries now carry the AWAITED GP
(gp_open kick bookkeeping; the linked-slab leg stamps too) and
synchronize_rcu (and the shared C X stub) advance one generation
then dispatch only the DONE prefix in tree.c:417/438/2613-2615
quanta max(10, done>>7). Machine replay: three slub-* corpus-task
scenarios (burst quantum 10+10 with the raise bit 0->1->0;
mid-GP stamps; blocked reader x slab enqueues = the register's
reader-spanning-enqueue claim); corpus-task 692->1337, prefix
byte-preserved, FIRST-RUN diff ZERO; conflicts R-1 (segment
assignment: a fresh enqueue behind an occupied WAIT segment is
stamped GP3, not GP2 - caught by the machine, corrected
prediction, GP3 extension added) and R-2 (F-before-C co-gated the
blocked clause - reordered). Model-vs-machine parity:
HEAD-built-vs-upgraded C dumps BYTE-IDENTICAL on slub-init 2583/
backing 799/reclaim 2193 (no corpus crosses the quantum: max
pending/X=2; zero X-line divergences); stamp-gating proven
EQUIVALENT to the retired snapshot rule on the model domain
(stamp-off probe recorded as unobservable, not run). Probes:
P-A blocked-clause VACUOUS->scenario fixed->DETECTED (F without a
GP panic); P-B quantum-ignored DETECTED (rcu_burst carries 0!=1);
both reverted byte-identical. Unit tests +2 LEG-D-style
constructions, 6 adapted to quantum-carry drains + awaited stamps
(retention/overflow pins intact); debug==release==C x7 corpora;
workspace 1793; zero unsafe (escalation to an opaque-token rcu API
NOT needed). M-B.34 (the reclaim row recheck) LANDED
(this commit; scope + results docs/design/reclaim-quantum-recheck.md).
F-1 fixed in production: synchronize_rcu RETURNS the dispatched
count (the rcu_do_batch return leg, tree.c:2684) and the interpreter
echoes it — retiring the mirror's pending_len-snapshot X echo (the
M-B.33 drift, corpus-invisible until now); F-2 the reclaim grammar
header now describes the machine-faithful X. Machine replay:
rc-quantum-carry (13 nobarn R/D rounds) + rc-quantum-edge (11) —
predictions VERIFIED FIRST RUN (X 10/X 3/X 0; X 10/X 1/X 0; the
retired full-drain reading predicts X 13+X 0); CONFLICT R-1 (recorded
in scenarios.txt): the ic6 seed profile matched the X lines but
diverged the Q buddy witness — the production __free_one_page merge
vs the harness's documented NO-MERGE exact-order FIFO fixture
(precondition violated by adjacent free order-0 seeds); reseeded
even-pfn (fixture-faithful domain; merge/split fidelity remains the
backing corpus's slice, re-passed). Corpus 2193->4390, prefix
byte-preserved, post-fix diff ZERO; conservation passes mid-drain
(carried entries queue-owned). Probes P-A quantum-ignored (DETECTED:
X 13/X 0), P-B stamp-gate-strict (DETECTED: carried tail STUCK +
retention witnesses), P-C snapshot-echo (DETECTED: X 13/11 first
lines) — all reverted byte-identical. burst unit test asserts the
returned 10-then-1; all register-obligation legs keep their pins;
three slub gates + rcu regression (4 corpora x8) PASS; debug==
release==C x3; workspace 1793 (no new tests — the strengthened
burst pin). M-B.35 (the discard row recheck) LANDED (this
commit): historical free/shrink units + the rc-bulk-defer-drain
leg re-pass unchanged; the corpus now crosses the quantum with
MIXED kinds — rc-quantum-mixed (pending 12, X 10/2/0) plus the
probe-driven rc-quantum-interleave (kind transition INSIDE a
quantum-sized batch, actual P=16, X 10/6/0); FIRST-RUN diffs
ZERO (7178 lines, both prior prefixes byte-preserved); harness
ORACLE_MAX_RECS 2048->4096 (static storage only). AUDIT
CORRECTION R-1 (design §2): rc-nested-advance already pinned
the UNIFORM wrong-arm class; the corpus-inert class was the
big-batch kind shortcut (arm chosen once per batch when done >
blimit) — PROBE-CONFIRMED VACUOUS on all 8 prior scenarios,
then DETECTED by the interleave. Probes P-A (uniform wrong-arm)
/ P-B2 (unconditional head-kind) / P-C (big-batch shortcut) /
P-D (FIFO reverse — already pinned by the carry corpus at dump
line 3282) all DETECTED; every probe reverted byte-identical;
production diff ZERO. Shrink call legs stay unit-pinned
(recorded slice boundary). Registry discard row de-staled; the
grace/reclaim/discard rows now all carry recheck evidence and
close TOGETHER. M-B.36 (the cycle closure) LANDED (this
commit): every direction exercised; context.py --verify PASSED at
172ae88 with tools/oracle/rcu/run.sh (grace: 61 scenarios across 4
corpora, observations byte-equal C-vs-mirror), tools/oracle/reclaim/
run.sh (reclaim: 9 scenarios incl. the mixed-kind quantum legs) and
tools/oracle/slub-init/run.sh (discard: 22 scenarios, 19 distinct
outcomes) + the task row's corpus-task leg (14 scenarios — the
closure review caught grace's task prerequisite open; its recheck
landed with M-B.31, so the cycle closes as
grace/reclaim/discard/task), the runners' observations support
landed at 359d9bf/172ae88. Register: grace, reclaim, discard and
task CLOSED on
docs/evidence/grace-cycle/README.md (acceptance sections + digested
verify logs). dependencies.py --reopen discard: no register change
(all consumers are themselves open rechecks). The anchor line keeps
the (now closed) grace key until the next unit re-anchors; movement
off a CLOSED row is unconstrained. Fully unblocked next: large
(backing+discard) and irq (reclaim+smp). M-B.37 (the irq row recheck)
STARTED: contract + scope + predictions P1-P8 in
docs/design/irq-recheck.md — the pin's deferred_percpu_work (three
llist queues, queued-on-first-add, the newest-first drain),
kfree_nolock (free_to_pcs(false) → defer_free), the full
__kfree_rcu_sheaf family (the harness R op explicitly handed it to
this row) with its `!allow_spin && irqs_disabled()` rcu_sheaves
defer arm, and irq_work delivery; grammar ops J (kfree_nolock) W
(__kfree_rcu_sheaf NOLOCK) Y (irq state) M (delivery) + the D dpw
state record; six reclaim scenarios; the objs_by_rcu → batched
kvfree_call_rcu drain leg and deferred_work_barrier recorded out of
slice (obligations; the flush row owns the barrier). Commit A (C
oracle) LANDED (this commit): 5 frozen extractions (rcu_free_sheaf,
__kfree_rcu_sheaf, defer_free, deferred_percpu_work_fn — the
forward-decl occurrence 1 — kfree_nolock REPLACING the dead stub) +
the llist/irq_work/dpw/kvfree-dead-leg/to_alloc_flags/
free_flags_allow_spinning/guard/WARN_ONCE/_THIS_IP_/kasan-kmsan
environment (the this_cpu_ptr _Generic dispatches the DEFINE_PER_CPU
array symbol); ops J/W/Y/M + the D record + the grammar header;
HEAD-built-vs-new dumps BYTE-IDENTICAL (slub-init 2583, reclaim
7178) and both runners PASS. M-B.37 Commit B LANDED (this commit):
`SlubState.deferred` grew to the pin's per-cpu array
(`[DeferredWork; NR_POSSIBLE_CPUS]`); `DeferredWork` grew the
`rcu_sheaves` queue with per-queue was-empty feeding the SHARED
pending flag (one pin work); `run_deferred_work` = scripted
delivery (clear-before-body, objects newest-first then sheaves,
sheaves leg → `RcuKind::Sheaf`, retention + RE-ARM on call_rcu
Err); `defer_rcu_sheaf` (no preempt bracket — the pin leg runs
under local_trylock); `__kfree_rcu_sheaf` mirrored in free.rs
(trylock decline / spare take-over / barn get / unlocked NOLOCK
`alloc_empty_sheaf` + re-trylock / detach / flush-before-unlock /
the `!allow_spin && irqs_disabled()` fork); AUDIT FINDING FIXED:
the pre-existing `del_all` drained FIFO, the pin's llist is
newest-first (probe DETECTED on the rd-defer-drain L line); the
C harness's `__kmalloc_nolock_noprof` FATAL stub replaced by a
documented fold into `__do_kmalloc_node`; interpreter Rec::
NolockFree/RcuSheafFree/SetIrqs/IrqDelivery; 6 defer scenarios
(reclaim 7178→8063, FIRST-9 prefix byte-preserved, capacity-28
detach at the 28th push); FIRST-RUN Rust-vs-C diff ZERO; probes
drain-FIFO DETECTED, irqs-fork-swap DETECTED, always-queue
VACUOUS-as-predicted (unit-pinned), all reverted byte-identical;
defer_tests 19 (incl. a restored `#[test]` attribute a doc-newline
edit had silently swallowed — recorded); runner gates PASS
(reclaim 15 scenarios, classifier D-two-shape + Y/M); debug==
release==C x2 corpora; workspace 1806; obligations record
2089-irq-row-out-of-slice (batched kvfree_rcu, real irq_work).
Row closure pending the verify runner (the reclaim gate is
reclaim-ID-only). M-B.29 (G-4c) landed the tick,
raise sources and the stall witness (rcu_sched_clock_irq,
rcu_pending, the flavor hook, check_cpu_stall, kick_kthreads; op
S <cpu> <user>; the P tick column; LEG D pinned by a construction
test; probes P1-P8). M-B.28 G-4b invoke machinery, M-B.27 G-4a FQS
forcing and the M-B.26 G-1 grace machine underlie it; evidence at
docs/evidence/grace/m30-corpus-xa-20261225.log,
docs/evidence/grace/m29-tick-sources-20261225.log,
docs/evidence/grace/m28-invoke-machinery-20261225.log,
docs/evidence/grace/m27-fqs-forcing-20261225.log and
docs/evidence/grace/m26-grace-machine-20261225.log.

```sh
python3 tools/tests/context.py irq mm/slub.c:6509-6555 rust/mm/slub/src/defer.rs:242-296 rust/mm/slub/tests/defer_tests.rs:472-513
```

The grace/reclaim/discard cycle is CLOSED; keep the irq,
flush, large, pool, files, policy, vmas and dispatch rechecks open.
No blockers. The irq row's recheck is the active unit (all inputs
reclaim + smp CLOSED); it is also the last missing input of flush.
Earlier evidence for smp
(92e231d), offline (8e21dfe), backing (a04ea45), workers (8ccb9f7)
and reclaim retention is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8). The original reclaim-retention and
backing-b3 runs lacked completion sentinels.
