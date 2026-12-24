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

`backing` B4a: slab record IN the memmap (`slub::slabmem` §7.2):
membership = `PGTY_slab` cast, order via the buddy compound mirror,
`free_record` BEFORE `free_page`, buddy `page_type` reset IS
`__ClearPageSlab`. `SlabTable`/`SLAB_CAP` DELETE; stores hold the
model borrow; image sha 3d89db94; matrix b4a-pin1114 20/20.

`backing` B4b (this commit): partial chains ON the records
(slab_list cells @16/@24, `PARTIAL_NULL` links, `resolve_list_link`
catchers + `ListCorrupt`); `NodeLists` = boundaries + `nr_partial`
(array, `NODE_LIST_CAP`/`NodeListOverflow`, `rebuild_partial`, the
`alloc_from_new_slab` capacity preflight DELETE); set/clear_node_
partial_state PAIRS inside add/remove; `bulk_move_partial_prefix` +
`splice_partial_tail` move the links (pc = chain); shrink = the
pin's chain surgery (bucket-0-first HEAD splice, per-bucket LIFO).
>64 pins: n1 100-chain, bk3 take@100, `__slab_free` TAIL #101.
1732 workspace, oracles 1670/260/558, clippy 6-crate, image sha
47c30886; matrix `backing-b4b-pin1114-r2` 20/20 sentinel-complete
(r1 = host-load RTC flake witness). Gate detail in
`docs/evidence/backing-owned-pages/`.

Remaining gaps: sentinel-complete matrix for the reclaim
retention run; grace quiescence; the `context.py --verify`
closure harness (smp cycle closes together); `ctor`/`pool`/
`large` closure waits on `backing` row closure (B5 remains).

Next: the B5 row-scope closure — the payload window already boots
every matrix lineage since B4a; re-verify the boot gates at row
scope (this B4b matrix counts toward it) and close the `backing`
row, releasing the `ctor`/`pool`/`large` waits. Reload full context
at the new HEAD first. The `--verify` closure harness (oracle
slub-init as the template) still required for smp-cycle closure;
`irq` needs the nolock-alloc family + irq_work infra; `grace` stays
gated on the scheduler/timers/softirq slice (rcu-callback-slice
design §3).

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
