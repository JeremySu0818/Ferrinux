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
  design pass (§7); the `backing` row stays `work` until B4's
  outcome is either implemented or re-tracked as its own row.
  - **B4a (landed this commit)**: the `struct slab` record
    overlay on the DWARF-pinned head-page slots (`slabmem`):
    flags@0 (SL_partial/SL_pfmemalloc), slab_cache@8,
    freelist head@16 (index encoding @32-slot — documented
    deviation), counters@40 (inuse|objects|frozen),
    page_type@48 = PGTY_slab; order read through the buddy's
    compound mirror (`__GFP_COMP` prep). `SlabTable`,
    `SLAB_CAP` and `SlabTableOverflow` DELETE (membership =
    the PGTY_slab cast; teardown = the buddy free's
    `page_type` reset, `free_record` runs BEFORE
    `model.free_page` in upstream textual order); the pool/
    file-table/vma stores hold the model borrow and every
    record op takes `&mut BuddyObjModel`. The 129-slab
    witness (`backing_no_slab_count_bound`) now asserts the
    full PGTY_slab record set.
  - **B4b (landed this commit)**: the `slab_list` partial chains
    at the @16/@24 record slots (`slabmem::list_next`/`list_prev`
    cells, `PARTIAL_NULL` link encoding — pfn identities, the head
    sentinel as the model NULL; the pin stores `&list_head`
    addresses, a RECORDED reduction of the same family as the B4a
    freelist index encoding). `NodeLists` shrinks to the head
    boundaries + `n->nr_partial`; `add_partial`/`remove_partial`
    carry the pin's `set`/`clear_node_partial_state` PAIR;
    `bulk_move_partial_prefix` (the `list_bulk_move_tail` leg —
    links TRAVEL to the `PartialBulkContext` chain) and
    `splice_partial_tail` (the `list_splice_tail` leg) replace the
    array detach; `__kmem_cache_do_shrink` becomes the pin's chain
    surgery (discard/promote local chains, bucket-0-first HEAD
    splice, per-bucket LIFO — replacing the array bucket sort's
    stable-within-bucket order). `NODE_LIST_CAP`,
    `NodeListOverflow` and the `alloc_from_new_slab` capacity
    preflight DELETE (the >64-partial pins: n1's 100-record chain,
    bk3's take-with-100-members, the `__slab_free` TAIL-add past
    the retired bound).
- **B5 (landed — wiring with B2, matrix lineage b4a/b4b and the
  closure run)**: payload window wiring in the arch island
  (`PageData::new` over the identity RAM span beside the
  `PageArena` roots, kernel-x86-64 main.rs) + boot matrix
  (`backing-b5-closure`: 20/20, every cell first-attempt
  reached-model with the completion sentinel, pinned QEMU 11.1.4;
  see `docs/evidence/backing-owned-pages/README.md` "Row
  closure"). The `backing` register row CLOSES with this
  increment.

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

## 7. B4 design — slab metadata into the memmap (retire `SLAB_CAP`)

### 7.1 The pin mechanism (v7.3.9)

`struct slab` (mm/slab.h:116-141) is NOT a side table: it
"Reuses the bits in struct page" — the head page's 64-byte
record reinterpreted. `SLAB_MATCH` asserts the offset identity
(`flags`↔`flags`, `compound_info`↔`slab_cache` "Ensure bit 0 is
clear", `_refcount`↔`__page_refcount`) and
`sizeof(struct slab) <= sizeof(struct page)`. Lookup
(`page_slab`, slab.h:172-182): `compound_head`, check
`page_type >> 24 == PGTY_slab` (0xf5 << 24, page-flags.h:908),
CAST — no scan, no capacity. Lifecycle:

* create: `s->allocflags = __GFP_COMP` (slub.c:8149);
  `alloc_slab_page` (slub.c:3339-3365) → the buddy prep
  `if (order && (gfp_flags & __GFP_COMP)) prep_compound_page`
  (page_alloc.c:1901-1902 — the COMPOUND MARK lives in the
  buddy alloc, order-gated: order 0 sets nothing) →
  `__SetPageSlab` (:3359) + `slab_set_pfmemalloc` (:3362) →
  `allocate_slab` initializes `slab->counters = 0` (:3483,
  "frozen, inuse, and any extra 64bit-only flags"),
  `slab->objects = oo_objects(oo)` (:3485),
  `slab->slab_cache = s` (:3491).
* partial list: `list_add(&slab->slab_list, &n->partial)`
  (`__add_partial`, slub.c:3603-3610) + the `SL_partial` flag
  (`slab_set_node_partial`, :3582-3590). Flag bits:
  `enum slab_flags` (:193-198): `SL_locked = PG_locked(0)`,
  `SL_partial = PG_workingset(9)`,
  `SL_pfmemalloc = PG_active(8)` — pin enum order
  (page-flags.h:93-109: locked, writeback, referenced, uptodate,
  dirty, lru, head, waiters, active, workingset).
* free: `__free_slab` (:3524-3536) reads
  `order = compound_order(page)` FIRST — PG_head gate on the
  head flags + `folio_large_order = folio->_flags_1 & 0xff` =
  the SECOND page's flags low byte (mm.h:1764-1770, :1788-1795)
  — then clears `SL_pfmemalloc`, `page->mapping = NULL`,
  `__ClearPageSlab` and hands the block to the buddy; the
  buddy free resets `page_type` (the model already mirrors:
  objfree.rs:999-1001) and sanitizes head+tail flags
  (CHECK_AT_PREP = the 22-bit mask; CHECK_AT_FREE
  (page-flags.h:1171-1176) tolerates the residue the slab path
  leaves).
* There is NO slab count bound anywhere: metadata occupies the
  memmap (grows with SPARSEMEM sections), partials chain
  through the records themselves.

### 7.2 The current mismatch

`SlabTable` = `[SlabEntry; SLAB_CAP=128]` + `count`
(slab.rs:359-375) with linear `find_by_pfn` (:518) and the
invented failure `SlabError::SlabTableOverflow` (:96, raised
:469): the 129th concurrent slab fails with a metadata error
while the buddy still has free blocks — upstream cannot
produce this (its only new_slab failure is `NULL` from the
page allocator, the graceful path `___slab_alloc` already
models). Callers thread the SLOT INDEX; the pin threads the
`(struct slab *)` = head-page identity. `SlabEntry` also
duplicates per-slab `stride`/`offset` (slab.rs:317-323) that
upstream derives from `slab->slab_cache` at use.

### 7.3 Slot mapping (struct slab → PageObj, DWARF pin obj.rs:9-25)

| struct slab (offset) | PageObj slot | model carrier |
|---|---|---|
| `flags` @0 (SL_partial 1<<9, SL_pfmemalloc 1<<8, SL_locked 1<<0) | `flags` @0 | the SAME bits (pin positions; `on_partial`/`pfmemalloc` bools retire into them) |
| `slab_cache` @8 | `next` @8 | the cache-registry ID (u64) — the pointer-substitution reduction the entry already documents |
| `slab_list` next/prev @16/@24 | `prev`/`mapping` @16/@24 | (B4b) the partial-list chain — the neighbour head PFN as the link value, `PARTIAL_NULL` (u64::MAX) for the head sentinel/ends (recorded reduction from the C `&list_head` addresses — chain order, membership and the corruption catches identical) |
| `freelist` @32 | `index` @32 | the freelist head as the model's object-index encoding (-1 = NULL) — the chain links are already index-based in the object bytes |
| `counters` {inuse:16, objects:15, frozen:1} @40 | `private` @40 | the same LE packing `inuse | objects << 16 | frozen << 31` (slub.c:3483 `counters = 0`) |
| `__page_type` @48 | `page_type` @48 | PGTY_SLAB = 0xf5 << 24 (add to obj.rs beside PGTY_BUDDY — the pin's page-flags.h enum home) |
| `__page_refcount` @52 | `ref_count` @52 | untouched by the slice (the boot refcount discipline stays) |
| (compound order) | head `flags` PG_head bit 6 + `page[1].flags & 0xff` | the buddy alloc sets both when `gfp & GFP_COMP && order > 0` (page_alloc.c:1901-1902 prep mirror; gfp.rs:56 GFP_COMP already flows into `alloc_slab_page`); the slub free path reads the ORDER back exactly like `compound_order` — `SlabEntry.order`/`num_chunks` retire |

### 7.4 The model decision

* New slub module `slabmem` (the mm/slab.h mirror):
  pfn-keyed record access over `model.memmap.page(pfn)` —
  `page_slab` (Option<SlabRef> gated on PGTY_SLAB), field
  get/set per §7.3, `slab_order` (the compound_order mirror).
  `SlubState.table` is DELETED; the ~57 `state.table.*`
  call-sites re-key from slot idx to `base_pfn` (the model's
  `SlabAlloc.base_pfn`/`entry.base_pfn` consumers already hold
  it). `insert` becomes the `alloc_slab_page`+`allocate_slab`
  record-init sequence (PGTY_SLAB, cache id, counters, flags);
  the tombstone disappears — the buddy free's `page_type`
  reset IS the teardown (matching `__ClearPageSlab` +
  objfree.rs:999).
* `stride`/`offset` read from the registry cache at use
  (`registry.get(cache_id)`, the `slab->slab_cache`
  dereference) — the per-slab copies retire.
* Coverage is the memmap's: any pfn the buddy can allocate has
  a record (sections present by the allocation argument);
  `SLAB_CAP` and `SlabTableOverflow` DELETE. The window-
  coverage preflight (B2) stays (it guards the BYTES, not the
  record).
* Payload: no new storage (the records are the memmap spans
  the arch island already builds). slub stays
  `#![forbid(unsafe_code)]` (access via `page_mut`).
* OUT OF SCOPE (tracked separately): `CACHE_CAP` (the cache
  registry is creation-path state, not slab backing —
  its own future row, the kmem_cache-slab bootstrap lineage)
  and the `NODE_LIST_CAP` partial-array (B4b below replaces
  it with the `slab_list` chain, whose unboundedness comes
  for free from the records).

### 7.5 Increments

* **B4a (record move)**: the §7.3/§7.4 storage + API swap;
  `SLAB_CAP`/`SlabTableOverflow` deleted; membership predicate
  = PGTY_SLAB. Distinguishing input: 129 live order-0 slabs —
  BEFORE `SlabTableOverflow` at the 129th insert with buddy
  blocks left; AFTER all 129 succeed and only genuine buddy
  exhaustion yields `allocate_slab → Ok(None)`. Memory-path
  pins: the head record reads PGTY_SLAB/cache-id/counters/
  flag-bits through `model.memmap` (internal path, asserted
  independently of the table view); after `free_slab` the
  record reads `page_type == NONE` via the buddy reset (no
  tombstone); order survives alloc→free through the compound
  mark, never through a side copy.
* **B4b (partial chains)**: `NodeLists` → `n->partial` as a
  list head + `nr_partial`, chained through the §7.3
  `slab_list` slots (the buddy-list identity-address
  convention); `NODE_LIST_CAP`/`NodeListOverflow` delete.
* **B4c**: payload boot re-verify rides the B5 matrix (no new
  payload wiring — the storage was always the memmap).

### 7.6 Verification (in addition to §6)

* Oracle dump order: the L-section iterates slots then SORTS
  by base_pfn ASCENDING (slub_init_oracle_dump.rs:568) — the
  pfn-ascending iteration is the record walk's natural order,
  so the 1670 lines stay byte-identical.
* The §3.1 seventeen-order-3 pin and the B2/B3 pins re-run
  unchanged; `backing_tests` gains the 129-slab pin (B4a) and
  a >-64-partial pin (B4b).
