# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `grace`**. M-B.30 (G-4d(i) of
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
SCOPE LANDED (this commit): docs/design/slub-rcuqueue-machine.md
— the pin defers slub reclamation through the REAL call_rcu
(slub.c:3070/:3090/:3566/:4149/:2713: seq_snap stamp, GP kick,
DONE-gated rcu_do_batch quanta); today's binding is an injected-
progress FIFO stub (C) + a non-stamp-gated RcuQueue model
(rust/mm/slub/src/rcu.rs synchronize_rcu). Decision: replay the
reclaim corpus shapes over the real machine in the rcu harness
(E/R/G/C/Q/F already cover it; new slub-* corpus-task scenarios;
G-2/G-3 x reclaim interaction = P3), upgrade the model to
machine-faithful arithmetic with recorded (not absorbed) X-line
divergences; escalation to a safe opaque-token rcu API recorded,
not assumed. Predictions P1-P5 (quantum 10/10 split, stamp gate,
blocked-reader slab extension, nested-enqueue batch, model
parity). M-B.29 (G-4c) landed the tick,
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
python3 tools/tests/context.py grace mm/slub.c:3548-3575 rust/mm/slub/src/rcu.rs:277-304 rust/mm/slub/tests/rcu_tests.rs:90-120
```

Keep reclaim, discard and downstream gates open.
Blocked reclaim on grace <grace recheck is reclaim's closure input: its RcuQueue drains now run under the real G-1 machine with G-4a FQS forcing, G-4b callback-invoke machinery, G-4c rcu_pending/tick raise sources, the G-4d(i) xarray call_rcu end-to-end and the G-2/G-3 blocked-reader machinery (M-B.32) all live; the reader-spanning-enqueue retest is UNBLOCKED and IS the active M-B.33 unit (docs/design/slub-rcuqueue-machine.md)>. Grace closure
needs the remaining G-4d consumer rechecks (the slub RcuQueue
binding) — G-2/G-3 (the block-inside-read-side path +
rcu_read_unlock_special) LANDED M-B.32 on the `task` row's
storage (M-B.31); G-4c tick/raise and G-4d(i) xarray end-to-end
landed; the reader-spanning-enqueue observation now runs inside
corpus-task (task-block-spans-gp: blocked reader across E
enqueue + R invoke). IRQ depends on reclaim and flush
needs workers, offline, discard and IRQ. Earlier evidence for smp
(92e231d), offline (8e21dfe), backing (a04ea45), workers (8ccb9f7)
and reclaim retention is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8). The original reclaim-retention and
backing-b3 runs lacked completion sentinels.
