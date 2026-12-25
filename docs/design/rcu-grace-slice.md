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
  state (scheduler slice). [SUPERSEDED 2026-12-25: this pin has
  none of those names — the machinery is rcu_preempt_ctxt_queue
  + the gp_tasks/exp_tasks pointers; and the per-task state
  landed (M-B.31). See docs/design/rcu-reader-block.md.]
- G-3: READER SPANNING ENQUEUE (the row's test): a reader blocks
  GP completion via `gp_tasks`; a callback enqueued inside the reader
  joins the NEXT GP; `rcu_preempt_check_blocked_tasks` +
  `wait_blkd_tasks` transitions. [Scope + predictions:
  docs/design/rcu-reader-block.md.]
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
- G-4b (M-B.28): the callback-invoke machinery — frozen `rcu_core`
  (tree.c:2868-2893), `rcu_do_batch` (tree.c:2573-2712),
  `rcu_check_gp_start_stall` (tree_stall.h:1017),
  `invoke_rcu_core` (tree.c:2965) and the frozen `rcu_segcblist_-
  extract_done_cbs`/`rcu_segcblist_insert_done_cbs`/`add_len`. Scope
  split recorded: `rcu_pending`/`check_cpu_stall`/`-
  rcu_sched_clock_irq` (the tick) become G-4c (they only raise the
  softirq this unit models); `rcu_preempt_deferred_qs` (PREEMPT_RCU
  per-task) stays with G-2/G-3. Config reality: PROVE_RCU unset ⇒
  rcu_check_gp_start_stall's FIRST short-circuit returns (inert);
  PREEMPT_COUNT=y + preempt_count≡0 env ⇒ rcu_core's deferred-QS
  branch always taken, but `rcu_preempt_need_deferred_qs(current)`
  is env-false (no held reader, no pending deferred qs — new
  fail-loud seam `dqs` for any sighting); RCU_BOOST unset ⇒
  use_softirq=true ⇒ invoke_rcu_core = the raise leg;
  NOCB/offload/debug/strict legs inert. Blimit model:
  DEFAULT_RCU_BLIMIT=10 (boot `rdp->blimit = blimit`, tree.c:4327 —
  BOTH harness resets gain this), DEFAULT_MAX_RCU_BLIMIT=10000 (the
  kick leg raises to it; the frozen call_rcu_core fragment already
  writes it, previously unobserved), qlowmark 100: the do_batch
  recovery leg `blimit>=10000 && n_cbs<=100 → blimit=10` is
  OBSERVABLE for the first time. rcu_do_batch_check_time: tlimit =
  local_clock(≡0) + rcu_resched_ns(3ms, clamped); HZ=1000 ⇒ jlimit
  = 4; local_clock>=tlimit false at 0 ⇒ inert, mirrored verbatim.
  The NEW MODEL: the RCU_SOFTIRQ raise bit (harness g_si_pending,
  interpreter Runner.si) — invoke_rcu_core retires from fail-loud
  to SETTING the bit (cpu_online env true); the new op `R` is ONE
  softirq dispatch+service on cpu0: clear bit, then the frozen
  rcu_core body (beenonline WARN site 16; check_quiescent; the
  expedited/`poll_state_synchronize_rcu_full` advance leg; the
  no-GP `rcu_accelerate_cbs_unlocked` leg; the start-stall inert
  leg; `rcu_segcblist_ready_cbs` → rcu_do_batch; re-raise if still
  ready). `in_serving_softirq() ≡ true` (recorded phase constant —
  the else/kthread legs dead in this harness), `need_resched() ≡
  false`, `is_idle_task(current) ≡ false` ⇒ the batch stop is
  `count >= bl` (bl = max(blimit, pending>>7), divisor 7) — the
  quantum is observable ONLY via a >bl batch. call_rcu_core's
  `!rcu_is_watching()` leg becomes reachable via the ct env (D 0
  0) → raise. New observables: the per-invoke `I <i> <pool>:<fnid>`
  record (the harness cb funcs log to the invoke trace — the
  trace_rcu_invoke_callback hook position; Rust: the test-side
  cb_a/cb_b log, production calls func after clearing it exactly
  as the C does); P tail gains FOUR columns: cpu0 `sw` (raise
  bit), `blimit`, `invk` (n_cbs_invoked), `qlen`
  (qlen_last_fqs_check). The qlen reset legs at do_batch's tail
  (`count==0 && qlen!=0 → qlen=0, n_force_qs_snap=n_force_qs`;
  `count < qlen-qhimark → qlen=count`) become observable, closing
  the kick-guard lifecycle. Predictions (recorded before running):
  gp-invoke-basic — W E G (Q-pair×3) C then R: the cleanup-advanced
  cb (seg0=1) is INVOKED: I record `cb0`, seg0 1→0, n_cbs 1→0,
  invk 1, blimit 10000 (kick-set) → 10 (recovery leg, count 0<=100),
  qlen 1→0 + n_force_qs_snap re-armed, K empty, no raise; R again:
  all legs inert, no I record. gp-invoke-kick2 — W E G W E C (two
  pending cbs, second E kicks; after C both advanced DONE): R
  invokes BOTH in enqueue order (bl=10000 > 2: one batch, list
  drains naturally BEFORE any break), invk 2, blimit→10; the
  second `R` shows the qlen guard reset: a THIRD E (n_cbs 1 vs
  qlen 0 + qhimark) does NOT re-kick (flags stay 0, note stays).
  gp-invoke-quantum — after a first GP+R (recovering blimit to
  10), enqueue 15 cbs with guard-false E ops (no kick: blimit
  STAYS 10; the first of these E's takes the call_rcu_core
  no-kick path), R accelerates (no-GP leg, flags INIT), G, Q-pairs,
  C (15 → DONE), R: bl = max(10, 15>>7=0) = 10 → break at 10: I
  record 10 in order, seg0 15→5, n_cbs 5, invk 10, sw 0→1 (the
  re-raise leg); R#2 clears sw, invokes the remaining 5 (natural
  drain, no break, no re-raise), invk 15, qlen reset. gp-invoke-
  eqs-raise — D 0 0 (cpu0 EQS) then E: call_rcu_core's
  !rcu_is_watching leg RAISES (sw 0→1, P-visible) with NO kick and
  NO note (guard false). G-4b RESULTS (confirmed against the frozen
  C, 2026-12-25): the invoke record shipped as V (per-op, drained;
  the sketch above called it I); the quantum split is EXACTLY 10
  (V in FIFO/enqueue order), seg0 15->5, invk 11 (cum. column --
  the prediction read it as the batch count), sw 0->1, blimit STAYS
  10 (recovery needs blimit >= 10000; accelerate != kick: only the
  mid-GP kick ELSE-leg raises it, quantum's boot 10 survives GP1);
  the second R drains 5 (invk 16, sw 0). kick2: cleanup advances
  ONLY cb0 (advance is STRICT -- cb1's stamp EQUALS endval stays);
  R#1 invokes 1 (bl=10000; the time gate arms at bl>100 but stays
  inert), RECOVERY brings blimit 10000->10, qlen legs INERT (n_cbs
  1 != 0) -- qlen STAYS 2; R#2's no-GP accelerate REQUESTS (flags
  0->1) and MERGES (s=[0 2 0 0]) but rcu_segcblist_ready_cbs in
  this pin is DONE-ONLY (head != tails[RCU_DONE_TAIL], not
  DONE||NEXT_READY): NO batch, NO raise, invk stays 1. basic: R#1
  invokes the cleanup-advanced cb (V 0:0, invk 1); the qlen reset
  (GP-boot qlen -10000) lands: qlen->0, n_force_qs_snap re-armed.
  eqs-raise's final R (GP idle) accelerates the lone cb and INVOKES
  it (V 0:0, invk 1) -- the pre-run "no ready cbs -> early return,
  invk 0" prediction was WRONG; the C's V/invk columns are truth.
  WARN sites 16-19 = the rcu_do_batch tail quartet, 20 = rcu_core's
  !beenonline (boot-inert, mirrored). Boot: GP resets set
  rdp->blimit = 10 for ALL rdp (tree.c:4327); legacy keeps 0.
  GRAMMAR hardened: a marker is EXACTLY "# scenario[-gp] NAME"
  (one token; the C's sscanf "%127s %c" == 1 probe mirrored in the
  Rust interpreter) -- comment lines merely STARTING "# scenario"
  echo ONLY (a wrapped "(scenario)," silently legacy-reset quantum
  under the old prefix test: root cause of the first corpus-gp
  DIFF-FAIL). Dual corpora byte-identical x8: 8724 legacy + 1067 GP
  lines. Mutation probes (Rust side, each corpus-gp DETECTED,
  reverted byte-identical): M1 softirq-stop off-by-one (>= -> >),
  M2 stop leg dropped, M3 rcu_core re-raise dropped, M4 qlen reset
  dropped, M5 recovery bound >= -> >, M6 the !watching raise
  dropped, M7 invoke order reversed (V diverges).
- G-4c (M-B.29): the tick and its raise sources — frozen
  `rcu_sched_clock_irq` (tree.c:2729-2756), `rcu_pending`
  (tree.c:3734-3792, occurrence 1 — the forward declaration
  skipped), `rcu_flavor_sched_clock_irq` (tree_plugin.h:836-861,
  the PREEMPT_RCU=y variant the config selects), `check_cpu_stall`
  (tree_stall.h:776-871) and `rcu_stall_kick_kthreads`
  (tree_stall.h:227-242); 91 fragments total. New op `S <cpu>
  <user>` (`S`, NOT `T` — T is the legacy entrain op; the first
  draft collided and the C dump validator died with "chain
  cycle"): ONE scheduler tick on that cpu's rdp. P tail gains the
  9th column `tick` (cpu0's ticks_this_gp). Env:
  rcu_is_cpu_rrupt_from_idle=false (kernel acting context; the
  urgent leg's set_need_resched_current is env-dead — dqs seam),
  rcu_urgent_qs=false, NO_HZ_FULL unset ⇒ rcu_nohz_full_cpu()
  (ZERO args in this pin) false and `user` feeds ONLY that dead
  gate, rcu_kick_kthreads/rcu_cpu_stall_ftrace_dump/csd/
  rcu_stall_is_suppressed/rcu_tasks_holdout=false (the task
  stub; rcu_note_voluntary_context_switch = the frozen
  rcu_tasks_classic_qs macro over that field — the RCU-tasks
  FLAVOR (kernel/rcu/tasks.h) is a separate subsystem, never
  started here: obligation carried),
  rcu_nocb_need_deferred_wakeup is a QUERY (false, NOT the g_nocb
  witness — it runs every tick). Harness: this_cpu_ptr/raw_cpu_ptr
  became IDENTITY macros (the frozen tick reads FULL member paths
  `this_cpu_ptr(&rcu_data.rcu_urgent_qs)`); raw_cpu_inc; the
  print_cpu_stall/print_other_cpu_stall pair = the new fail-loud
  seam `stall_print`. RESULTS (confirmed against the frozen C,
  2026-12-25): the pin's `rcu_seq_current` (rcu.h:145-148)
  returns the RAW counter — NO state-bit mask; the first mirror
  masked it and the corpus caught BOTH directions on the first
  run (cpu0 didn't raise, cpu1 did, mirror exactly flipped) —
  the organic counterexample for LEG E (`rnp->gp_seq !=
  rdp->gp_seq`). The flavor hook ALWAYS takes the immediate-
  rcu_qs branch (env rcu_preempt_depth≡0, preempt_count≡0,
  rcu_preempt_need_deferred_qs≡false): EVERY S tick reports QS
  for the acting cpu, user or not; rcu_qs (tree_plugin.h:298-309)
  clears ONLY cpu_no_qs.b.norm. gp_init notes cpu0's rdp IN
  PLACE (P at G: gp_seq 1, norm/core_needs_qs 0 — qsmask bit0 is
  gone BEFORE the new-GP note → need_qs FALSE) and
  zero_cpu_stall_ticks runs THERE — the new-GP leg is the ONLY
  zeroing site (gp-tick-raise's boot tick → G shows it: P tick
  2→0 at G; the cleanup's note is the COMPLETED leg: stamps rdp
  gp_seq, advances AND re-accelerates cbs, NO tick zeroing, ticks
  keep counting). LEGS: A fires ALONE once a note armed the cpu
  (qsmix, with an R dispatch between raised ticks so each raise
  is an observable 0→1 — an early draft let one sw=1 cascade and
  blinded the transitions); B alone after the cleanup advanced
  cb0 to DONE (tick-raise S#3, tick-ready — LEG E is EQUAL there
  because gp_init AND the cleanup both noted cpu0); C never
  co-witnesses alone (nextgp reads gp_seq[WAIT_TAIL]; a
  completed stamp makes B true too); D: `restempty(seg)` is the
  TAIL DEREF `!*tails[seg]` — the leg watches callbacks BEYOND
  NEXT_READY (i.e. unaccelerated NEXT), and __call_rcu_common's
  own accelerate drains NEXT before any op can tick (d2 probe:
  with no older non-empty segment the pin's
  rcu_segcblist_accelerate merges NEXT into WAIT — the
  gp-tick-raise post-W/E tick is SILENT, the pre-run "raises via
  D" prediction WRONG, corrected; a mid-GP enqueue with an older
  WAIT lands NEXT_READY and the cleanup's note merges it back to
  WAIT) — no scenario staging reaches D, so it is pinned by the
  construction-level gp_tests unit instead. check_cpu_stall is
  INERT corpus-wide (jiffies 0 < jiffies_stall = gp_start+21:
  the ULONG_CMP_LT leg always returns) — the stall_print pair is
  the fail-loud witness; rcu_stall_kick_kthreads returns at its
  !rcu_kick_kthreads gate; the WARN_ON_ONCE(rcu_preempt_depth())
  and PROVE_RCU last_sched_clock legs are env-inert. Scenarios
  gp-tick-quiet/gp-tick-raise/gp-tick-ready/gp-tick-qsmix
  (20 markers). Byte-identical x8: 8724 legacy + 1386 GP lines.
  Probes (Rust side; every one DETECTED, reverted
  byte-identical): P1 the tick's pending→invoke leg dropped
  (tick-raise S#3: sw 1→0); P2 pending always-raises
  (tick-quiet op0: sw 0→1); P3 the flavor hook's rcu_qs dropped
  (op0: cpu0 boot norm stays 1); P4 raw_cpu_inc dropped (op0:
  tick 1→0); P5 check_cpu_stall's jiffies-age guard opened
  (stall_print seam PANICS the interpreter — the fail-loud
  witness class, not a corpus diff); P6 the raise decision
  reordered BEFORE the flavor QS report (qsmix loses the A-leg
  raise — the intra-tick order QS→raise is OBSERVABLE); P7
  zero_cpu_stall_ticks dropped (tick-raise's G row: tick 0→2);
  P8 LEG D dropped — BOTH corpora PASS (the inert-in-corpus
  analysis confirmed live) while the construction test FAILS:
  the unit is its observation device. 5 new tests (4 scenario
  replays + the D-leg pin): 40 rcu host tests, workspace 1783.
- G-4d (remaining): the `grace` row closes with its
  cycle partners (`reclaim`, `discard`) — G-4d(i) xarray
  `call_rcu` end-to-end landed M-B.30, G-4d(ii) the slub RcuQueue
  machine binding landed M-B.33 (docs/design/slub-rcuqueue-machine.md
  §5: machine-shape replay P12-P14 + conflicts R-1/R-2, model upgrade
  to stamps+DONE-quanta with head-built byte-identity on all three
  slub corpora, probes P-A/P-B DETECTED, P-C provably-equivalent
  record). The reader-spanning-enqueue observation (the register's
  G claim) ran inside corpus-task (slub-reader-gated-slab).
- G-4d(i) (M-B.30, COMPLETE 2026-12-25 — scope, predictions and
  results): xarray `call_rcu` end-to-end over the REAL machine.
  DECISION: merge the xarray-under-test INTO the rcu machine
  harness (tools/oracle/rcu/), NOT the machine into
  tools/oracle/xarray/ — the rcu harness owns the 92-fragment
  machine + env model the claim needs; porting 53 machine
  fragments backwards duplicates it. The xarray harness's scripted
  `gp_step` (the header's "tree.c:3497-3501 rcu_state-vs-root-rnp
  distinction COLLAPSED at this phase — recorded") is exactly what
  this unit retires IN THE MERGED CORPUS; the standalone
  tools/oracle/xarray/ oracle + its 17-scenario corpus stay
  UNTOUCHED as the historical gate (never narrowed).
  Port: the 43 xarray fragments (xarray.c + xas wrappers + struct
  xa_node + radix_tree_node_rcu_free + the gfp enumspan +
  CONFIG_XARRAY_MULTI=1 -D pin) join generate_oracle.py; the
  node-slab pool model (128-object LIFO + fail_next + zeroing
  invariants) and entry-token encoder join oracle_main.c; the
  node-cache mirror is the PRODUCTION rust/lib/xarray
  (XaNodeCache) — the rcu test binary gains a path dev-dependency.
  GRAMMAR: the xarray ops collide with the rcu grammar on C F G I
  M N R S X — xarray ops become LOWERCASE (l=load, s=store,
  e=erase, …) so the legacy rcu corpora parse unchanged; the K
  record identity EXTENDS (never mutates): callback heads living
  in the xa_node pool print `n<node_id>` (the node_id() encoder),
  the callback pool keeps the current form.
  PREDICTIONS (recorded before the first corpus run): (1) the
  QUANTUM discriminator — 20 range-erase node frees complete in
  ONE scripted G today; on the machine ONE R dispatch invokes
  bl = max(10, 20>>7) = 10 frees, RE-QUEUES 10 DONE and RE-RAISES
  (sw 0->1), and the SECOND R drains the rest — a merged harness
  still draining all 20 in one dispatch is the bug; (2) an
  erase-between-G-and-C stamps the batch via `rcu_seq_snap` of
  the LIVE gp_seq: that stamp is BEYOND the in-progress GP's
  endval (what snap guarantees), so THIS GP's C does NOT advance
  it — DONE only at a later C (the exact GP count follows the
  snap/endval arithmetic FIRST-RUN, settled not assumed); a
  mid-GP advance (the scripted step advances unconditionally at
  each G) is the bug; (3) the retired collapse: a mid-GP second
  `request` walks rcu_start_this_gp on the ROOT rnp — the P record
 's rdp gp_seq vs the node column can now DIVERGE (the note's
  __note_gp_changes copies node->gp_seq; rcu_state.gp_seq carries
  the STATE bits) — an implementation mirroring one counter as the
  other cannot reproduce the divergent P columns; (4) control: a
  store/load/erase with NO GP run stays byte-identical to the
  xarray corpus semantics (same tree-shape tokens, same node ids).
  RESULTS (against the frozen C; scenarios-xa.txt carries the
  FIRST-RUN CONFLICTS & RESOLUTIONS block): the merged harness
  landed — 13 xarray fragments + gfp enumspan + the FRAGMENT_PADS
  port + 5 config pins join generate_oracle.py; oracle_main.c gains
  the xarray env blocks (spinlocks/rcu-pointer maps/bitops/slab
  pool/errno), the node-slab pool model, the shared entry-token
  encoder, `head_identity` (pool heads keep the legacy K form;
  xa_node heads print `n<id>`), `xa_dump_state` (O + sw + the
  rcu_state/rnp gp_seq PAIR, T, K, E — no V: the frozen
  radix_tree_node_rcu_free invocations are observed via n_free,
  LIFO id-reuse and the P `n_cbs_invoked` column instead) and the
  `B <cap>` boot; run.sh loops THREE corpora with the per-corpus
  Rust interpreter and the `-DCONFIG_XARRAY_MULTI=1` pin. The Rust
  mirror (rust/kernel/rcu/tests/oracle_dump_xa.rs) drives the
  PRODUCTION xarray over the machine globals; the xarray crate's
  rcu_data env grew to the C harness's g_rcu_cpus[] geometry
  (rcu_data_cpus(); cpu0's slot is one canonical object — the
  standalone 21410-line xarray gate RE-VERIFIED byte-identical).
  (1) CONFIRMED with the count refinement R-2: 13 frees (root +
  12 children), R#1 = exactly 10 + sw 1, R#2 = 3 + sw 0. (2)
  CONFIRMED: mid-GP gen2 stamp 8 > GP1 endval 4 — GP1's R invokes
  ONLY gen1; the mid-GP kick's force_qs leg is SKIPPED by the
  frozen `first_pend_cb == head` guard (R-3; the seam stays quiet);
  GP2's producer is the gp-two-gen W + fresh-erase pattern (R-1:
  G without a producer is the pin's Spurious-wakeup bail, ret 0 —
  the drafted scenarios had that bug, the C did not). (3') the
  gp_seq pair is EQUAL at every op boundary in this grammar (the
  note legs run inside the frozen gp_init between observations) —
  the columns stay separate (the collapse stays retired),
  divergence is unreachable at op granularity under the
  cpu0-kthread model. (4) CONFIRMED plus the xas_nomem retry-leg
  observation (the armed fail is retried to completion under
  GFP_KERNEL). FIRST-RUN Rust-vs-C diff: ZERO lines (738; the
  corpus grew to 740 with the reconciliation comments) — the
  mirror shares the C's contract exactly. Probes: P-A node-cache
  LIFO direction, P-B the kick-guard off-by-one (GP never
  requested), P-C the K-line container_of offset (fail-loud panic)
  — all DETECTED, all reverted byte-identical (md5). Corpora
  8724/1386/740 byte-identical ×8 both sides; rcu host 41 (new
  oracle_dump_xa), workspace 1784.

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
