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
`ctor` work item: ctors run IN PLACE in the take/
`build_slab_freelist` interleave (slub.c:4503-4508, :3702-3722),
scratch bound + `CtorObjectTooLarge` removed
(docs/evidence/ctor-scratch/, 0dad3d7). `offline` work item:
`slub_cpu_dead`/`slub_cpu_setup` cpuhp callbacks landed,
newest-first registry walk, four pins
(docs/evidence/offline-cpuhp/, c4e0ac1). `smp` barn leg:
`barn->lock` spinlock modeled, `allow_spin` lock/trylock split,
DECLINE reachable through `__pcs_replace_full_main`; 3 pins
(`docs/evidence/barn-smp-lock/`, f07e37f).
`backing` B2 (4fb55e1): slab backing is the buddy-owned page
window (`BuddyObjModel.page_data`, address-keyed); chunk pool +
its caps/errors retired; pool/file-table/vma stores hold the
window borrow.
`backing` B3 (f601258): release is byte-silent —
`SlabTable::remove(idx)` is the pure tombstone; residue belongs
to the next owner (slub.c:3522-3537). 1731 workspace, oracle
DIFF-PASS 1670, payload verify ok (image sha256 d67dd0c9).
Details: `docs/evidence/backing-owned-pages/`.

BOOT-ENVIRONMENT DRIFT ROOT-CAUSED (37ab9f8, `docs/evidence/
qemu-atapi-identify-drift/`): host QEMU 11.1.4 -> 11.2.0 changed
the ATAPI IDENTIFY words 80/93 (`ata_id_is_sata` true ->
`knobble` false) and the portprobe guard correctly fail-louds;
control pair (same payload binary b61e507a) drifts under 11.2.0,
completes under pinned 11.1.4. Host untouched: pinned binary at
`~/ferrinux-ref/qemu-11.1.4/`; `run_kernel.sh` honors
`FERRINUX_QEMU`; every boot gate must set it. The earlier
"host load" classification was wrong (failed at load ~9).

Matrix `reclaim-retention-20261223` + `backing-b3`: cmp PASS
20/20 but NO completion sentinel (drift) — boot gates OPEN;
re-runs under `FERRINUX_QEMU` pending; 2f0cd50's premature claim
corrected forward in `docs/evidence/reclaim/README.md`.
(The first pinned re-run of the B3 image is kept as a drift
witness: `matrix-backing-b3-pin1114-attempts.txt` — two cells
ended without the sentinel; superseded by the B4a matrix below.)

`backing` B4a (this commit): the slab record moved INTO the
memmap (`slub::slabmem`, design §7.2 slot map): membership = the
`PGTY_slab` cast, order via the buddy compound mirror
(`prep_compound_page` writes it on `__GFP_COMP`), `init_slab` =
the `allocate_slab` record init, `free_record` (the `__free_slab`
pair) runs BEFORE `model.free_page` and the buddy free's
`page_type` reset IS `__ClearPageSlab` (no tombstone).
`SlabTable`/`SLAB_CAP`/`SlabTableOverflow` DELETE; pool +
file-table + mm stores hold the model borrow (record ops take
`&mut BuddyObjModel`); `virt_to_slab` maps the `pfn_valid`-miss
to `SlabNotFound`. 129-slab record-leg pin green; 1732 workspace
tests, oracles 1670/260/558 byte-identical, clippy 6-crate
clean, payload image sha256 3d89db94; matrix
`backing-b4a-pin1114` **PASS 20/20** sentinel-complete under the
pinned QEMU (details `docs/evidence/backing-owned-pages/`).

Remaining gaps: sentinel-complete matrix for the reclaim
retention run; grace quiescence; the `context.py --verify`
closure harness (smp cycle closes together); `ctor`/`pool`/
`large` closure waits on `backing` row closure (B4b + B5 remain).

Next: B4b (partial chains at `slab_list` @16/@24 — retire
`NODE_LIST_CAP`, the >64-partial pin); then the B5 row-scope
matrix; the `backing` row closes only after B4 + B5, releasing
the `ctor`/`pool`/`large` waits. Reload full context at the new
HEAD first. The `--verify` closure harness (oracle slub-init as the
template) still required for smp-cycle closure; `irq` needs the
nolock-alloc family + irq_work infra; `grace` stays gated on the
scheduler/timers/softirq slice (rcu-callback-slice design §3).

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
