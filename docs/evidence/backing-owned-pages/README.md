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

# B4b — the partial chains at `slab_list` @16/@24 (NODE_LIST_CAP retired)

## Upstream branch (pin v7.3.9)

The partial list is not a node-owned array: `__add_partial` is
`list_add`/`list_add_tail(&slab->slab_list, &n->partial)` +
`set_node_partial_state` (slub.c:3603-3616), `remove_partial` is
`list_del` + `clear_node_partial_state` (:3622-3630) — the chain
cells ARE the `struct slab` records (the `slab_list` @16/@24,
§7.3), the head is the `kmem_cache_node` sentinel, and `nr_partial`
is a separate counter. Bulk: `get_partial_node_bulk` scans HEAD-order
and `list_bulk_move_tail`s the visited range onto `pc->slabs`
(:3820-3887) — the links TRAVEL; `__refill_objects_node` consumes the
`pc` chain with `list_del` + `list_splice_tail` back at the TAIL
(:7361-7430). `__kmem_cache_do_shrink` (:8460-8527) is chain surgery:
`list_move` onto stack-local `discard`/`promote[32]` chains
(`list_move` = head insert ⟹ per-bucket LIFO), empties also take
`clear_node_partial_state` + `dec_slabs_node`, untouched slabs STAY
linked (`else if` :8506), buckets splice back HEAD `i = MAX-1..0`
⟹ bucket 0 (filled-up-most) at the head. No capacity anywhere.

## Rust mismatch (before B4b)

`NodeLists` was `[u64; NODE_LIST_CAP=64]` + `partial_len` (a parallel
array universe: head-shift insert, scan-remove, `rebuild_partial`
whole-list replacement) and the invented `NodeListOverflow`, raised at
the 65th add AND through the PRODUCTION caller `alloc_from_new_slab`
(the capacity preflight); `PartialBulkContext.slabs` and the shrink
bucket arrays were the same cap. `repro-before-65th-partial.rs`
(+ `.log`): the 65th `add_partial` and a 65th fresh-slab take both
fail with the metadata error WHILE the buddy holds blocks — upstream
cannot produce either.

## Fix (B4b)

* `slabmem` (design §7.3): the `slab_list` cells (`list_next`/
  `list_prev` @16/@24 + setters, gated like every record accessor)
  with the `PARTIAL_NULL` (u64::MAX) link encoding — links hold the
  neighbour's head PFN, `resolve_list_link` = the catcher family
  (NULL ⟹ end; `LIST_POISON1/2` ⟹ NEW `SlabError::ListCorrupt` —
  the `__list_del_entry_valid` analogue; unbacked ⟹ `PfnUnbacked`
  (`pfn_valid`); non-slab ⟹ `SlabNotFound` (`page_slab` cast)).
  Recorded reduction (same family as the B4a freelist INDEX
  encoding): the pin's links hold `&list_head` addresses; raw link
  values are observable only inside the list macros under
  `n->list_lock`, exactly the operations modeled here.
* `NodeLists` = the head boundaries + `n->nr_partial` counter (the
  array and `NODE_LIST_CAP`/`NodeListOverflow`/`detach_partial_
  prefix`/`rebuild_partial` DELETE). `add_partial`/`add_partial_tail`
  = `__list_add` + `set_node_partial_state` (the PIN PAIR — the
  manual `set_on_partial` call-sites at `alloc_from_new_slab`,
  `__slab_try_return_freelist`, `__slab_free`, `init_chain` step 9
  and the refill splice become redundant and are removed);
  `remove_partial` = walk (per-hop resolve) + `list_del` (poison) +
  `clear_node_partial_state`.
* `bulk_move_partial_prefix` (the `list_bulk_move_tail` leg: four
  boundary writes, the visited prefix moves onto the
  `PartialBulkContext` CHAIN — first/last boundary links, links
  intact) + `splice_partial_tail` (the refill step 5: the
  `set_node_partial_state` walk + `list_splice_tail`). `get_
  partial_node_bulk` scans the chain and returns `total_free > 0`
  (the pin's exact return, :3885). `__refill_objects_node` consumes
  the pc chain (safe cursor before the `list_del` poison).
* `__kmem_cache_do_shrink` becomes the pin's surgery: read-only
  pre-pass (the full-slab catcher `BUG_ON(free<=0)` analogue + the
  RCU-queue headroom, both BEFORE list mutation), the walk with the
  `list_move` legs (discard: `remove_partial` + `dec_slabs`;
  promote: links-only `unlink_partial_with_prev` — the bit and the
  count survive the splice, per the pin), the bucket splice-back
  (per-entry HEAD adds, buckets MAX-1..0 ⟹ bucket 0 first, each
  bucket in pin LIFO). The retired array bucket sort's
  STABLE-within-bucket order is replaced by the pin's LIFO — an
  order correction INSIDE this unit (both single-bucket-order tests
  unchanged; the mechanism is cited above).
* Lock discipline: each chain operation keeps the model's
  per-operation `list_lock`/IRQ-save hold (existing recorded
  structure); the pin's wider speculative holds stay recorded.

## Distinguishing input

100 concurrent partial slabs (past the retired cap 64): n1 chains
100 records in ONE chain (head order across the boundary, poison
after `remove_partial`, mid-unlink at index 50); bk3's
`alloc_from_new_slab` take PROCEEDS with 100 members on the chain
(the invented preflight gone) and lands the slab at the HEAD;
free_tests drives the production `kmem_cache_free` was-full slow
path against the 100-member chain → TAIL entry #101, locks balanced;
the shrink tests run the surgery (discard + two buckets + survivor).

## Gates (all on this tree)

* Repro-before: `repro-before-65th-partial.rs` + `.log` (the
  invented overflow raised by the 65th add + production take).
* `cargo test -p slub` all 23 targets ok; workspace (payload
  excluded) **1732 passed, 0 failed**.
* Oracles: slub-init **DIFF-PASS 1670** — the boot partial-list
  rows (chain order via HEAD-insert) byte-identical across the
  storage move (`after-b4b-oracle-slub-init.log`); buddy-alloc
  **260 + OBJ 260**, buddy-free **558** untouched
  (`after-b4b-oracle-buddy-{alloc,free}.log`).
* `cargo clippy --locked -p slub -p buddy -p mmap -p fs-core
  -p vmalloc -p shrinker --all-targets --no-deps -- -D warnings`
  clean.
* Payload `x86_64-unknown-none` check clean (no slub warnings);
  `xtask build --milestone backing-b4b` + verify ok — image sha256
  `47c30886a2ee0a553e7534bde6ff0a2cab14098324f80bdcf92b199cc17c0e60`
  (build-record-backing-b4b.json).
* Boot matrix **backing-b4b-pin1114-r2: PASS 20/20**, every cell
  reached-model with the completion sentinel (1 pit-flake retry on
  reg2048) under the pinned QEMU 11.1.4
  (`matrix-backing-b4b-pin1114.log` + attempts ledger).
  Host-load flake witness: the first run (r1, host load ~24/24 with
  an unrelated inference server) PANICKED the RTC self-probe's
  `lost_ints_total == 0` assert on reg256/reg4096 (host jitter lost
  a 64 Hz tick in the probe window) — same image, same load: direct
  re-probes of both cells booted sentinel-complete, and the full r2
  re-run closed 20/20 (`matrix-backing-b4b-pin1114-r1-flake-attempts
  .txt` preserved; not a tree defect, and NOT counted as closure).

## Row closure (B5)

B5 per design §5: payload window wiring (arch island) + boot
matrix. The wiring LANDED with B2 — the arch island builds
`buddy::PageData::new(1, slice 0x1000..(max_pfn-1)<<12)` beside
the `PageArena` roots (`kernel-x86-64/src/main.rs` ~30496): the
window IS the identity address space over the RAM span (upstream's
direct map), slub itself stays `#![forbid(unsafe_code)]`.

Gate-cell re-verification on THIS tree (HEAD `2fa51f4`, history
has no authority):

* Retired-storage sweep: `BACKING_PAGE_CAP`, `chunk_owner`,
  `find_chunk_run`, `BackingPoolExhausted`, `SlabTable`,
  `SLAB_CAP`, `SlabTableOverflow`, `NODE_LIST_CAP`,
  `NodeListOverflow`, `BackingOrderTooLarge` — ZERO live code
  hits (comments citing history only); the live store is
  `model.page_data` (slabmem alloc/free/ctor/freelist sites) +
  the memmap records + the `slab_list` chains.
* Mapping leg: `backing_freepointer_and_address_paths_share_storage`,
  `bk4_window_coverage` — green.
* Fallback leg: `al2_allocate_slab_order_fallback` (the
  `s->min` retry, slub.c:3471-3477) — green.
* Release-under-pressure leg: `backing_release_is_byte_silent`,
  `backing_buddy_exhaustion_is_the_only_slab_failure` (17 order-3
  under buddy pressure), `al3_allocate_slab_exhausted` (both oo
  and min attempts → graceful None) — green.
* `backing_no_slab_count_bound` (129 records) — green.
* Boot matrix **backing-b5-closure: PASS 20/20, every cell
  `final=reached-model` on the FIRST attempt** (reg/flag
  256/512/2048/4096 + compare gates) with the pinned QEMU 11.1.4
  and image sha256 `47c30886…` (`matrix-backing-b5-closure.log`,
  attempts ledger) — no sentinel gaps, no retries, under the same
  high host load that flaked r1 of the b4b lineage.

Row scope is discharged: chunk pool (B2) + metadata table (B4a) +
partial-array cap (B4b) all replaced by the buddy-owned page
window and the records; mapping, fallback and release verified
under pressure through live production callers. The `backing`
register row moves `work` → `closed`, releasing the `large` and
`pool` rechecks (each still gated on `discard`/`ctor` legs).
`CACHE_CAP` stays explicitly OUT of this row (design §7.4 —
creation-path registry state, its own future row).

## Acceptance backing

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision b97fe9689ab8935ab74f68ef985594427edb77d5
Command tools/oracle/backing/run.sh
Log docs/evidence/backing-owned-pages/verify-backing-closure.log
Gaps none

Upstream mm/slub.c:3447-3507 allocate_slab
Implementation rust/mm/slub/src/slab.rs:1137-1206 allocate_slab
Consumer rust/mm/slub/src/sheaf.rs:2271-2324 new_slab

Configuration the backing corpus (tools/oracle/backing/
scenarios.txt, 4 scenarios) drives BOTH sides unchanged: the frozen
pin fragments compiled from the reference tree (generate_oracle.py)
and the Rust production mirror — fresh caches (size 500, beyond the
kmalloc merge distance), oo order-1/16 objects, min order-0
fallback, min_partial ilog2/2, fixture max_low 4096 pages clamped
by MAX_DMA_PFN.

Counterexample bk-release: 128 allocations exhaust the seeded
buddy, frees drop two slabs under min_partial — the __slab_free
slab_empty discard (slub.c:5878-5904) frees the page block back to
the buddy (nr_slabs 8→6, the order-1 queue 0→2 via head-inserting
__free_one_page), and a later allocation RE-registers the released
pfn; the retired bounded chunk pool and tail-page-less table cannot
represent either the release or the reuse. bk-fallback vs bk-oo
separates the min order-0 retry from the oo order-1 geometry.

Failure buddy exhaustion makes ___slab_alloc return NULL through
allocate_slab — the corpus E op asserts the NULL sentinel per call
(the O E <name> -1 records, 2 in bk-release); a live object aborts
the oracle fail-loud; no panic, no leaked slab record.

Internal both sides emit the identical 637-line record stream —
byte-identical cmp — and the JSONL internal.path per scenario is
the ordered Q/V/L/N state plus the alloc-fail events (slab
pfn/order/inuse/on_partial, partial pfns, buddy queues, vmstat).

External the consumer-visible results match: every
kmem_cache_alloc/kfree object identity (O records, address =
base + stride·obj through the buddy-owned window) and the -1
exhaustion NULLs, plus ksize answers, identical C vs Rust.

Constants no new production constants; the harness geometry
(size 500, seed pfns 3200..3312, sheaf capacity 28, min_partial 4)
is fixture-only and cross-checked against the pin's oo/min/flag
computation and the kmalloc tables.

Result row closed: `context.py --verify backing` passed at
revision b97fe96 (exit 0, log appended, observations equal), the
corpus dump is byte-identical pin vs Rust, and boot matrix
backing-b5-closure is 20/20 reached-model first-attempt with the
pinned QEMU 11.1.4; the matrix and unit gates above stay green.
