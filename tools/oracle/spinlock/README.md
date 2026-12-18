# M-B.17b.2d — the qspinlock slowpath oracle differential

The C-oracle differential for the Rust qspinlock mirror
(`kernel/locking/spinlock/`, M-B.17b increments 1–2c): the frozen baseline
queued-spinlock (layout + constants + fast path + ACTIVE
`_Q_PENDING_BITS == 8` helpers + MCS arch hooks + per-cpu qnodes +
pv no-ops + `queued_spin_lock_slowpath`, kernel/locking/qspinlock.c +
kernel/locking/qspinlock.h + include/asm-generic/qspinlock*.h +
kernel/locking/mcs_spinlock.h) compiled verbatim on the host and
driven through the SAME scenario corpus as the Rust mirror.

## Determinism model (how a byte-diff of a concurrent primitive works)

The driver (the harness main thread) never takes the lock; worker
threads are virtual cpus with their own qnodes slot. The driver
releases the next actor ONLY after a RENDEZVOUS on the observed lock
word (`W` records) — between rendezvous the system is quiescent (every
parked thread sits in a wait loop that does not mutate the lock word),
so every observable transition is forced and the staged scenarios
dump byte-exact state records (the pending handover, the undo branch,
the pending-loop budget exhaustion, the no-node fallback, the max
node index, decode_tail + the waitqueue link, the FIFO queue handoff,
the node locked/next post-states, the per-cpu counts). The stress
scenarios (s2/s4) are genuinely nondeterministic and dump ONLY
invariants (CS total, the max-concurrency gauge == 1, the quiesced
lock word + counts). run.sh additionally re-runs BOTH sides ×8 and
asserts the dumps are bit-identical across repeats.

## Files

- `generate_oracle.py` — the frozen-fragment extractor (anchor + brace
  balance/span/macro/line modes; the ACTIVE-branch must_contain pins;
  the reference-.config pin set: PARAVIRT_SPINLOCKS/LOCK_EVENT_COUNTS/
  QUEUED_SPINLOCKS_TRACE_CONTENDED_RELEASE/LOCK_STAT/DEBUG_SPINLOCK
  unset, NR_CPUS=64).
- `oracle_main.c` — the harness (the kernel-environment model with
  citations + the per-cpu emulation + the scenario runner + the dump
  emitter). Grammar authority.
- `scenarios.txt` — the shared corpus (grammar header + per-scenario
  hand-derived expectations).
- `run.sh` — generate → gcc (-fms-extensions for the anonymous union
  members) → oracle ×8 → `cargo test -p spinlock --test oracle_dump`
  ×8 → determinism asserts → byte-diff.
- `out/` — generated fragments + dumps + provenance (gitignored; the
  DIFF-PASS capture lives under `docs/evidence/`).

## Result (2026-12-17)

DIFF-PASS: 135 dump lines byte-identical, 8 repeats per side, 10
scenarios. THE ORACLE CAUGHT + THE MIRROR FIXED a REAL mirror bug:
`clear_pending_set_locked` was modelled as fetch_and + fetch_or (two
RMWs); the baseline is ONE atomic halfword store (`WRITE_ONCE(
lock->locked_pending, _Q_LOCKED_VAL)`), and the two-RMW window (bits
0-15 == 0) admitted a fast-path steal → TWO SIMULTANEOUS HOLDERS
(observed as the s2 gauge maxcs == 2, ~50% of pre-fix runs; the C
oracle's frozen store never shows it). The mirror now uses a
single-word CAS loop (indivisible; see the doc-comment in
`rust/kernel/locking/spinlock/src/lib.rs`).
