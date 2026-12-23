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

Matrix `reclaim-retention-20261223` (image 73abbaac…) RECORDED:
20/20 golden comparisons PASS but 8/8 boots ended `portprobe
device-drift out of model 0x2` with no completion sentinel — boot
gate stays OPEN (per the script's 2026-12-19 rule cmp PASS ≠
reached-model). Classified environment-driven: the same
pre-retention binary class drifted 15:35-local and completed
15:58-local on 2026-12-23; sustained inference-stack load
coincides with every drift window. Commit 2f0cd50's premature
"20/20 clean" claim is corrected forward in
`docs/evidence/reclaim/README.md`. A drift-free re-run (lower
host load) remains.

Remaining gaps: the matrix must complete (drift-free boots) before
retention claims get payload evidence; grace quiescence; CPU
migration (`offline`); the `context.py --verify` closure harness
(cycle closes together). `ctor` closure waits on `backing`.

Next: matrix record commit (this); `offline` unit (`slub_cpu_dead`
cpuhp registration + `__pcs_flush_all_cpu` with populated sheaves);
drift-free matrix re-run when host load permits; `backing`
(owned page storage — also closes ctor); the existing
`tools/oracle/slub-init` differential still DIFF-PASSes after the
ctor fix (1670 lines) — a byte-digest/clobber-ctor corpus
extension plus a `context.py --verify` JSON wrapper is the
identified closure-harness path.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
