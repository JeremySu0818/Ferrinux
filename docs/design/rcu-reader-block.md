# Blocked readers: G-2/G-3 (M-B.32)

Status: scoped 2026-12-25. Source: the v7.3.9 pin (d88db0af).
Config: PREEMPT_RCU=y, RCU_BOOST unset, RCU_STRICT absent,
PROVE_LOCKING unset; no expedited GP exists in the harness env
(expmask ≡ 0, expedited_sequence constant, cpu_no_qs.b.exp ≡ 0 —
the g_exp_report seam stays unreachable). Consumers: the grace
row's closure test ("a reader spanning enqueue"), then reclaim.

Corrective note (History has no authority): rcu-grace-slice.md §7
drafted G-2 with `note_blockers`/`rcu_preempt_toggle_reader`/
`gp_connection` — NONE of those exist in this pin. The pinned
machinery is `rcu_preempt_ctxt_queue` (a blkd_state decision
table + the gp_tasks/exp_tasks pointers) documented below; §7's
row is superseded by this document.

## 1. The pinned contract (tree_plugin.h, PREEMPT_RCU=y block)

- `rcu_note_context_switch(preempt)` (:324-374, EXPORT): if
  `rcu_preempt_depth() > 0 && !t->...b.blocked` → rnp :=
  rdp->mynode; under rnp->lock: set blocked=1, blocked_node :=
  rnp, rcu_preempt_ctxt_queue(rnp, rdp); ELSE →
  rcu_preempt_deferred_qs(t). Then the FROZEN rcu_qs() + the exp
  leg (dead) + rcu_tasks_qs (the faithful CONFIG_TASKS_RCU=y
  holdout macro of rcupdate.h:183 over the env task field, which
  is never set — the flavor itself is separately tracked). The
  harness calls this under the
  `c <id> <preempt> <cpu>` op with the target swapped into current
  (the same swap-in discipline as the task row's `d`) and the
  given cpu activated.
- `rcu_preempt_ctxt_queue` (:162-288): blkd_state = (gp_tasks?
  GP_TASKS:0)+(exp_tasks? EXP_TASKS:0)+(qsmask&grpmask?
  GP_BLKD:0)+(expmask&grpmask? EXP_BLKD:0); the decision table
  list_add (head) / list_add_tail / after gp_tasks / after
  exp_tasks; then the FIRST-blocker pointer legs
  (`!gp_tasks && (blkd_state & GP_BLKD)` → gp_tasks := entry,
  + the completedqs WARN). Env: exp_tasks ≡ NULL and expmask ≡ 0
  → the decision space collapses to {0, GP_TASKS, GP_BLKD,
  GP_TASKS|GP_BLKD} (and GP_TASKS never co-occurs with a fresh
  task on a single-node 4-cpu harness except with 2+ blockers).
- `rcu_read_unlock_special(t)` (:751-799) — REPLACES the M-B.31
  fail-loud seam (its g_special_calls counter retires): env
  in_nmi false; preempt_count ≡ 0 → preempt_bh_were_disabled
  false; the harness op runs at irqs-enabled → irqs_were_disabled
  false → the whole if-branch (needs_exp/raise/irq_work) is
  INERT — `rcu_unlock_needs_exp_handling` (:694-746) is frozen
  anyway (all four legs false under the env: exp_tasks NULL,
  expmask 0, STRICT compile-out, BOOST compile-out); control
  falls to rcu_preempt_deferred_qs_irqrestore(t, flags).
- `rcu_preempt_need_deferred_qs` (:600-606):
  `(cpu_no_qs.b.exp || READ_ONCE(t->...s)) && depth == 0` — env
  exp byte 0 → `(s != 0) && depth == 0`.
- `rcu_preempt_deferred_qs(t)` (:616-650): need-check; early-out
  `if (depth > 0) rcu_defer_qs_clear(rdp)` (the tree.h:299 inline
  — REAL (rdp gains the defer_qs_pending int, env-0: the SET legs
  in unlock_special are inert), retiring the old g_dqs stub for
  this site); else irqrestore under local_irq_save.
- `rcu_preempt_deferred_qs_irqrestore(t, flags)` (:476-591):
  defer_qs_pending clear (env no-op); `special = t->...;` if
  `!special.s && !b.exp` → return; s := 0; the need_qs leg
  (STRICT-inert else rcu_qs() — REAL: need_qs IS settable —
  see §2 model note); the exp leg dead; the blocked leg:
  rnp := t->rcu_blocked_node; under lock: empty_norm :=
  !blocked_readers_cgp(rnp); empty_exp (sync_rcu_exp_done: env
  expmask 0 → TRUE — hmm: `sync_rcu_exp_done` returns
  `!rcu_rnp_has_exp_readers`... env-true constant — carried,
  never gates); np := rcu_next_node_entry (:452-460: next==
  &blkd_tasks → NULL); list_del_init; blocked_node := NULL;
  gp_tasks/exp_tasks pointer advance (exp never armed); boost
  legs compile-out; `!empty_norm && !blocked_readers_cgp(rnp)` →
  rcu_report_unblock_qs_rnp(rnp, flags) ELSE unlock.
- `rcu_report_unblock_qs_rnp` (tree.c:2437+): if
  blocked-readers remain || qsmask != 0 → unlock, return; else
  mask := qsmaskinit&grpmask... rcu_report_qs_rnp(mask, rnp,
  rnp->gp_seq, flags) — the FROZEN report_rnp (already a
  fragment, M-B.26) runs for real from the unblock path.
- `rcu_initiate_boost` (!RCU_BOOST #else stub, occ 1): REPLACES
  the g_boost fail-loud seam — force_qs_rnp's
  `qsmask==0 && !list_bl_empty(blkd_tasks)` leg becomes
  reachable with blocked readers + a fully-QSed node; the stub
  is `raw_spin_unlock_irqrestore_rcu_node(rnp, flags)`.

Frozen fragments to add (9): note_context_switch,
preempt_ctxt_queue, preempt_next_node_entry,
preempt_deferred_qs_irqrestore, preempt_need_deferred_qs,
preempt_deferred_qs, read_unlock_special,
unlock_needs_exp_handling, report_unblock_qs_rnp — plus the
INITIATE_BOOST stub swap (frag the !RCU_BOOST #else occurrence)
and rcu_defer_qs_clear (tree.h inline) replacing the g_dqs
stub for the deferred-QS sites (the rcu_core
preempt_need_deferred_qs site at tree.c:2881 goes LIVE too —
the dqs seam retires for the deferred-QS family; the
set_need_resched_current stub stays inert-by-reach (its call
site is the dead unlock_special if-branch) — retire its seam
check ONLY if forceable; else keep as witness).

## 2. Harness model

- blkd_tasks becomes a REAL list (the static head already
  self-links at reset; tasks link via rcu_node_entry — the
  task pool's list heads are INIT_LIST_HEAD'd at boot, so
  list_add/list_del_init run real code).
- rdp gains `int defer_qs_pending` (env 0; DEFER_QS_PENDING/
  DEFER_QS_IDLE frozen consts).
- The `c <id> <preempt> <cpu>` op: swap-in current, activate cpu
  (the Q/S discipline — the post-op sync resets the acting cpu, so
  the cpu TRAVELS with the op; probe finding: a cpu-less c would
  always run on cpu0), run the FROZEN
  rcu_note_context_switch(preempt) for that rdp, sync back,
  restore. cpu defaults to 0. Bounds like d.
- The R record GAINS the blocked-node column:
  `R <id> <nesting> <s-hex> <b> <nq> <eh> <mb> <iscur> <blknode>`
  (`-` when NULL, `n0` when == the root rnp — a pointer fact
  the corpus must observe: gp_tasks identity is otherwise
  unobservable per-task).
- The K record (the cpu0 cblist chain, legacy pool-id format,
  after R+P) makes "callback enqueued inside the blocked reader"
  observable; the legacy `E <cb>` op joins the task grammar
  (call_rcu through the frozen path, acting cpu 0).
- The P record is UNCHANGED (the gp_tasks column already prints
  `rnp->gp_tasks != NULL` — it goes LIVE for the first time).
- gp_init/gp_cleanup/check_blocked_tasks/force_qs_rnp are the
  EXISTING frozen fragments — they start doing real work over
  the non-empty list (gp_tasks := blkd_tasks.next in
  check_blocked_tasks; the cleanup walk).

Model note (need_qs): in this config the need_qs SETTER is only
the S-leg rcu_flavor_sched_clock_irq (tree_plugin.h:307 CLEAR) —
grep the pin: setters are :418 (compile-out STRICT) and the G-3
paths — so need_qs stays 0 in every scenario; the irqrestore
need_qs leg is frozen-but-silent (recorded, like the
credit-path no-ops of G-4a).

## 3. Corpus

Extend scenarios-task.txt (the fifth grammar stays the same file;
(the R record's new column + the K record CHANGE every corpus-
task dump line: this is the recorded grammar extension; the
first run regenerates the C dump from the new harness — the
M-B.30 precedent for O-line extensions).

Scenarios (predictions FIRST, then run). PROBE-TIME CORRECTIONS
(C-only probes at this commit, before any scenario was written —
recorded because they change predictions):

- BOOT-MODEL FACT: the GP boot model's kthread is cpu0, so at `G`
  (rcu_gp_init) cpu0's QS is pre-recorded: qsmask = 1110. cpu0's
  qsmask bit is NEVER set during a GP → a task blocking on cpu0
  computes blkd_state 0 (HEAD add, gp_tasks NOT armed). The
  GP-blocking scenarios therefore run the reader on cpu1..3
  (`c 0 1 1`), with the two-Q discipline visible: the first Q on
  the reader's cpu re-arms norm (note_gp_changes), the second
  clears + reports; gp_tasks stays armed throughout.
- `E` during a GP (even pre-existing in corpus-gp) sets
  gp_flags |= RCU_GP_FLAG_FQS via the frozen __call_rcu_common —
  not an M-B.32 observable (unchanged leg; probes confirmed).
- Boost-leg observability: the frozen !RCU_BOOST initiate_boost
  stub only drops the lock, so the force_qs_rnp boost `continue`
  is machine-invisible; the DISTINGUISHING fact is that the old
  g_boost seam would have exit-3'd the scenario — a boost-leg
  scenario now exits 0.

Scenarios:

Prediction renumber at implementation: this section's P1 (basic) ->
file P6, P2 (spans-gp) -> file P7 (P3 boost folded in), P4
(switch-no-block) -> file P8, P5 (twice) -> file P9; P10
(block-on-a-QSed-cpu, head-add contrast) is new at implementation.
ALL VERIFIED on the C first run (§5).
- task-block-basic: B 2; v v; c 0 1 → blocked=1 blknode=n0,
  nesting stays 2, list has 1 entry, gp_tasks 0 (no GP),
  cpu0 no_qs.norm cleared by the note's rcu_qs (P visible);
  u u → at the outermost unlock the s != 0 → SPECIAL leg live:
  the blocked leg delins, blknode → `-`, gp_tasks stays 0.
  PREDICTION P1: the special() call no longer panics/exits-3 —
  the whole path runs and the roster returns to (0, 0x0, -).
- task-block-spans-gp: B 2; W -10000; E 0; G (GP1: gp_seq 0→1,
  qsmask 1110); v v; c 0 1 1 → cpu1 grpmask 2, qsmask&2 ≠ 0 →
  blkd_state GP_BLKD → list_add_TAIL + gp_tasks := the entry
  (P gp_tasks column 0→1 — FIRST visible gp_tasks); note's rcu_qs
  clears cpu1's norm (P visible); E 1 (enqueue INSIDE the blocked
  reader: joins... PREDICTION P2: the cb lands in NEXT with stamp
  gp_seq+? — observed, never asserted; the K record is new with
  this commit); Q 1 Q 1 Q 2 Q 2 Q 3 Q 3 → qsmask 1110→0 (two-Q
  discipline per cpu; gp_tasks STAYS 1); C → GP1 does NOT DONE
  (blocked_readers gate, ret 0); u u → outermost unlock runs the
  special/irqrestore blocked leg: gp_tasks 1→0, s→0, blocked→0,
  and rcu_report_unblock_qs_rnp (all CPUs QSed, no blocked
  readers left) → rcu_report_qs_rsp → gp_flags |= FQS (P column).
  The GP spans the reader AND the enqueue.
- task-block-boost-force: folded into task-block-spans-gp: the F
  op after qsmask reaches 0 (gp_tasks still armed) walks
  force_qs_rnp's blocked-readers leg into the FROZEN !RCU_BOOST
  rcu_initiate_boost stub. PREDICTION P3: n_force_qs++ and the
  FQS flag cleared, no other machine change (the stub only
  unlocks); the old harness would have exit-3'd here.
- task-switch-no-block: c on a NON-reader → the deferred_qs
  leg: need false, depth 0, no clear (depth==0) → P reds
  unchanged (the machine note... rcu_qs STILL runs — PREDICTION
  P4: cpu0's no_qs.norm clears exactly as with c-on-reader —
  context switches qs REGARDLESS of blocking).
- task-block-twice: c 0 1 twice (the second: blocked already
  set → ELSE-branch deferred_qs → depth>0 → the REAL
  rcu_defer_qs_clear no-op (env 0 → stays 0) — PREDICTION P5:
  no double-queue (the roster/list unchanged after the 2nd c).
- task-block-order (ADDED POST-HOC from a VACUOUS Rust probe —
  see §5): B 3; W -10000; E 0 (the GP kick — M-B.30 R-1: a G
  with no producer is the pin's Spurious-wakeup bail); G
  (qsmask 1110); v; c 0 1 0 (T0 blocks on
  QS-ed cpu0: blkd_state 0 → HEAD add, gp_tasks NOT armed);
  j 1; v; c 1 1 1 (T1 blocks on cpu1 still ON qsmask:
  blkd_state GP_BLKD → TAIL add behind T0, gp_tasks := T1's
  entry — P f7 0→1); u (T1's blocked unlock: np =
  rcu_next_node_entry = the head sentinel → gp_tasks → NULL,
  P f7 back to 0 while T0 STAYS on the list (blknode n0));
  j 0; u (T0 delins, list empty); Q 1 Q 1; Q 2 Q 2;
  Q 3 Q 3 (the two-Q discipline — §3 BOOT-MODEL FACT (
  quiescence for the remaining cpus — design rcu-grace-slice
  §4; an `F` here would only arm the forced tick: FQS forcing
  needs a still-blocked reader — qsmask 14→14→12→12→8→8→0); C (exit
  gate open → gp cleanup; the gp_seq pair advances 1→4 (the
  pre-existing O-1 completion jump), qsmask 0).
  PREDICTION P11: the f7 sequence is 0 (T0's c), 1 (T1's c),
  0 (T1's u), then 0 throughout; the Q ops take qsmask 14→12→8→0 and C advances the gp_seq pair 1→4 via the O-1 +3 completion jump (all VERIFIED on the run). This is the ONLY observation that
  separates the decision table's HEAD and TAIL groups — list
  ORDER is otherwise invisible (R shows per-task slot only,
  K/V are the cblist): with one task blocking, an empty list
  makes head == tail (the P6-P10 scenarios leave a HEAD/TAIL
  swap BEHAVIORALLY EQUIVALENT — probe-detected vacuity, §5),
  and only a non-blocker ahead of a GP-blocker distinguishes
  np = NULL (pin) from np = T0's entry (head-placement
  mutation → f7 would stay 1 after T1's u).

Rust mirror: gp.rs gains the frozen-leg mirrors over a blocked-
task CONTRACT (the RcuTaskState extension: entry identity (the
rcu_node_entry ADDRESS — the u64-addressed lib/list links make
the list node-agnostic: blkd_tasks lives IN the Machine as
next/prev u64 links; the node entries live in the task crate's
Task.rcu_node_entry — stable static addresses, the same trick
as the cblist self-aliasing tails), blocked_node get/set, the
blocked-bit view setter) + note_context_switch/ctxt_queue/
irqrestore/report_unblock_qs_rnp over the Machine; the
oracle_dump_task interpreter adds c/E ops + the K + the
extended R. The `!=`-task-crate storage stays production: the
frozen legs run via task::current()/task pool, the list math
via lib/list semantics on u64 addresses.

## 4. Byte-identity gates

corpus 8724 / corpus-gp 1386 / corpus-xa 740 unchanged ×8 AND
byte-identical vs the Commit-A-era C dumps (blkd list stays
empty there; the g_boost/dqs seam SWAPS re-gated: the gp corpora
fire NEITHER — the frozen !BOOST stub and the real
defer_qs_clear stay unreached there). corpus-task legitimately
grows 162 → 577 (grammar extension: the R column + K/V records +
five new scenarios) → 692 (task-block-order, P11 — §5 probe
P-1); recorded, regenerated, re-frozen ×8, the first 577 lines
byte-PRESERVED (head-cmp vs newtask-B.txt).

## 5. First-run conflicts & resolutions

C-side first run (this commit): predictions P6-P10 (scenarios-task
header) VERIFIED, with three recorded observations:

- O-1 (pre-existing, not attributed): the gp_seq jump at a C
  completion is +3 (1->4, 5->8) — identical shape in the gp
  corpus baselines (gp-two-gen dumps show 1->4). The frozen
  cleanup/future-cleanup arithmetic; scenarios record it.
- O-2 (pre-existing): E during a GP sets gp_flags |= FQS (the
  frozen __call_rcu_common urgency leg) — also visible in
  corpus-gp baselines.
- O-3: the spans-gp E 2 cb (the GP2 requester, stamped when
  gp_seq was already 4) is STILL on the chain at the final R
  (invoked: only 1:1 — the blocked-reader cb). Consequence of the
  +3 jump (O-1) vs the segcblist advance arithmetic: the E 2
  request's GP (gps 5->8) completes one counter-jump short of the
  stamp it waited for. Existing frozen legs (call_rcu/segcblist/
  gp_cleanup), exercised for the first time in this
  request-while-even pattern; the corpus records the fact; no
  M-B.32 code participates.
- S 1 0 raises the sw bit via rcu_pending (P si column 0->1,
  consumed by the scenario's first R) — pre-existing G-4c leg.

Rust-side first run (Commit B): FIRST-RUN DIFF ZERO on all four
corpora (8724/1386/740/577, ×8; the Rust task dump == the C's
newtask-B.txt). Then:

- Probe P-1 (move the single `RCU_GP_BLKD` value TAIL_CASES ->
  HEAD_CASES in the decision table): FIRST RUN PASSED —
  VACUOUS. The P6-P10 scenarios queue at most ONE blocker per
  list and the blkd_tasks ORDER has no effect except through
  the gp_tasks pointer column and the blocked_readers non-empty
  test (R/K/V print per-task slots and the cblist, never the
  list walk) — with a single-element list head == tail. The
  missing observation: a mixed list (non-blocker queued at the
  HEAD, then a first GP-blocker at the TAIL) whose blocker
  unblocks FIRST — gp_tasks advances to NULL (pin) vs the
  non-blocker's entry (mutation). Added scenario
  task-block-order with prediction P11 recorded FIRST (§3):
  re-gate ZERO diff at 692 lines; probe again → DETECTED
  (4 P lines: the f7 column stays 1 after T1's unlock — the
  recorded counterexample now lives in the corpus).
- Probe P-2 (drop the `gp_tasks` arm in preempt_ctxt_queue):
  DETECTED (56 diff lines — the f7 column + the C-gate timing
  downstream).
- Probe P-3 (`rcu_preempt_blocked_readers_cgp` → false: the
  blocked clause ignored in the C verb / fqs_check_wake /
  check_blocked_tasks): DETECTED (12 diff lines — the gp_seq
  pair advances at the C op while a reader still blocks).
  All probes reverted byte-identical (md5
  e1e5f770e4e6a351e68771e90136dd67; cp-back + md5sum -c
  protocol).
- INCIDENT (recorded): the FIRST P-1 revert used
  `git checkout -- gp.rs` on the DIRTY file — that restores
  the HEAD version and destroyed the uncommitted Commit-B gp.rs
  (protocol: revert a probe by inverse edit or a recorded
  copy-back + md5 check, NEVER checkout a dirty file). The work
  was recovered BYTE-IDENTICAL by replaying the 38 completed
  edit-tool operations recorded in the session storage onto the
  HEAD version; the reconstructed pre-probe md5 matched the
  probe-baseline md5 exactly; every gate above re-ran on the
  recovered file.
- Miri / Stacked Borrows: `cargo +nightly miri test -p task`
  CLEAN (6/6 — the task-pool entry links are u64 addresses,
  provenance-clean through int-casts). Miri over the corpus
  interpreters flags the harness-model GLOBAL accessors
  (gp::gp_state()/rcu_data_this_cpu()/rcu_data_cpus() return
  `&'static mut`; a Unique retag on a later accessor call
  invalidates pointers stored earlier INSIDE the RcuData
  global — the cblist tails' self-aliasing): PRE-EXISTING at
  the committed M-B.30 corpus-xa interpreter (the same
  E→call_rcu→enqueue chain fails identically there), a
  single-threaded C-sound model. The grace-line precedent keeps
  Miri on the crate unit tests; the interpreters are gated by
  the byte-diff corpora. A raw-provenance pass (UnsafeCell
  raw_get roots, or u64-addressed tails) is recorded as a
  FUTURE hardening obligation, not closed here.
- Profile gates: debug == release dump-identical for all four
  corpora (the PREEMPT_COUNT const is profile-relevant), and
  the RELEASE dumps are byte-identical to the C.
