# M-B.34 — the reclaim row recheck: quantum dispatch through the real consumers

Register row `reclaim` (recheck, needs `discard grace`): "RcuQueue,
flush_rcu_free and sheaf callbacks. Preserve pending work and
ownership on overflow, callback failure and requeue." All inputs are
live: `grace` landed its last input in M-B.33 (the machine binding,
docs/design/slub-rcuqueue-machine.md §5); `discard` remains open —
the three rows close as a cycle after each direction runs
(docs/engineering/context.md dependency closure).

## 1. Contract (pin d88db0af)

- Enqueue legs: `free_slab` → `call_rcu(rcu_free_slab)`
  (mm/slub.c:3565-3566); `flush_rcu_sheaf` and the dead-cpu drain →
  `call_rcu(rcu_free_sheaf_nobarn)` (mm/slub.c:4148-4149,
  :3089-3092); the R seed is the `__kfree_rcu_sheaf` FULL-spare
  promotion (mm/slub.c:6216-6224).
- Dispatch leg: `rcu_do_batch` extracts the DONE segment and invokes
  at most `bl = max(DEFAULT_RCU_BLIMIT=10, len >> 7)` callbacks
  (tree.c:2613-2615), counting each invoke into `rdp->n_cbs_invoked`
  and RETURNING the invoked count (tree.c:2684, `static int
  rcu_do_batch` — the count drives the caller's reschedule decision).
  Quantum excess stays DONE on the list for the next pass.

## 2. Recheck findings (drift left by M-B.33)

- F-1 (production API): `slub::rcu::synchronize_rcu` drains but
  returns `()`. The corpus X echo is therefore still produced from a
  `pending_len()` SNAPSHOT in the interpreter
  (rust/mm/slub/tests/slub_init_oracle_dump.rs `RcuAdvance`), with
  the retired comment "whose loop dispatches exactly the FIFO
  snapshot". After M-B.33 dispatch is `min(done, quantum)` — the
  snapshot is wrong whenever `done > 10`. Invisible so far only
  because no corpus crossed the quantum (max pending per X = 2).
  Fix: the operation RETURNS the dispatched count (the `rcu_do_batch`
  return leg above); the interpreter echoes it (matching the C stub,
  which already echoes its dispatched `n`).
- F-2 (docs): the reclaim grammar header (tools/oracle/reclaim/
  scenarios.txt) still says "GP completion itself stays the grace
  row's injected-progress model — recorded" and describes the X op as
  the "FIFO snapshot" dispatch — retired by M-B.33's shared C stub
  (tools/oracle/slub-init/oracle_main.c case 'X'). Header rewritten
  to the machine-faithful description.
- All register-obligation legs keep their unit pins (overflow:
  `rcu_queue_overflow_fails_loud`, `flush_rcu_free_overflow_retains_
  slot`; requeue: `flush_rcu_free_overflow_retry_defers_and_frees_
  once`, `shrink_flush_overflow_retains_and_retries`,
  `pcs_flush_all_failed_spare_flush_restores_slots`; callback
  failure: `sync_rcu_callback_failure_preserves_pending_fifo`;
  nested enqueue: `sync_rcu_nested_slab_free_waits_next_gp`;
  quantum: `rcu_burst_dispatches_blimit_quanta`; stamps:
  `rcu_defer_stamps_the_awaited_grace_period`). The recheck adds the
  QUANTUM leg to the corpus side (it was machine-pinned only) and
  pins the returned-count leg with assertions.

## 3. Scenarios (tools/oracle/reclaim/scenarios.txt append)

`rc-quantum-carry` (13 rounds) and `rc-quantum-edge` (11 rounds),
kmalloc-256 (NOT `SLAB_TYPESAFE_BY_RCU` — empty slabs free INLINE, so
nothing but sheaves can enter the queue). Seed profile copied from
`rc-advance-nobarn` (9 o0 + 6 o1 + I + 61 o0). Then `T 2` and 11/13
identical rounds, each exactly the proven nobarn cycle:
`A kmalloc-256 40`; `F kmalloc-256` ×40; `R kmalloc-256 2` (FULL
spare → `rcu_free`); `D 2` (dead-cpu drain: `rcu_free` →
`call_rcu(rcu_free_sheaf_nobarn)` — exactly one entry per round).
Finish `T 0` and three bare `X` to quiescence.

## 4. Predictions (recorded BEFORE the first run)

- P1: each round enqueues exactly ONE queue entry (R/D pair), so the
  live queue is 13 (resp. 11) at the first X — inside the 32 cap.
- P2: X echoes split at the quantum: carry → `X 10`, `X 3`, `X 0`;
  edge → `X 10`, `X 1`, `X 0`. The retired snapshot/full-drain
  readings predict `X 13` + `X 0` (resp. `X 11`) — the FIRST X line
  is the discriminator. (GP1 opens at the first D and completes at
  the first X; all 11/13 entries are stamped GP1; the carried tail
  is DONE for the second X at gen 2.)
- P3: no callback enqueues (nobarn bodies free non-TYPESAFE slabs
  inline — the rc-nested TYPESAFE re-entry leg is unchanged); the
  harness conservation check passes at every X with the carried
  entries still owned by the queue.
- P4: the existing five scenarios' byte regions are UNCHANGED (their
  max pending per X is 2 ≤ 10, so snapshot == dispatched there —
  F-1's fix is corpus-invisible below the quantum); the slub-init and
  backing corpora stay byte-identical (the signature change touches
  only the X arm).
- P5: FIRST-RUN Rust-vs-C dump diff ZERO.

## 5. Verification plan

- `tools/oracle/reclaim/run.sh` (C vs the production mirror over the
  same corpus) + `slub-init` and `backing` run.sh unchanged +
  `tools/oracle/rcu/run.sh` (untouched corpora, regression).
- debug == release dumps on all three slub corpora (incl. grown
  reclaim corpus).
- Probes (cp-backup + copy-back + `md5sum -c`, never git-checkout a
  dirty file): P-A production quantum ignored (`done.min(quantum)` →
  `done` in `synchronize_rcu`) — expected DETECTED at the first X of
  both new scenarios (13 dispatched vs 10); P-B `done_prefix` stamp
  gate made strict equality (`<=` → `==`) — expected DETECTED at the
  second X (`X 0` with the 3 carried entries stuck vs `X 3`); P-C
  interpreter echo back to the `pending_len` snapshot — the new
  scenarios' first-run gate is itself this probe's detector (record,
  no separate run).
- `--exercise` workspace log + `--review`; unit tests gain the
  returned-count assertions (no new constructions needed).

## 6. Results (2026-12-25, M-B.34 landing)

- Machine replay LANDED: corpus 2193 -> 4390 lines, first 2193
  byte-preserved; the existing five scenarios' records are
  UNCHANGED by the new scenarios and the echo fix (P4).
- P1/P2/P3 VERIFIED on the machine FIRST RUN: `rc-quantum-carry`
  echoes `X 10` / `X 3` / `X 0` and `rc-quantum-edge` `X 10` /
  `X 1` / `X 0` on the C oracle, Rust-vs-C dump diff ZERO (4390
  lines); the conservation check passes at every mid-drain X with
  the carried entries queue-owned (P3).
- CONFLICT R-1 (recorded in scenarios.txt): with the ic6-
  consecutive seed profile the X lines matched exactly but the Q
  buddy witness diverged (26 50 0 vs 26 44 3; 25 51 0 vs 25 47 2 —
  SAME free page totals). Root cause: the mirror's free path is the
  production `__free_one_page` merge while the harness buddy is the
  documented exact-order FIFO stub WITHOUT merging ("the block's
  parent buddy is never PageBuddy in this fixture") — a fixture
  precondition the ic6 scenarios preserve by history, which this
  free-everything shape violated. Merge/split fidelity is the
  backing corpus's slice (it stays verified there — the backing
  gate re-passed unchanged); the scenario moved inside the
  fixture's faithful domain (even-pfn seeds; the quantum
  discriminator is pfn-independent). Re-run: diff ZERO.
- Probes (cp-backup + copy-back + md5 -c; md5 715fa979...,
  b16d6a88...): P-A production quantum ignored — DETECTED as the
  predicted retired reading (`X 13`+`X 0`, `X 11`+`X 0`); P-B
  `done_prefix` stamp gate made strict equality — DETECTED (the
  carried tail STUCK: second X echoes 0 vs 3, and the end witnesses
  shift, Q 30 46 0 / V 147456 — the leaked sheaf retention legs);
  P-C interpreter echo back to the `pending_len` snapshot —
  DETECTED (`X 13`/`X 11` first lines only, the F-1 drift made
  loud). All reverted byte-identical.
- F-1 FIXED in production: `synchronize_rcu` returns the dispatched
  count (the `rcu_do_batch` return leg, tree.c:2684); the
  interpreter echoes it (the C stub always did); the burst unit
  test asserts 10 then 1. F-2 FIXED: the grammar header now
  describes the machine-faithful X.
- Gates: reclaim run.sh PASS (7 scenarios) + slub-init 2583
  DIFF-PASS + backing PASS (shared mirror — signature change
  inert there, P4); four rcu corpora regression DIFF-PASS;
  debug == release == C on all three slub corpora (reclaim 4390);
  workspace green (see the exercise log).
