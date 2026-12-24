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

Done this session: `smp` locking audit + two caller-level
list_lock/IRQ-balance pins (docs/evidence/smp-locking/, 737c47c).
`ctor`: ctors run IN PLACE in the take/`build_slab_freelist`
interleave (slub.c:4503-4508, :3702-3722); scratch bound +
`CtorObjectTooLarge` removed (docs/evidence/ctor-scratch/,
0dad3d7). `offline`: `slub_cpu_dead`/`slub_cpu_setup` cpuhp
callbacks, newest-first registry walk, four pins
(docs/evidence/offline-cpuhp/, c4e0ac1). `smp` barn leg:
`barn->lock` spinlock modeled, `allow_spin` lock/trylock split,
DECLINE reachable through `__pcs_replace_full_main`; 3 pins
(`docs/evidence/barn-smp-lock/`, f07e37f).
`backing` B2 (4fb55e1): slab backing is the buddy-owned page
window (`BuddyObjModel.page_data`); chunk pool + caps retired.
`backing` B3 (f601258): release is byte-silent (pure tombstone).
Details `docs/evidence/backing-owned-pages/`.

BOOT DRIFT ROOT-CAUSED (37ab9f8, `docs/evidence/qemu-atapi-identify-drift/`): host QEMU 11.1.4 -> 11.2.0 changed ATAPI IDENTIFY words 80/93; the portprobe guard fail-louds correctly. Host untouched: pinned binary at `~/ferrinux-ref/qemu-11.1.4/`; `run_kernel.sh` honors `FERRINUX_QEMU`; every boot gate must set it. The earlier "host load" classification was wrong (failed at load ~9).

Matrix `reclaim-retention-20261223` + `backing-b3`: cmp PASS
20/20 but NO completion sentinel (drift) — boot gates OPEN;
2f0cd50's premature claim corrected forward in
`docs/evidence/reclaim/README.md`. (B3-image pinned re-run kept as
drift witness: `matrix-backing-b3-pin1114-attempts.txt`.)

`backing` row **CLOSED (this commit, B5)**: slab bytes are the
buddy-owned page window (`PageData`; arch-island identity slice,
wired with B2); metadata is the memmap record (`slabmem`:
PGTY_slab cast, order via the compound mirror, `free_record`
before `free_page`); the partial chain rides `slab_list` @16/@24
(`PARTIAL_NULL` pfn links, `ListCorrupt`/`DetachBeyondEnd`
catchers; set/clear_node_partial_state pairs inside add/remove;
shrink = the pin's chain surgery). Chunk pool, `SlabTable`/
`SLAB_CAP`, `NODE_LIST_CAP` and every capacity preflight are
DELETE (zero live-code sweep). Mapping/fallback/release legs green
under pressure (backing_tests, al2/al3, bk4; oracles 1670/260/
558); matrix `backing-b5-closure` 20/20 first-attempt sentinel-
complete (image 47c30886; b4a/b4b lineages + r1 flake witnesses
preserved). Narrative: `docs/evidence/backing-owned-pages/`.

Remaining gaps: sentinel-complete matrix for the reclaim
retention run; grace quiescence; the `context.py --verify`
closure harness (smp cycle closes together); `pool`/`large`
rechecks now ride their `discard`/`ctor` legs, not `backing`.

Next: close the smp cycle — the `--verify` closure harness
(oracle slub-init as the template) plus real IRQ exclusion, lock
order and atomic retries exercised by smp callers; reload full
context at the new HEAD first. `irq` needs the nolock-alloc
family + irq_work infra; `grace` stays gated on the
scheduler/timers/softirq slice (rcu-callback-slice design §3).

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
