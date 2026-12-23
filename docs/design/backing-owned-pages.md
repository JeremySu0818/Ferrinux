# M-B.22 — slab backing through owned page storage (design)

Baseline: pinned v7.3.9 (`/home/jeremy/ferrinux-ref/linux`). This
slice retires the `SlabTable` **bounded backing pools** (the
`BACKING_PAGE_CAP` chunk pool + first-fit allocator) in favour of
the **buddy-owned page blocks themselves** carrying the slab
bytes — the register row "Buddy and SlabTable. Replace bounded
chunk and metadata pools with owned page storage. Verify mapping,
fallback and release under pressure." Metadata relocation
(`struct slab` in the memmap) is a LATER increment (§5 B4); the
row stays `work` until B1-B3 land and the metadata gap is either
closed or explicitly re-tracked.

## 1. Baseline config reality (reference .config — the pin set)

| symbol | value | consequence |
|--------|-------|-------------|
| CONFIG_SLUB | y | the SLUB paths below are the live ones |
| CONFIG_SLUB_DEBUG | y | `setup_slab_debug` poison compiles; the golden path keeps it recorded no-op (existing convention) |
| CONFIG_SLAB_FREELIST_RANDOM / _HARDENED | unset | freepointers are raw — already modeled |
| CONFIG_MEMCG | unset | `account_slab` = the vmstat delta only (slub.c:3419-3429); objexts dead |
| slub_max_order | default = `PAGE_ALLOC_COSTLY_ORDER` (3) | no oo-order above 3 through `calculate_order` (geometry.rs `OrderConfig` — already pinned) |

## 2. Baseline surface (source evidence)

- `allocate_slab` (mm/slub.c:3447-3505): compose gfp (:3459-3469);
  `alloc_slab_page(alloc_gfp, node, oo, allow_spin)` (:3470); on
  NULL → `oo = s->min; alloc_gfp = flags;` retry (:3471-3477),
  `stat(ORDER_FALLBACK)` (:3478), still NULL → return NULL
  (:3479); init `slab->counters/objects/slab_cache` (:3482-3490);
  **`start = slab_address(slab)` (:3493) — the slab's byte range
  IS the page block's direct-map address**; `account_slab`
  vmstat (:3501). Already mirrored (slab.rs:1426 incl. the
  fallback) — the ORDER_FALLBACK outcome is exercised.
- `alloc_slab_page` → `alloc_pages(gfp, oo_order(oo))`: the page
  block comes from the buddy; **there is no side pool of slab
  bytes anywhere upstream**: object addresses live at
  `page_address(page) + i * s->size`, freepointers and ctor
  writes are direct-map stores.
- `__free_slab` (:3522+): `unaccount_slab` (vmstat reversal) +
  `__free_pages(page, order)` — release = returning the SAME page
  block to the buddy; no pool bookkeeping.
- `struct slab` metadata: embedded in the page `memmap`
  (`slab->slab_cache` — `virt_to_slab` reads the head page);
  the metadata count is bounded by memory, never by a table size.

## 3. The model today (live-verified divergences)

`allocate_slab` (slab.rs:1426) allocates the page block from the
buddy model (`alloc_slab_page` → `get_page_from_freelist`,
slab.rs:1372) and then `table.insert` claims a contiguous
**first-fit run from a SECOND, bounded store**:
`SlabTable::chunks: [u8; PAGE_SIZE * BACKING_PAGE_CAP]` (128
pages, slab.rs:391) + `chunk_owner` + `find_chunk_run`
(slab.rs:421) + `SlabError::BackingPoolExhausted` (:221, raised
:553; pinned by slab_tests.rs:1127). Divergences:

1. **Double ownership**: one slab occupies a buddy page block
   (pfns, memmap state) AND a pool run (bytes); they can exhaust
   independently. 17 order-3 slabs (136 chunks < the 128-entry
   metadata table) FAIL `BackingPoolExhausted(8)` while the
   buddy still has pages — a failure upstream cannot produce.
2. **Graceful-OOM masking**: upstream page exhaustion surfaces
   as `new_slab → NULL → ___slab_alloc → NULL` (already modeled
   for the buddy side); the pool adds an in-slab hard error
   instead.
3. **Boundedness mismatch**: `BACKING_PAGE_CAP` (128 pages) and
   `MAX_BACKING_ORDER`'s `BackingOrderTooLarge` guard are model
   constants, not pin constants.
4. Metadata: `[SlabEntry; SLAB_CAP]` (128) side table vs the
   memmap's per-page records (B4).

## 4. Mirror decision

- **Option A** (`SlubState<'w>` borrowing a window): lifetime
  ripples through every slub user (1728 workspace tests + the
  payload's `static mut MB13E_SLUB_STATE` + the oracle dump).
  Rejected: maximal churn for the same storage semantics.
- **Option B (chosen)**: the **buddy model owns the byte window**.
  `BuddyObjModel<'a>` (page_alloc objfree.rs:281) already carries
  borrowed host storage (`PageArena<'a>` memmap) and the payload
  builds it in the arch unsafe island
  (`static mut MB11_OBJ_MODEL: MaybeUninit<BuddyObjModel<'static>>`).
  Add a sibling owned window `PageData { base_pfn: u64, bytes:
  &'a mut [u8] }` sized EXACTLY to the model's managed page span:
  byte access keyed by address — `bytes[addr - (base_pfn<<12)]` —
  one consistent address space, mirroring the direct map (§2
  :3493). `SlabTable` keeps metadata entries only; the chunk
  pool, `chunk_owner`, `find_chunk_run` and
  `BackingPoolExhausted` are retired (no third storage to
  exhaust: a slab's bytes exist exactly while the buddy holds the
  block — `free_slab` needs no window release, §2). `SlubState`
  stays non-generic and `SlubState::new` stays `const` (the
  window is NOT in the state — it travels with the model that
  every production caller already passes; the payload .bss static
  shrinks by the retired 512 KiB array); `alloc_from_new_slab`/
  `__slab_free`/freelist sites take one more `&mut PageData`/
  `&mut model` parameter.
- Host tests: leak the window buffer over the seeded pfn span
  (the `sparse_backing` `std::mem::forget` pattern, flush_tests
  :44). Payload: window = the zone's identity/direct-map slice
  built in the same arch island as the `PageArena` roots (the
  slice construction stays the arch unsafe island; slub keeps
  `#![forbid(unsafe_code)]`).
- Freepointer bytes, `object_bytes_mut` (the ctor window —
  docs/evidence/ctor-scratch/) and the `write_bytes`/`read_into`
  surface retarget to the window with identical addressing
  arithmetic; the slub-init oracle is unaffected (its dump
  records object addresses as offsets from the window base —
  storage-agnostic; DIFF-PASS must hold byte-for-byte, 1670
  lines).

## 5. Increments

- **B1 (this doc)**: design + pin set (file exists ⇒ done).
- **B2**: `PageData` in page_alloc (constructor over a caller-
  supplied slice, window bounds fail-loud) + the SlabTable
  retarget + caller threading; DELETE the chunk pool. Repro
  before/after: the 17×order-3 distinguishing input (§3.1) —
  before `BackingPoolExhausted(8)` at the 17th insert, after all
  17 succeed and only genuine buddy exhaustion yields
  `new_slab → None` (the graceful path the ___slab_alloc legs
  already model). Mapping pin: an object's byte position equals
  `addr - window_base` (internal memory path), asserted against
  the external `write_bytes/read_into` roundtrip.
- **B3**: release under pressure — `free_slab` keeps the vmstat
  reversal + buddy free and must NOT touch window bookkeeping
  (there is none); the pool/large rechecks re-run unchanged as
  consumers.
- **B4**: metadata into the memmap (retire `SLAB_CAP`) — its own
  design pass; the `backing` row stays `work` until B4's
  outcome is either implemented or re-tracked as its own row.
- **B5**: payload window wiring (arch island) + boot matrix
  (reg/flag 2048 + compare gates; run at low host load per the
  reclaim-20261223 drift lesson).

## 6. Verification protocol (per increment)

1. context.py reload (new HEAD), per the startup discipline.
2. Repro-before evidence under `docs/evidence/backing-*/`.
3. `cargo test -p slub` + `--workspace`; `cargo fmt -p slub
   -- --check`; `cargo clippy --locked -p slub --all-targets
   --no-deps -- -D warnings`; `tools/oracle/slub-init/run.sh`
   DIFF-PASS unchanged (1670 lines).
4. Payload: `x86_64-unknown-none` check + payload-verify; B5
   adds the boot matrix.
5. Commit + PROGRESS.md update; register `backing` row carries
   the evidence links; `ctor` closure rechecked once B2 lands
   (it replaced the scratch pool the ctor row removed).
