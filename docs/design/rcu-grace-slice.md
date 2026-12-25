# M-B.26 — RCU grace-period slice (real quiescence) design

Baseline: pinned v7.3.9 (`/home/ferrinux-ref/linux`, `d88db0af`). This
slice replaces the grace-period STATE-INJECTION seam of
[rcu-callback-slice.md](rcu-callback-slice.md) §3-§4 with the real
`rcu_state` + `rcu_node` + `rcu_data` grace-period state machine:
GP start (`rcu_gp_init`), CPU quiescence reporting
(`rcu_report_qs_rdp`/`rcu_report_qs_rnp`/`rcu_report_qs_rsp`), the
per-CPU catch-up (`__note_gp_changes` → `rcu_advance_cbs` /
`rcu_accelerate_cbs`), the GP request (`rcu_start_this_gp`) and GP end
(`rcu_gp_cleanup`). Register row `grace` ("Replace injected progress
with real quiescence and test a reader spanning enqueue") stays OPEN
until the reader increment lands (G-3 below).

## 1. Baseline config reality (reference .config — the pin set)

| symbol | value | consequence |
|--------|-------|-------------|
| CONFIG_TREE_RCU | y | kernel/rcu/tree.c machinery (not tiny) |
| CONFIG_PREEMPT_RCU | y | blocked-readers helpers LIVE (`rcu_preempt_blocked_readers_cgp` reads `gp_tasks`, `rcu_preempt_check_blocked_tasks`) — but with NO readers yet modeled, `blkd_tasks` stays empty and `gp_tasks` NULL: every such test is false via the FROZEN bodies |
| CONFIG_PREEMPT | not set | RCU_BOOST unset → `rcu_preempt_boost_start_gp` ≡ the FROZEN #else empty body |
| CONFIG_RCU_NOCB_CPU | unset | `rcu_nocb_gp_get/cleanup` ≡ the FROZEN tree_nocb.h #else stubs (NULL / {}) |
| CONFIG_RCU_STALL_COMMON | y | `record_gp_stall_check_time`/`zero_cpu_stall_ticks` are real (tree_stall.h) — pure jiffies bookkeeping; harness jiffies is a CONSTANT so no stall can fire (the check functions `check_cpu_stall`/`rcu_check_gp_start_stall` are only reached from `rcu_pending`/`rcu_core`, which are out of this increment) |
| CONFIG_NO_HZ_FULL | unset | `rcu_nohz_full_cpu` ≡ false (only reached from `rcu_pending` — out) |
| CONFIG_HOTPLUG_CPU | y | `rcu_cleanup_dead_rnp`'s HOTPLUG gate passes, but zero-ness of `qsmaskinit` NEVER changes (no hotplug ops in this corpus) → those branches stay unreached |
| CONFIG_RCU_LAZY / RCU_EXPERT / PROVE_RCU | unset | as the callback-slice row |
| CONFIG_NR_CPUS | 64 | harness geometry: 4 possible CPUs → single `rcu_node` (root == leaf), `rcu_num_lvls=1`, `rcu_num_nodes=1` (the rcu_init_geometry result for ≤FANOUT possible CPUs — recorded harness boot model) |

## 2. The seam being replaced (callback-slice §3-§4)

Before: the oracle's `A <root> <exp>` wrote the root `rnp->gp_seq` and
`rcu_state.expedited_sequence` RAW and called `rcu_segcblist_advance`
(frozen, argless, consulting the globals via
`poll_state_synchronize_rcu_full`); `note_gp_changes` and
`rcu_accelerate_cbs_unlocked` were counted STUBS reachable only through
the `call_rcu_core` GP-kick guard (`W` scenarios); `rcu_state.gp_seq`
was pinned 0 (state = idle); Rust `SegCbList::advance(&GpPollState)`
took the polled pair injected.

After: those stubs are the FROZEN functions; `A` remains for the pure
segcblist-arithmetic scenarios (an explicit GP-state set + `advance` —
the same predicate the machine feeds), but the new GP scenarios never
use `A`: `gp_seq` moves ONLY through `rcu_gp_init`/`rcu_gp_cleanup`
(`rcu_seq_start`/`rcu_seq_end`), `gp_flags` only through
`rcu_start_this_gp`/`rcu_report_qs_rsp`/`rcu_gp_cleanup`, and segment
DONE moves through `__note_gp_changes → rcu_advance_cbs → advance`
(the mirror builds the `GpPollState` from the live node/state — the
identical two globals the C's `poll_state_synchronize_rcu_full` reads).

## 3. Frozen function set (new fragments, verbatim)

- kernel/rcu/rcu.h: `rcu_seq_start`, `rcu_seq_endval`, `rcu_seq_end`,
  `rcu_seq_snap`, `rcu_seq_started`, `rcu_seq_completed_gp`,
  `rcu_seq_new_gp` (the arithmetic already mirrored in lib.rs);
  the node-iteration macros are ENV-REDUCED (single node — cited).
- kernel/rcu/tree.c: `rcu_gpnum_ovf`, `__note_gp_changes`,
  `note_gp_changes` (entry-counted via the wrapper-rename — the dump's
  `note_gp` column keeps its "calls in" semantics), `rcu_advance_cbs`,
  `rcu_accelerate_cbs`, `rcu_accelerate_cbs_unlocked`,
  `rcu_start_this_gp`, `rcu_future_gp_cleanup`,
  `get_state_synchronize_rcu_full`, `rcu_strict_gp_check_qs`,
  `rcu_gp_slow` (param 0 → immediate return), `rcu_gp_kthread_wake`
  (real: `gp_kthread` NULL → no-op), `rcu_sr_is_wait_head`,
  `rcu_sr_get_wait_head`, `rcu_sr_normal_gp_init` (srs_next EMPTY →
  early false — the synchronize_rcu-normal subsystem has no users at
  this phase), `rcu_sr_normal_gp_cleanup` (same early return),
  `rcu_poll_gp_seq_start`, `rcu_poll_gp_seq_end`,
  `rcu_gp_fqs_check_wake`, `rcu_gp_init`, `rcu_gp_cleanup`,
  `rcu_init_new_rnp`, `rcu_cleanup_dead_rnp`, `rcu_report_qs_rsp`,
  `rcu_report_qs_rnp`, `rcu_report_qs_rdp`,
  `rcu_check_quiescent_state`.
- kernel/rcu/tree_stall.h: `record_gp_stall_check_time`,
  `zero_cpu_stall_ticks` (config y).
- kernel/rcu/tree_plugin.h: `rcu_qs` (PREEMPT_RCU occurrence),
  `rcu_preempt_blocked_readers_cgp`, `rcu_preempt_has_tasks`,
  `rcu_preempt_check_blocked_tasks`, `rcu_preempt_boost_start_gp`
  (#else empty), `rcu_nocb_gp_get`/`rcu_nocb_gp_cleanup`
  (tree_nocb.h #else).
- Layout types (`union rcu_noqs`, `struct sr_wait_node`, list/llist)
  are ENV structs with per-field citations — the existing oracle's
  `rcu_node`/`rcu_data` env-struct precedent.

## 4. Environment seams (fail-loud where a counter must stay 0)

- The GP kthread itself: `gp_kthread` is NULL (the payload has no
  kthreads — the callback-slice §3 phase premise). Corpus ops are the
  ENVIRONMENT EVENTS the kthread would consume: `G` = the kthread's
  `rcu_gp_init()` call after its reqwait; `C` = the fqs_loop EXIT
  (gated by the frozen `rcu_gp_fqs_check_wake` PLUS the loop's real
  completion condition `!qsmask && !gp_tasks` — the timer-driven
  `rcu_gp_fqs`/`force_qs_rnp` forcing scan is NOT modeled: with no
  timers no FQS flag arrives except from `rsp` at completion).
  `rcu_gp_kthread_wake` runs real code; wake-up observation is the
  fail-loud counter (`kwake` must stay 0 — gp_kthread NULL).
- `Q <cpu>` = the tick+core quiescence leg: FROZEN `rcu_qs()` (whose
  precondition — "the tick found this CPU outside a read-side crit
  sect" — is the SCHEDULER's determination, recorded as the op's
  meaning) + FROZEN `rcu_check_quiescent_state(rdp)` (the rcu_core
  leg: note_gp_changes + the core_needs_qs/no_qs guards + report).
  The full `rcu_pending`/`rcu_core` softirq entries (callback
  invocation `rcu_do_batch` included — the slub-init oracle models the
  invoke leg separately) stay OUT; DONE segments are observed, never
  invoked, in this corpus.
- `rcu_force_quiescent_state` (dynticks/`force_qs_rnp` — a later
  slice): SEAM counter, must stay 0 (corpus never fires the kick
  guard with a GP in progress).
- `start_poll_synchronize_rcu`, `rcu_sr_normal_complete`,
  `rcu_report_exp_rdp`, `dump_blkd_tasks`, `swake_up_one`,
  `queue_work`, `kstat_softirqs_cpu`, `rcu_jiffies_till_stall_check`,
  expedited GPs (`expedited_sequence` stays 0): env no-ops /
  fail-loud counters — all unreachable with the empty sr/exp/blkd
  state (recorded).
- CPU hotplug: `qsmaskinitnext` fixed = online set at boot (4 cpus);
  online/offline ops are out of this increment.
- `jiffies` constant; `blkd_tasks` static empty; `gp_tasks` NULL.

## 5. Machine boot model (cited, not frozen)

`reset_scenario_gp`: `rcu_init`/`rcu_init_geometry` for 4 possible
CPUs → `rcu_num_lvls=1`, `rcu_num_nodes=1`, node[0] fields zeroed,
`level[0]=node[0]`, root `grpmask` 0/parent NULL; then the
`rcu_cpu_notify(CPU_STARTING)` effect per cpu:
`rnp->qsmaskinitnext |= rdp->grpmask` (tree.c), `rdp->grpmask =
1<<cpu`, `rdp->mynode = &node[0]`, `rdp->beenonline = true`
(tree_plugin `rcu_set_cpu_state` effect). The non-GP scenarios keep
the pre-rcu_init static-zero reset (the callback-slice premise) —
the machine exists but stays untouched unless the kick guard fires.

## 6. Corpus + dump grammar

`scenarios-gp.txt` (marker `# scenario-gp NAME`, boot-reset, always
P-records). New ops: `G` (echo `rcu_gp_init()` bool), `Q <cpu>`,
`C` (echo whether cleanup ran). `W` keeps its knob semantics (negative
values fire the kick GUARD → the now-REAL request path). P record,
after O/K per op of a GP scenario (or once the kick guard fires in a
legacy scenario):

`P <rs.gp_seq> <rnp.gp_seq> <rnp.gp_seq_needed> <qsmask> <qsmaskinit>
<qsmaskinitnext> <gp_tasks?> <gp_flags> <gp_state> <gp_seq_polled>
<exp_seq> <gp_wake_seq> <rdp gp_seq need core noqs.s>×4
<fqs> <poll_new> <warn>`

(the tail is the fail-loud seam counters + the WARN count — there is
no `n_force_qs` column: `rcu_force_quiescent_state` is a FAIL-LOUD
seam, not state; `gp_wake_seq` replaces the design-sketch slot and
must stay 0 — no kthread exists to wake.)

FIRST-RUN BEHAVIOR (resolved from the frozen sources, pin
tree.c:1293-1307): a cpu's FIRST `Q` after a GP starts NEVER reports
quiescence — the `__note_gp_changes` new-GP leg (the first leg that
catches the new `rnp->gp_seq`) re-arms `cpu_no_qs.b.norm =
!!(rnp->qsmask & grpmask)` AFTER the tick leg already cleared it, so
every online cpu needs TWO `Q` events per GP: the first arms the
expectation, the second clears `norm` through `rcu_qs` and reports
through `rcu_check_quiescent_state`. The gp scenarios pair their Qs
accordingly (scenarios-changed-not-the-machine; recorded as the
FIRST-RUN CONFLICT + RESOLUTION in scenarios-gp.txt).

`# scenario` (legacy) dumps are UNCHANGED except: kick-guard
scenarios (the `W -10000`-family) now run the real note/accelerate
body — their gp_seq segment stamps change (both sides identically,
the recorded observable of the seam replacement) and gain P records.

## 7. Increment decomposition (row stays open until G-3)

- G-1 (this unit): the machine above + `advance` driven by machine
  state; scenarios gp-basic (all QS), gp-two-gen (request→GP→request
  →GP, `needgp` re-arm through `rcu_future_gp_cleanup`), gp-spurious
  (no request), gp-early-qs/gp-double-report (report guards),
  gp-kthread-cpu-qs (cpu0's Q pair AFTER the qsmask bits clear —
  its rdp notes to 1 before cleanup, the delta against gp-basic's
  note-at-0; both sides end needed 4/flags 0), gp-offline-none not
  present (no hotplug). Counterexample predictions
  (recorded before running): segment moves to DONE ONLY at `C` (not at
  the last `Q`, not at `G`); spurious `G` changes nothing; a second QS
  report from the same cpu is inert; `A` stays available for arithmetic.
- G-2: the reader machinery — PREEMPT_RCU per-task nesting,
  `note_blockers`/`rcu_preempt_toggle_reader`, `gp_connection`,
  `rcu_read_unlock_special`/deferred QS → prerequisites: per-task
  state (scheduler slice).
- G-3: READER SPANNING ENQUEUE (the row's test): a reader blocks
  GP completion via `gp_tasks`; a callback enqueued inside the reader
  joins the NEXT GP; `rcu_preempt_check_blocked_tasks` +
  `wait_blkd_tasks` transitions.
- G-4a (M-B.27): the FQS forcing scan — frozen
  `rcu_gp_fqs`/`force_qs_rnp`/`rcu_watching_snap_save`/
  `rcu_watching_snap_recheck`/`rcu_watching_snap_in_eqs`/
  `rcu_watching_snap_stopped_since`/`rcu_disable_urgency_upon_qs` and
  the FROZEN `rcu_force_quiescent_state` replacing the g_fqs
  fail-loud seam (its call_rcu_core caller goes live). Config reality
  from the pin: `jiffies_till_first/next_fqs = ULONG_MAX`
  (tree.c:435-436, !RCU_STRICT) — the fqs TIMEOUT can never fire; the
  only natural FQS request is the call_rcu_core kick →
  rcu_force_quiescent_state → gp_flags |= RCU_GP_FLAG_FQS
  (tree.h:446, observable in the P gp_flags column). The kthread's
  fqs_loop is the scripted `F <none>` op (one wake + rcu_gp_fqs
  round; gp_state ← RCU_GP_DOING_FQS per fqs_loop's post-wake write;
  the loop-local first_gp_fqs is machine state reset at successful
  gp_init; the loop's break check IS the `C` op's frozen
  fqs_check_wake guard). The ct rcu-watching counter (v7
  context_tracking, include/linux/context_tracking_state.h:66
  CT_RCU_WATCHING=BIT(CT_RCU_WATCHING_START) — the harness env
  encoding is bit0) is the env array g_ct_watching[] (Rust:
  interpreter-held [i32; NUM_CPUS]), boot 1 = watching-kernel (the
  rcu_is_watching() = true premise); scripted by `D <cpu> <val>`.
  resched_cpu (rsmask) and irq_work_queue_on (iw leg) are new
  fail-loud seams (tick_nohz_full_cpu=false, cbovld=false, jiffies 0
  ⇒ rsmask empty; ffmask never set ⇒ iw leg inert). The P fqs-seam
  column becomes `nfqs` (state.n_force_qs). Observability boundary
  (recorded): the recheck age legs never SET `rcu_urgent_qs`/
  `rcu_need_heavy_qs` (jtsq 0, time_after(0, 0) false) and the iw leg
  never sets `iw_pending` (ffmask 0), so the credit-path
  `rcu_disable_urgency_upon_qs` clears are value no-ops here — that
  method is the G-1-frozen mirror shared with rcu_report_qs_rdp
  (source-audited in BOTH force_qs_rnp and report paths, corpus-
  silent by configuration, not by omission). Predictions (recorded
  before running): gp-fqs-idle — F#1 credits the three EQS cpus,
  qsmask 1111→0001 by F (their rdp P columns stay at post-G values,
  never Q-reported; gp-basic's 1111→... note-path absent), n_force_qs
  1; gp-fqs-recheck — cpu1 watching at save (no credit, qsmask
  keeps 0002), D 1 2 then F#2 credits via stopped_since (snap 1 !=
  2), n_force_qs 2; gp-fqs-watch — a cpu whose counter never changes
  is NEVER credited (both F passes inert, `C` gated ret 0) until its
  Q pair lands (the age/urgent legs inert at jiffies 0);
  gp-kick-fqs — a synthetic-guard kick mid-GP sets gp_flags bit 0x2
  (P-visible), the first F clears it (rcu_gp_fqs' clear leg) and
  n_force_qs becomes 1.
- G-4b (remaining): `rcu_pending`/`rcu_core`/`rcu_do_batch` invoke
  integration on the machine; then the consumer rechecks (slub
  RcuQueue on top of the machine — the reclaim/discard cycle closure
  reviews that binding), xarray `call_rcu` end-to-end with the real
  GP machine driving xa_node_free batches, and the `grace` row
  closes with its cycle partners (`reclaim`, `discard`).

## 8. Rust mirror placement

`rust/kernel/rcu/src/gp.rs` mirrors the tree.c/tree_plugin.h GP
functions (tree.c → gp.rs, segcblist stays lib.rs; `RcuData` grows the
tree.h-ordered GP fields; `Machine` models `rcu_state` + the 1-node
`node[]` + the per-cpu `rcu_data[]`). `SegCbList::advance` keeps its
`&GpPollState` parameter — the production machine now BUILDS that
snapshot from the live root node + state (the same two globals the C
poll reads); the raw-injection form survives only as a unit-test input
of the segcblist arithmetic. The `gp_kick_hit` seam flag becomes an
input to `Machine::call_rcu_on` (the machine runs the frozen
call_rcu_core body). No production caller in the payload yet: the
machine IS the production grace-period code (mirrors live under
rust/, driver = the corpus interpreter; the payload scheduler
consumer is G-4).
