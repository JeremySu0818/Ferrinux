# Slab backing through buddy-owned page storage (backing B2)

Increment B2 of [M-B.22 design](../../design/backing-owned-pages.md)
(committed as `613b6eb`). The slab's object bytes stop being a
separate bounded arena and become the buddy page block itself,
address-keyed through one model-wide page window.

## Upstream branch (pin v7.3.9)

`allocate_slab` (slub.c:3444-3520) takes the buddy page and uses
ITS bytes as the object store: the freelist link of object `obj`
lives at `page + obj * s->size + s->offset` reached through the
direct map (`folio_address(folio)`, :3495; the address arithmetic
at :569-577 is the same one `set_freepointer` performs). There is
no secondary byte arena and no byte budget beyond the pages the
buddy itself hands out — a slab fails only when its page
allocation fails (`__GFP` retry/`Ok(None)` after both the oo and
min-order attempts, :3470-3479).

## Rust mismatch (before)

`SlabTable::insert` first-fit a run from a bounded
`chunks: [bool; BACKING_PAGE_CAP]` pool (128 pages) INSIDE the
side table — storage was DOUBLE-OWNED: the buddy allocated the
page block and the table separately claimed byte ranges with no
address relationship to it. Consequences pinned by
`backing_tests.rs` (repro-before): the 17th order-3 slab failed
with `Err(BackingPoolExhausted(8))` while the buddy STILL held a
seeded free block — a failure mode upstream cannot produce — and
the freepointer path (index space) vs the address path
(`write_bytes`/`read_into`) resolved against two different
storages (the aliasing the window rule removes).

## Fix (B2)

* `buddy::PageData {base_pfn, &'a mut [u8]}` (page_alloc/store.rs):
  the address-keyed byte window mirroring the direct map; owned by
  `BuddyObjModel::page_data`.
* `SlabTable` byte ops (`insert`, `remove`, `set/get_freepointer`,
  `write_bytes`, `read_into`, `object_bytes_mut`) take the window
  as their byte route; `insert` adds a window-coverage preflight
  BEFORE any mutation plus the zero-fill; `remove` keeps the
  zero convention.
* Retired: the chunk pool, `BACKING_PAGE_CAP`, `MAX_BACKING_ORDER`,
  `MAX_SLAB_BYTES`, `SlabError::BackingPoolExhausted`,
  `SlabError::BackingOrderTooLarge`. Insert failures are now
  coverage (`BackingOutOfRange`) or slot/dup/geometry errors —
  s1/bk2/bk4 re-pinned accordingly (far-out sentinel pfns remapped
  in-span; the properties tested are capacity/dup/coverage, not
  pfn magnitude).
* `BackedObjectPool<'w,'a>`, `SlabFileTable<'w,'a>`,
  `SlabMmStruct<'w,'a>` hold the window borrow for their lifetime;
  release is the two-step `into_parts()` → `Parts::free_*` so the
  buddy return can take `&mut model` again.
* sheaf/init_chain/defer/shrink/kmalloc_api thread `model` (the
  window's owner) into the freelist-building paths; payload MB11
  constructs the window as the identity RAM span `[pfn 1, max_pfn)`
  (physical = virtual — upstream's direct map; reviewed deviation
  notes in the island comment).

## Distinguishing input

The 17th order-3 slab with 16 blocks seeded (buddy still holds
free blocks): pre-fix `BackingPoolExhausted(8)`, post-fix slab 17
succeeds and the ONLY failure mode is the graceful `Ok(None)`
after both oo and min-order buddy attempts fail. Freepointer slot
bytes and the address-path bytes must now be THE SAME bytes
(`backing_freepointer_and_address_paths_share_storage`).

## Gates (all on this tree)

* Repro-before: `repro-before-pool-exhaustion.log` (captured pre
  fix on `613b6eb`): 17-of-17 `BackingPoolExhausted(8)` panic.
* Repro-after: `after-buddy-owned-storage.log`: both
  `backing_tests` pass.
* `cargo test -p slub` all suites ok; workspace (payload crate
  excluded on host) `after-workspace-tests.log`: 334 result
  groups, 1730 passed, 0 failed.
* `tools/oracle/slub-init/run.sh`: DIFF-PASS 1670 dump lines
  identical (`after-oracle-slub-init.log`).
* `cargo clippy --locked -p slub -p buddy -p mmap -p fs-core
  -p vmalloc -p shrinker --all-targets --no-deps -- -D warnings`
  clean. (Toolchain lint drift note: clippy 1.99 newly flags long
  pre-existing test-file lints in e820/page_alloc; the four in the
  touched-crate path were fixed mechanically — `assert_eq!(x,
  true)` → `assert!(x)` and two `field_reassign_with_default`.)
* Payload: `cargo check -p kernel-x86-64 --target
  x86_64-unknown-none` clean (15 warnings = pre-change baseline,
  no regressions); release build + link ok; `cargo run --locked -p
  xtask -- build --milestone backing-b2 --record
  build-record-backing-b2.json` + `verify` ok — image sha256
  `70de8e602cb9c4a903c1141034a16fd43a8040baecfb35ddc38ed0631ac8cf4f`.
* Boot matrix: DEFERRED to B5 per the design §6 protocol (host
  load ~15 at commit time blocks a drift-free 20-cell re-run; the
  matrix stays the gate before the `backing` row closes).

## Remaining (B3-B5)

B3 release under pressure; B4 memmap metadata + `SLAB_CAP` audit;
B5 the payload boot matrix (20 checks) at low host load. See the
design's increments section.

# B3 — release under pressure (byte-silent release)

## Upstream branch (pin v7.3.9)

`__free_slab` (slub.c:3522-3537): `__slab_clear_pfmemalloc`,
`page->mapping = NULL`, `__ClearPageSlab` (struct-page metadata),
`mm_account_reclaimed_pages` (boot no-op), `unaccount_slab`
(vmstat minus), then `free_frozen_pages`/`_nolock` — the page
goes from its last freelist use to the buddy with NO object-byte
write anywhere. Residue belongs to the next owner.

## Rust mismatch (before B3)

`SlabTable::remove(window, idx)` zero-filled the whole page block
through the window AND `free_slab` ran it AFTER `model.free_page`
— writing into bytes the model had already returned to the buddy,
and adding a release-side zeroing guarantee upstream cannot
perform. Repro-before: `repro-before-release-zeroing.log` —
`backing_release_is_byte_silent` stamps 0xA5 into object 5,
`free_slab`s the slab, reads the same bytes through the window:
got zeros, expected residue (buddy-return, vmstat-reversal and
tombstone assertions passed).

## Fix

`SlabTable::remove(idx)` is the pure metadata tombstone (the
`__free_slab` flag-clear analogue; no window parameter, no byte
write). `free_slab` = buddy return + vmstat reversal + tombstone.
Claim-side determinism stays `insert`'s zero-fill (bk1 recycle
pin unchanged — the re-claim at pfn 300 still reads zeroed
because insert zeroes, not because release scrubbed).

## Gates (all on this tree)

* Repro-after: `after-release-byte-silent.log` — 3/3
  `backing_tests` pass.
* Consumers re-run unchanged per design §5 (B3): pool_tests 2,
  large_tests 5 pass.
* `after-b3-workspace-tests.log`: 1731 passed, 0 failed.
* `after-b3-oracle-slub-init.log`: DIFF-PASS 1670 lines.
* Payload `x86_64-unknown-none` check clean; `xtask build
  --milestone backing-b3` + verify ok — image sha256
  `d67dd0c99e6a264d60aca8b43bc789afdb228a5a7e10aa8e1f860c1cea5962fb`
  (build-record-backing-b3.json). Boot matrix runs at the
  lowered host load (see PROGRESS for the result).
  Matrix note (B4a era): `matrix-backing-b3-pin1114-attempts.txt`
  is the first pinned-QEMU re-run of that image — two cells
  (reg512, reg4096) ended without the completion sentinel, so
  that run is a drift witness, not a closure. The current
  lineage's boot gate is the B4a matrix below (image d67dd0c9
  predates the QEMU-drift fix and was superseded; the B4a image
  re-runs all 20 cells sentinel-complete).

# B4a — the slab record in the memmap (SLAB_CAP retired)

## Upstream branch (pin v7.3.9)

The `struct slab` is an overlay ON the head page's memmap record
(mm/slab.h "Reuses the bits in struct page"): membership is the
`page_slab()` `PGTY_slab` cast, counters pack `inuse:16 |
objects:15 | frozen` into one word, the freelist head sits in the
page-block `@index` slot, `slab_cache` in the `@mapping`-family
slot, and `__SetPageSlab`/`__ClearPageSlab` bracket the lifetime —
`__ClearPageSlab` lands through the buddy free's flags/
`page_type` handling (`free_pages_prepare`). Metadata coverage is
the memmap's own: upstream has NO slab-count bound.

## Rust mismatch (before B4a)

`SlabTable` = `[SlabEntry; SLAB_CAP=128]` + tombstone slots — a
parallel metadata universe: double ownership (memmap record vs
side-table slot), and a 129th concurrent slab failed with
`Err(SlabTableOverflow)` WHILE the buddy still held a seeded
block — a failure upstream cannot produce
(`repro-before-129th-slab.log`).

## Fix (B4a)

* `slub::slabmem` (new): the record accessors over the DWARF-
  pinned head-page slots per design §7.2 — flags@0
  (`SL_partial` bit 9, `SL_pfmemalloc` bit 8),
  `slab_cache`@8 (registry id << 1), freelist head@16 (-1 =
  NULL), counters@40 (`inuse:16 | objects:15 | frozen`),
  `page_type`@48 = `PGTY_slab` (0xf5); `order` reads the buddy
  compound mirror (PG_head gate + the second page's order byte,
  written by the `__GFP_COMP` prep — new in objalloc's
  `prep_compound_page`); freepointer/byte ops address the page
  window through `page_slab_of_addr` (the `_compound_head` walk
  + the membership gate).
* `init_slab` = the `allocate_slab` record init (counters 0,
  objects, cache id, the tag) behind the dup/geometry/
  freepointer-placement/window-coverage preflights, zero-fill
  BEFORE the tag goes live. `free_record` = the `__free_slab`
  pair (`SL_pfmemalloc` clear + mapping NULL) and runs BEFORE
  `model.free_page` (upstream textual order); the buddy free's
  `page_type` reset IS the `__ClearPageSlab` counterpart — no
  tombstone step (design §7.4).
* DELETE `SlabTable`, `SLAB_CAP`, `SlabTableOverflow`; the
  freelist @32-slot stores the object-INDEX encoding
  (documented deviation — chain order identical).
  `virt_to_slab` = `slabmem::page_slab_of_addr` with the
  `pfn_valid`-miss mapping (`PfnUnbacked` → the
  `SlabNotFound(addr)` carrier) — the unknown-address
  WARN_ONCE back-offs (`kfree`, `kfree_nolock`, `krealloc`,
  `free_large_kmalloc`) re-earned unchanged.
* `SlubState.table` deleted; `BackedObjectPool` rewritten (owns
  no borrow; every op takes `&mut BuddyObjModel`);
  `SlabMmStruct`/`SlabFileTable` hold the model borrow and
  `Parts::free_mm`/`free_table` run the buddy return inside the
  parts.
* Test re-anchor: per-file `SlabView`/`slab_count` helpers
  (witness independence), `init_slab` order-0 record fixtures
  (S1-S3 — the compound marks belong to the buddy prep, so the
  order>0 containment leg S3 runs the real `allocate_slab`),
  fixture caches carry the `create_cache` unconditional
  `__GFP_COMP` leg.

## Distinguishing input

129 concurrent order-0 slabs over 129 seeded blocks: pre-B4a the
129th `new_slab` returned `Err(SlabTableOverflow)` (repro log
above); post-B4a all 129 records are live, the `for_each_slab`
enumeration EQUALS the allocated set ascending, and every record
carries its `cache_id` + `objects` — plus `free_slab`'s tag-drop
leg (`is_slab` false after the buddy return) in
`backing_release_is_byte_silent` and `fr1`.

## Gates (all on this tree)

* Repro-before: `repro-before-129th-slab.log` (side-table tree,
  `Err(SlabTableOverflow)` at the 129th).
* `cargo test -p slub` all 23 targets ok (slab_tests 22,
  backing 4, sheaf 19, free 20, init_chain 14, …); workspace
  (payload excluded) **1732 passed, 0 failed**.
* Oracles: `tools/oracle/slub-init/run.sh` **DIFF-PASS 1670**
  (`after-b4a-oracle-slub-init.log`); `buddy-alloc` **260** +
  OBJ-DIFF-PASS 260 (`after-b4a-oracle-buddy-alloc.log`);
  `buddy-free` **558** (`after-b4a-oracle-buddy-free.log`) —
  byte-identical across the record move.
* `cargo clippy --locked -p slub -p buddy -p mmap -p fs-core
  -p vmalloc -p shrinker --all-targets --no-deps -- -D warnings`
  clean (fixed: one `useless_conversion` in the new
  `prep_compound_page`, two `needless_borrow` in the store
  `free_*`, one `doc_lazy_continuation` in `free_slab`'s doc).
* Payload `x86_64-unknown-none` check clean (slub compiles
  warning-free in the payload path); `xtask build --milestone
  backing-b4a --record build-record-backing-b4a.json` + verify
  ok — image sha256
  `3d89db942dfd44e3c0eb2baa4ac03cd70ad10892f98e47cbf1b42e7c7d282da9`.
* Boot matrix **`backing-b4a-pin1114`: PASS 20/20** under the
  pinned QEMU 11.1.4 (`FERRINUX_QEMU=/home/jeremy/ferrinux-ref/
  qemu-11.1.4/usr/bin/qemu-system-x86_64`), every cell
  reached-model
  (`matrix-backing-b4a-pin1114.log` + attempts ledger: 6 cells
  one-try, 2 cells pit-fail flake-retried).

## Remaining (B4b, B5)

B4b: the `slab_list` partial links @16/@24 — retire
`NODE_LIST_CAP` (the >64-partial pin). B5: the payload window
already boots (this matrix); the `backing` row closes only after
B4b + the sentinel-complete B5 matrix at row scope.
