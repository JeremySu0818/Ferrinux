# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Active ID `smp`** (cycle entry: SlubState, CPU sheaves, node
lists, freelist — real IRQ exclusion, lock order, migration,
atomic retries).

```sh
python3 tools/tests/context.py smp mm/slub.c:448-470 rust/mm/slub/src/lock.rs:1-116 rust/mm/slub/tests/lock_tests.rs:1-80
```

Blocked reclaim on smp <cycle closure needs real IRQ exclusion,
lock order and atomic retries exercised by these callers; return
when the smp gate closes>. Blocked discard on smp <IRQ-exclusion
and lock-order evidence for detach/counter claims; return when
smp exercises these callers>.

Done this session: `smp` locking audit (upstream `__slab_free`
:5801-5905 speculative list_lock/ADD_TO_TAIL, `pcs_flush_all`
:3048-3073 detach-then-unlock split, trylock-vs-blocking split —
all matched; inversion structurally impossible) plus two
caller-level list_lock/IRQ-balance pins
(`docs/evidence/smp-locking/README.md`, commit 737c47c). `ctor`
row work item implemented: constructors run IN PLACE inside the
take/`build_slab_freelist` interleave (slub.c:4503-4508,
:3702-3722), scratch bound and `CtorObjectTooLarge` removed,
flat `SlabTable` backing + `object_bytes_mut`; repro and fix in
`docs/evidence/ctor-scratch/` (176 slub + 1721 workspace, fmt,
clippy).

Matrix `reclaim-retention-20261223` (image 73abbaac…): ALL boots
so far end at `portprobe device-drift out of model 0x2` with no
completion sentinel — host-load flake class (the same pre-retention
binary class drifted 2026-12-23T15:35-local and completed 15:58
local; sustained load from the session's inference server since
18:19). Commit 2f0cd50 recorded a premature clean-matrix claim —
correct forward with the real ledger; keep the gate open.

Remaining gaps: the matrix must complete (drift-free boots) before
retention claims get payload evidence; grace quiescence; CPU
migration (`offline`); the `context.py --verify` closure harness
(cycle closes together). `ctor` closure waits on `backing`.

Next: finish the matrix record honestly; re-attempt boots when
host load permits; then `backing` (owned page storage — also
closes ctor) or continue smp legs against `lock_tests`.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
