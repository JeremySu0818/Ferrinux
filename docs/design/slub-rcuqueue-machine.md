# M-B.33 — the slub RcuQueue binding over the real machine (G-4d(ii))

Historical evidence. [Reopened checks and current limits](../evidence/repair/README.md).

Active ID `grace`; the last remaining grace-row input (register:
"Replace injected progress with real quiescence and test a reader
spanning enqueue"; docs/design/rcu-grace-slice.md §7 G-4d). The
cycle partner is `reclaim` [recheck].

## 1. The pin fact (the binding being rechecked)

mm/slub.c defers reclamation through the REAL `call_rcu`:
`call_rcu(&rcu_free->rcu_head, rcu_free_sheaf_nobarn)`
(:3070, :3090, :4149), `call_rcu(&slab->rcu_head,
rcu_free_slab)` (:3566, the SLAB_TYPESAFE_BY_RCU leg of
`free_slab` :3554), `call_rcu(&delayed_free->head,
slab_free_after_rcu_debug)` (:2713). So a deferred free is
subject to the WHOLE machine: `__call_rcu_common` stamps the cb
via `rcu_seq_snap(&rcu_state.gp_seq)` (+ the GP kick),
`rcu_segcblist_advance` marks a batch DONE only once the GP its
stamp waits for completed, and `rcu_do_batch` invokes only DONE
cbs in blimit quanta (default 10, re-arming the remainder with
the RCU_SOFTIRQ re-raise). A blocked PREEMPT_RCU reader
(M-B.32 LIVE) can extend the GP its slab waits through.

## 2. The current binding (what the recheck retires)

- C (tools/oracle/slub-init/oracle_main.c, shared by the
  slub-init/backing/reclaim corpora): a FIFO `call_rcu` stub
  (cap 32) + op `X` = a FULL scripted drain ("the GP completion
  itself is the grace row's injected-progress model" — its own
  comment).
- Rust (rust/mm/slub/src/rcu.rs): the safe `RcuQueue` model
  (slub is `forbid(unsafe_code)` — it cannot embed `rcu_head`
  raw links, so the model owns `(RcuKind, completed_gp)` FIFO +
  the linked-slab overflow leg). `synchronize_rcu` (the X mirror)
  advances `completed_gp` by 1 and drains the snapshot count —
  no stamp gating, no quantum, no re-raise, no GP at all.

## 3. Decision (and the escalation path)

DECISION — Option 1, the DIFFERENTIAL binding proof: replay the
slub corpus's enqueue/dispatch SHAPES against the real machine
(both sides) and upgrade the `RcuQueue`/X model where the machine
proves it wrong, keeping the callback-BODY effects pinned by the
existing reclaim corpus (the bodies run identically under the
machine — only the TIMING/binding is at issue here):

- The rcu harness (tools/oracle/rcu) already carries every verb
  the claim needs: `E` enqueues through the production
  `__call_rcu_common` (the real `rcu_seq_snap` stamp + kick),
  `R` dispatches the frozen `rcu_core`/`rcu_do_batch` (quantum,
  re-queue, re-raise — M-B.28), `G`/`C`/`Q`/`F` run GP, and the
  K/V records expose the pending chain and the per-op invoked
  frees with stable head ids. New `# scenario-task slub-*`
  scenarios replay the handoff shapes of
  tools/oracle/reclaim/scenarios.txt (burst enqueue around GP
  boundaries; callback-time nested enqueues; TYPESAFE slab bursts
  of 20+ against the blimit quantum; a blocked reader spanning the
  slab-enqueue so the GP its stamp waits on is extended by the
  G-2/G-3 machinery).
- The Rust mirror side is the SAME task interpreter driving
  production rcu (E/R already do). The production `RcuQueue`
  model is then upgraded to machine-faithful completion
  arithmetic (stamp semantics: a cb enqueued while GP N is in
  progress completes only past GP N's endval — model: the cb
  carries `snap_gp`, `X` completes only entries whose snap
  completed; quantum: blimit; nested-during-dispatch joins the
  next batch — already the model's snapshot rule) and the UPGRADE
  is validated by re-running the slub-init/backing/reclaim
  corpora: they MUST stay byte-identical except where the machine
  legitimately diverges from the retired injected-progress model
  — each such divergence is recorded (old vs new X line), NOT
  silently absorbed (the recheck rule: preserve the original gate
  and inputs; the reclaim row is the review body for them).

ESCALATION (recorded, not assumed): if the model cannot express
an observation the machine produces on the corpus shapes, the
follow-up unit gives the rcu crate a SAFE opaque-token deferral
API (fn-pointer bodies over an index-addressed head pool —
no unsafe leaks into slub) and retires the FIFO for real
machine heads. Option 1 is chosen first because the boundary
(slub `forbid(unsafe_code)`) makes Option-2 integration a
production-API design of its own; the recheck tells us whether
that cost is real.

## 4. Predictions (recorded BEFORE the first run; arithmetic
derived from the frozen legs at scenario-draft time)

- P1 QUANTUM: a 20-pf slab-cb burst whose GP completes, then ONE
  R: exactly blimit = max(10, 20>>7) = 10 frees in V, 10 stay in
  K, sw re-raised; a second R drains the rest (the M-B.30 P-1
  shape — a single dispatch freeing all 20 is the bug).
- P2 STAMP GATE: cbs enqueued DURING GP N (after G, before C)
  are NOT DONE at that C's first R (stamp = snap beyond GP N's
  endval); they free only after the GP matching the snap
  completes (the M-B.30 mid-GP-erase arithmetic, now on slub
  shapes).
- P3 READER EXTENSION: with a blocked reader (c op) on a cpu in
  qsmask, C stays gated (blocked clause, M-B.32); the slab frees
  are correspondingly absent from V until the unblock reports and
  the GP completes — the FIRST G-2/G-3 x reclaim interaction.
- P4 NESTED ENQUEUE: a callback that enqueues (reclaim's
  handoff shape) joins a LATER batch (extraction-before-invoke);
  both sides already hold this rule — a machine-side V ordering
  that runs the nested cb in the same dispatch is the bug.
- P5 MODEL PARITY: after the RcuQueue upgrade, every slub corpus
  X line either stays byte-identical or is a RECORDED
  machine-vs-injected-progress divergence with both numbers; the
  model's `completed_gp`-stamp becomes snap-based and the X drain
  DONE-gated.

## 5. Gates

Four legacy corpora unchanged x8; corpus-task grows (new slub-*
scenarios; first 692 lines byte-preserved); slub-init + backing +
reclaim oracle runs (their OWN corpora, originals) — byte-
identity or recorded divergences per §3; workspace green; task/
slub unit Miri as applicable; debug==release on touched crates;
probes on each new model leg (stamp-gate off, quantum ignored,
reader-clause ignored) each DETECTED + byte-identical revert
(copy-back + md5 protocol — NEVER git-checkout a dirty file,
rcu-reader-block.md §5).

## 5. Results (2026-12-25, M-B.33 landing)

- Machine replay (§3 Option 1) LANDED: three `# scenario-task
  slub-*` scenarios; corpus-task 692 -> 1337 lines, first 692
  byte-preserved; FIRST-RUN Rust-vs-C diff ZERO (and ZERO again
  after the R-1 extension and R-2 reorder). Four-corpus x8
  DIFF-PASS: 8724/1386/740/1337.
- CONFLICT R-1 (midgp, recorded in the scenario file): P13 predicted
  the post-completion `E 10` rides GP2; the machine stamped its batch
  GP3 (a new enqueue's NEXT segment cannot join the GP already
  assigned to the WAIT segment - the burst's E 20 behind a DONE-only
  chain DID ride GP2). The GP3 extension, added after the machine
  corrected the prediction, frees `10:0` at pair 12 12, pinning the
  segment arithmetic.
- CONFLICT R-2 (reader, recorded in the scenario file): the first
  build ran F before the gated C; F consumes the FQS flag, so
  gp_fqs_check_wake co-gated and the blocked clause did not bind
  (probe P-A survived, 0 diff lines). Reordered (C while the Q3
  pair's RCU_GP_FLAG_FQS is still set): the clause alone gates.
- P12/P13(corrected)/P14 VERIFIED on the machine (exact V/K id:fn
  sequences, gp_seq pairs 0/1/4/5/8/12, raise bit 0->1->0 across the
  10+10 quantum split, n_cbs_invoked counters, and the blimit
  kick-raise 10->10000->10 leg on the reader shape).
- Model upgrade: `RcuQueue` stamps = the AWAITED GP (the
  rcu_seq_snap analogue), `gp_open` kick bookkeeping,
  `synchronize_rcu` = advance + DONE-prefix dispatch in
  `DEFAULT_RCU_BLIMIT`(10) `>> 7` quanta (tree.c:417/438/2613-2615);
  the shared C X stub mirrors 1:1 (the injected-progress comment
  retired there). Stamp gating is provably EQUIVALENT to the retired
  snapshot-count rule on the model's whole input domain (stamps are
  non-decreasing; every entry pending when X advances waits exactly
  X's generation or a later nested one) - a stamp-off probe is a
  mutation no input can distinguish, recorded not run; the DIVISOR
  leg's discriminating shape (>1280 pending) is outside the 32-entry
  cap - machine-pinned only.
- P5 PARITY PROVEN: HEAD-built (pre-upgrade) vs upgraded C oracle
  dumps BYTE-IDENTICAL over slub-init 2583 + backing 799 + reclaim
  2193 (max pending per X = 2; no corpus shape reaches the quantum,
  so zero X-line divergences to absorb); the three run.sh gates
  PASS; debug == release == C on all seven corpora.
- Probes: P-A blocked-clause drop (interpreter C gate): VACUOUS on
  the pre-R-2 build, then DETECTED after the reorder (early
  completion trips the F op's gp_in_progress assertion, loud test
  failure); P-B model quantum ignored: DETECTED exactly where
  predicted (rcu_burst_dispatches_blimit_quanta carried pending
  0 != 1; shrink_flush_overflow_retains_and_retries 0 != 22);
  P-C stamp-gate-off: provably equivalent, recorded. Both executed
  probes reverted byte-identical (md5 ab6461142b35..., 606819129c9d
  ...).
- Unit tests: +2 constructions (rcu_burst_dispatches_blimit_quanta,
  rcu_defer_stamps_the_awaited_grace_period) as LEG-D-style
  corpus-inert unit-pinned observation devices; 6 tests adapted to
  machine-faithful timing (quantum-carry drains) and the awaited-GP
  stamp values; nested_slab_callbacks_progress_at_capacity's
  standalone-continuation pin restated as a FIFO-suffix snapshot
  (a standalone suffix is unobservable under quantum batching).
  Every retention/ownership/overflow pin preserved; workspace 1793.
- Escalation (safe opaque-token rcu API): NOT needed - the model
  covers every machine-observable binding fact; slub remains
  forbid(unsafe_code)-clean (zero unsafe in the diff).
- Miri: out of scope for this diff (no unsafe, no interpreter global
  changes; the M-B.32 §5 raw-provenance obligation stands).
