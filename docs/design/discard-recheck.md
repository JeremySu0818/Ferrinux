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
- Real gap: no corpus shape crossed the quantum with MIXED kinds.
  The model dispatches kinds through a `match` on `RcuKind`; the
  pin carries the arm INSIDE the entry (rhp->func). A wrong-arm
  bug (e.g. dispatching every entry through its position's
  expected kind) passes both homogeneous scenarios and the burst
  unit. This is the counterexample this unit adds.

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
