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
scratch bound + `CtorObjectTooLarge` removed, flat `SlabTable`
backing (docs/evidence/ctor-scratch/, 0dad3d7). `offline` work
item: `slub_cpu_dead`/`slub_cpu_setup` cpuhp callbacks landed —
newest-first registry walk (list_add head-insert,
slab_common.c:257), registration flag set at init_chain step 13,
four pins incl. the list-order mutation check
(docs/evidence/offline-cpuhp/, 180 slub + 1725 workspace, oracle
DIFF-PASS). `smp` barn leg: `barn->lock` spinlock modeled (the
NodeLists pattern) with the `allow_spin` lock/trylock split — the
atomic DECLINE (`None`/`-EBUSY`) reachable through
`__pcs_replace_full_main`; 3 pins incl. mutation check
(`docs/evidence/barn-smp-lock/`, 183 slub + 1728 workspace).
`backing` B2: slab backing is now the buddy-owned page storage —
`buddy::PageData {base_pfn, &mut [u8]}` window owned by
`BuddyObjModel.page_data` (address-keyed, the direct-map mirror);
`SlabTable` byte ops route through it with a coverage preflight +
zero-fill before mutation; the chunk pool, `BACKING_PAGE_CAP`,
`MAX_BACKING_ORDER`, `MAX_SLAB_BYTES`, `BackingPoolExhausted` and
`BackingOrderTooLarge` are retired; pool/file-table/vma stores
hold the window borrow (`into_parts` two-step release); payload
MB11 window is identity RAM `[pfn 1, max_pfn)`. Repro-before/after
captured (17xorder-3 exhaustion gone; freepointer/address paths
share storage); 1730 workspace tests, oracle DIFF-PASS 1670,
clippy `--no-deps -D warnings` clean (four drifted pre-existing
buddy-test lints fixed), payload check+build+`xtask verify` ok
(image sha256 70de8e60); boot matrix deferred to B5 per design §6
(`docs/evidence/backing-owned-pages/`).
`backing` B3: release is byte-silent — `SlabTable::remove(idx)`
dropped its window parameter and zero-fill (now the
`__free_slab` flag-clear tombstone analogue; slub.c:3522-3537
writes no object bytes and the page leaves to the buddy with its
residue for the next owner; the pre-B3 code scrubbed the block
through the window AFTER `free_page`). Repro-before/after in
`docs/evidence/backing-owned-pages/` (0xA5 residue read after
`free_slab`); pool/large consumers re-run unchanged (design §5);
1731 workspace, oracle DIFF-PASS 1670, payload verify ok (image
sha256 d67dd0c9, backing-b3 record). Host load fell to ~7.7 —
the B5 boot matrix (also the drift-free reclaim re-run) goes next
at the committed image.

Matrix `reclaim-retention-20261223`: 20/20 cmp PASS but 8/8 boots
ended `portprobe device-drift out of model 0x2` no completion
sentinel — boot gate OPEN (cmp PASS ≠ reached-model); classified
environment-driven (inference-stack host load); commit 2f0cd50's
premature claim corrected forward in
`docs/evidence/reclaim/README.md` (e896036). A drift-free re-run
remains.

Remaining gaps: drift-free matrix completion for the retention
payload claim; grace quiescence; the `context.py --verify`
closure harness (smp cycle closes together); `ctor`/`pool`/
`large` closure waits on `backing` row closure (B3-B5 remain).

Next: B5 payload boot matrix (20 checks) at the lowered host
load on the committed backing-b3 image (also the drift-free
reclaim re-run — completion sentinel required, cmp PASS alone
never closes); then B4 decision (memmap metadata + `SLAB_CAP`
audit — implement or re-track as its own row; the `backing` row
closes only after B4's outcome plus the matrix, releasing the
`ctor`/`pool`/`large` waits). Reload full context at the new HEAD
first. The `--verify` closure harness (oracle slub-init as the
template) still required for smp-cycle closure; `irq` needs the
nolock-alloc family + irq_work infra; `grace` stays gated on the
scheduler/timers/softirq slice (rcu-callback-slice design §3).

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
