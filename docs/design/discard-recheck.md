# M-B.35 — the discard row recheck: mixed-kind dispatch through the real discard callers

Register row `discard` (recheck, needs `reclaim smp`): "__slab_free,
barn flush and shrink. Retest flagged and plain caches, failed
detach, page reuse and counters through actual callers." The
`reclaim` recheck landed M-B.34; `smp` is closed. The row closes
with the grace/reclaim/discard cycle (the last open partner before
the cycle rechecks run).

## 1. Contract (pin d88db0af)

- `__slab_free` (mm/slub.c:5801) empties a partial slab; the
  min_partial gate (free_to_partial_list / the fast-path tail) calls
  `discard_slab` (:3571) → `free_slab` (:3555): TYPESAFE caches
  defer via `call_rcu(rcu_free_slab)` (:3565-3566), plain caches
  free INLINE (:3568) — the two-kinds split this recheck drives
  TOGETHER through one queue.
- Dispatch: `rcu_do_batch` invokes DONE cbs in FIFO order at most
  the blimit quantum (tree.c:2613-2615) — the callback FUNCTION is
  per-entry (`rhp->func`), so a mixed Slab/SheafNoBarn batch
  dispatches each entry's own arm (M-B.34 pinned the quantum on a
  homogeneous sheaf batch; the model's `match kind` arms were only
  boundary-pinned by the homogeneous unit tests:
  `rcu_burst_dispatches_blimit_quanta` = all-Slab,
  `rc-quantum-carry/edge` = all-SheafNoBarn).
- Shrink call legs (`free_partial`/`kmem_cache_shrink`) stay
  unit-pinned (`shrink_defers_typesafe_pages_and_preserves_
  ownership_on_queue_failure` with the `RCU_QUEUE_CAP - pending`
  pre-check, `shrink_barn_flush_uses_the_same_typesafe_discard_
  path`, `shrink_flush_overflow_retains_and_retries`) — the corpus
  grammar has no shrink op; recorded slice boundary, not a gap in
  the pin's consumer coverage.

## 2. Recheck audit (drift since the historical gate)

- The historical discard proof (docs/evidence/reclaim/README.md
  §discard) = the free_tests/shrink_tests units + the rc-bulk-
  defer-drain W/X leg — all re-passed unchanged under M-B.33/34
  (stamp-adapted in M-B.33, returned-count inert there).
- No stale queue language found in free.rs/shrink.rs (the
  capacity-gate comments describe count admission — still true
  under stamps; the linked-slab leg absorbs only DISPATCH-time
  excess, per the oracle_main.c bound note).
- Real gap: no corpus shape crossed the quantum with MIXED kinds
  INTERLEAVED INSIDE one quantum-sized batch. The model dispatches
  kinds through a `match` on `RcuKind`; the pin carries the arm
  INSIDE the entry (rhp->func).
- AUDIT CORRECTION R-1 (probe-driven): the claim above as first
  written ("a wrong-arm bug passes both homogeneous scenarios and
  the burst unit") is TRUE only for a UNIFORM wrong-arm. The crude
  unconditional batch-head-kind probe is DETECTED by
  `rc-nested-advance` ALONE (its 2-entry batch mixes Slab then
  SheafNoBarn). What the corpus really lacked is a bug applying a
  kind shortcut only when the batch is QUANTUM-SIZED (`done >
  blimit` — a plausible "big-batch fast path"): every pre-existing
  quantum-shaped batch is kind-ALIGNED (rc-quantum-carry/edge are
  homogeneous sheaves; rc-quantum-mixed's kind boundary IS the
  quantum boundary — batch 1 = the 10 sheaves, batch 2 = the 2
  slabs), so that class survives all eight prior scenarios
  (PROBE-CONFIRMED VACUOUS, §6). Hence the probe-driven addition
  `rc-quantum-interleave`: the kind transition INSIDE a
  quantum-sized batch.

## 3. Scenario (tools/oracle/reclaim/scenarios.txt append)

`rc-quantum-mixed`: on one cpu 2 lane, TEN proven sheaf rounds
(A 40/F×40/R/D — one SheafNoBarn entry each, kmalloc-256,
even-pfn seeds per M-B.34 R-1) THEN `A rcu120 250` + `H rcu120
200` LAST (the rc-bulk-defer-drain calibration: exactly TWO
min_partial-gated Slab deferrals; running it last keeps the round
D 2 drains from touching rcu120 sheaves — zero uncontrolled
entries). `T 0` then three `X` to quiescence. `C rcu120 120 200`
creates the TYPESAFE cache after `I` (grammar order copied from
rc-bulk-defer-drain).

## 4. Predictions (recorded BEFORE the first run)

- P1: pending == 12 at the first X (10 sheaf entries FIFO-first,
  then exactly 2 Slab entries — the 2 is the rc-bulk-defer-drain
  calibration, a partial-list count independent of which pfns the
  blocks are).
- P2: echoes `X 10` / `X 2` / `X 0`: the first batch runs the ten
  SheafNoBarn arms, the second runs both rcu_free_slab arms
  (buddy release observed in the end witnesses); the retired
  full-drain reading predicts `X 12` + `X 0`. A WRONG-ARM dispatch
  (slab entries run as sheaf callbacks or vice versa) diverges the
  Q/V/N end records (a slab never freed, or a sheaf slot misfreed)
  or trips conservation.
- P3: no enqueue outside the 12 (the D 2 legs predate rcu120
  activity; nobarn callbacks free plain-cache slabs INLINE; the
  rcu_free_slab arms go straight to buddy).
- P4: the six existing scenarios' byte regions UNCHANGED (append-
  only corpus; no production change intended by this unit).
- P5: FIRST-RUN Rust-vs-C diff ZERO.

## 5. Verification plan

- reclaim + slub-init + backing run.sh; rcu run.sh skipped
  (nothing in this unit feeds it — no production change unless the
  first run or a probe finds drift; workspace `--exercise` covers
  the test side).
- debug == release on the grown reclaim corpus.
- Probes (cp-backup + copy-back + md5sum -c): P-A wrong-arm —
  route `RcuKind::Slab` through `rcu_free_sheaf_nobarn`'s body
  (expected DETECTED via the Q/V end witnesses: the two rcu120
  slabs never buddy-returned); P-B FIFO order break — dispatch the
  batch from the TAIL (`pending[0]` → `pending[done-1]`) expected
  DETECTED where kinds' effect records interleave or (if echo-only)
  via the wrong-stamp pops; if P-B proves corpus-invisible the
  FIFO arm order stays unit-pinned and the finding is RECORDED,
  not gate-weakened.
- If the audit or probes surface production drift, fix it in this
  unit with its own discriminating scenario.

## 6. Results

- Harness: `ORACLE_MAX_RECS` 2048 → 4096 (whole-file record array;
  the quantum scenarios outgrew 2048. Static test storage — the
  pin's call chain has no such bound; no semantics).
- FIRST RUNS, both diff ZERO against the C oracle with the prior
  corpus byte-preserved: `rc-quantum-mixed` (5786 lines, 4390
  prefix), `rc-quantum-interleave` (7178 lines, 5786 prefix).
  PREDICTIONS VERIFIED: mixed pending 12, echoes `X 10 / X 2 /
  X 0`; interleave pending 16 — inside the recorded range [12,20]
  (10 controlled sheaves + 2 controlled slabs + 4 drain-caused
  Slab deferrals from the later rounds' D 2 legs retiring rcu120
  main-sheaf objects), echoes `X 10 / X 6 / X 0` = `X 10 /
  X (P-10) / X 0` with the kind transition inside batch 1
  (positions 1..5 sheaves, 6.. slabs, tail sheaves).
- PROBES (the §5 plan evolved as R-1 demanded; every mutation
  cp-backup + copy-back + `md5sum -c` reverted byte-identical):
  - P-A uniform wrong-arm (Slab entries dispatched through
    `rcu_free_sheaf_nobarn`'s body, pfn coerced to a sheaf id):
    DETECTED — loud panic.
  - P-B1 (`let head = kind`): identity mutation, not a mutation at
    all — discarded (recorded so it is never counted as a probe).
  - P-B2 UNCONDITIONAL batch-head-kind dispatch: DETECTED on the
    7-scenario HEAD corpus already (rc-nested-advance's 2-entry
    mixed batch) — this produced AUDIT CORRECTION R-1 (§2).
  - P-C BIG-BATCH kind shortcut (`done > DEFAULT_RCU_BLIMIT` →
    the batch's arm chosen once from the batch head, payloads
    per-entry): predicted VACUOUS on the 8-scenario corpus —
    CONFIRMED (survived byte-identical); then DETECTED on the
    interleave corpus (panic: Slab entries through the nobarn
    body). This is the exact witness `rc-quantum-interleave` was
    built for.
  - P-D FIFO break (`pending[..done].reverse()` before dispatch):
    DETECTED — the dump diverges at line 3282 (the carry
    scenario's slab-order witnesses), so FIFO dispatch order is
    pinned by the EXISTING M-B.34 corpus, not a new obligation.
- PRODUCTION DIFF: ZERO. P4/P5 hold — the M-B.33/34 queue machine
  already matches the pin across the mixed-kind domain; the unit's
  contribution is the corpus coverage (two new scenarios) plus the
  R-1 correction of what was actually pinned before.
- Gates: reclaim run.sh PASS (9 scenarios), slub-init DIFF-PASS
  (2583), backing PASS; debug == release == C on the final 7178;
  the rcu corpora are untouched by this unit (no production
  change — the M-B.34 regression run covers them).
