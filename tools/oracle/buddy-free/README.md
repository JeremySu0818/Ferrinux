# M-B.11b buddy boot-free-path C-oracle

Differential experiment for the Ferrinux buddy-allocator unit (design
`docs/design/x86-memory-slice.md` §3.10, M-B.11b): the baseline
**boot free path** (`memblock_free_all` → … → `__free_one_page`
insert+coalesce) executed over a hand-derived scenario corpus, with
the Rust side (`mm/page_alloc/`) required to produce a byte-identical
dump.

F.3e (docs/inventory/08): the Rust witness is the OBJECT-model dump
(`buddy_obj_oracle_dump` — the real-page free path, the live payload
path). The count-model leg (`buddy_free_oracle_dump` over the retired
`BuddyFreeModel`) was retired with the model; the historical
three-way (oracle == count == object) evidence lives in
`docs/evidence/f3*-*/` and git history.

## Run

```sh
./run.sh            # generate → compile → run → Rust mirror → diff
```

Environment: `FERRINUX_REF_LINUX` (frozen tree root, default
`/home/jeremy/ferrinux-ref/linux`). Outputs land in `out/`:
`oracle_generated.c` + `provenance.json` (fragment extraction record),
`oracle-dump.txt`, `rust-obj-dump.txt`, `diff.txt`.

## What is frozen vs harness

- **Frozen fragments** (53 functions, extracted verbatim by
  `generate_oracle.py` — anchor + brace-balance; every fragment's
  source line range + sha256 recorded in `out/provenance.json`): the
  buddy-lookup inlines (`page_is_buddy`/`__find_buddy_pfn`/
  `find_buddy_page_pfn`), the pageblock migratetype machinery
  (`get_pageblock_bitmap`/`pfn_to_bitidx`/`get_pfnblock_bitmap_bitidx`/
  `__get_pfnblock_flags_mask`/`get_pfnblock_migratetype`/
  `__set_pfnblock_flags_mask`/`set_pageblock_migratetype`/
  `init_pageblock_migratetype`), the compaction-capture pair
  (`task_capc`/`compaction_capture` — COMPACTION=y versions),
  `account_freepages`/`set_buddy_order`/`__add_to_free_list`/
  `__del_page_from_free_list`/`change_pageblock_range`/
  `buddy_merge_likely`/`__free_one_page`/`split_large_buddy`/
  `add_page_to_zone_llist`/`free_one_page`/`__free_pages_ok`/
  `__free_pages_core`, the zone-list init (`zone_init_free_lists`/
  `init_currently_empty_zone`), the memmap walk (`init_unavailable_range`/
  `memmap_init_range`/`memmap_init_zone_range`/`memmap_init`),
  `memblock_free_pages`, the region walks (`should_skip_region`/
  `__next_mem_range`/`__next_mem_pfn_range`/`memblock_start_of_DRAM`),
  the boot free chain (`free_unused_memmap`/`__free_pages_memory`/
  `__free_memory_core`/`reset_node_managed_pages`/
  `free_low_memory_core_early`/`reset_all_zones_managed_pages`/
  `memblock_free_all`), `arch_zone_limits_init`, the leaf accessors
  (`totalram_pages_add`/`populated_zone`/`zone_to_nid`/
  `valid_section`/`early_section`/`first_valid_pfn`/`next_valid_pfn`/
  `migratetype_is_mergeable`/`memblock_get_region_node`).
- **Harness copies/stubs** (citations inline in `oracle_main.c`):
  `__free_pages_prepare` (the boot-fresh-page model — every bad-state
  branch cold pre-consumer; the LIVE state effects implemented),
  `__init_single_page`, the `free_area_init` span-loop core, the
  `build_all_zonelists` mobility gate, and the environment stubs
  (KMSAN/KHO/hotplug/NOMAP/shuffle/guard/isolate/vmstat/spinlock/
  llist/list/… — each cited). The `IS_ENABLED` values are pinned
  against the reference `.config` by the generator (loud failure on
  drift).

## Corpus + dump format

`scenarios.txt` grammar: `S <name> buddy` / `R <base> <size>`
(memblock.memory, byte addresses, sorted/disjoint) / `B <addr> <size>`
(memblock.reserved, flags 0) / `L <max_low_pfn>` (optional — default
max_pfn, the x86-64 HIGHMEM-unset relationship). Every scenario is
hand-derived FIRST (derivations pinned in the corpus comments; the
oracle cross-check is the authority — the M-B.9c/M-B.10c precedent:
the B4 T-arithmetic and the B8 buddy-XOR first-pass slips were caught
this way and corrected in the pins).

Dump records (see `scenarios.txt` header for the full spec):
`B` scenario / `Z` populated-zone spans / `U` the pageblock
migratetype map over the modeled range / `F` the non-empty free lists
(per-zone, order, mt — list order) / `T` total pages freed. The
conservation invariants (Σ listed == Σ managed == Σ vmstat == T) are
checked inside the oracle (loud abort on violation).

## The buddy-read bound (the alignment argument)

Every merge-loop buddy read (`find_buddy_page_pfn`: buddy = pfn ^
(1<<order), order ≤ 9) lands below `round_up(max_pfn,
PAGES_PER_SECTION)`: the chunk/piece pfns are order-aligned below
max_pfn, the buddy = pfn ± 2^order (order ≤ 9 → ±512) stays within
the section round-up (a power-of-2 boundary bit can only be flipped
when the boundary is ≥ 2^order — the zone boundaries 0x1000/0x100000
and the section boundary 0x8000 are all ≥ 2^10). The modeled page
space (`HARNESS_MODEL_PFNS` = PAGES_PER_SECTION) + the tail/hole
initialization (`init_unavailable_range` — Reserved, never PageBuddy)
make every such read deterministic: a non-free buddy short-circuits
`page_is_buddy` before the zone check.

## The migratetype story (the M-B.11b verify-list resolution)

Design §3.10 recorded "INITIAL migratetype = MIGRATE_UNMOVABLE
(zeroed flags)" — the verify-list resolution (2026-12-17) refines the
mechanism (the conclusion for the free path stands):

1. The section usemaps are zeroed by `sparse_usage_init` (the memblock
   zeroing contract) → the initial mt bits are 0 = MIGRATE_UNMOVABLE.
2. The memmap walk (`memmap_init_range`, mm_core_init_early — BEFORE
   `build_all_zonelists` sets `page_group_by_mobility_disabled`, which
   is 0 at that point) writes MIGRATE_MOVABLE at every pageblock-
   aligned pfn within the zone∩memory ranges.
3. `build_all_zonelists` (mm_core_init) then sets the mobility flag
   (vm_total_pages = Σ managed = Σ present pre-postcore; < 2048 → 1 —
   the golden "grouping on" for the real sizes confirms Σ present ≥
   2048 there).
4. The free path reads the mt via `get_pfnblock_migratetype`: a freed
   o9-aligned piece P has P ∈ its range's walk → its pageblock is
   MOVABLE. A PageBuddy o9 buddy's pageblock start is likewise walked
   → MOVABLE. Hence the order ≥ 9 mismatch guard never blocks and
   `change_pageblock_range` never fires at boot (the U-line map in the
   dump shows the hole/straddle pageblocks at the initial UNMOVABLE).

The flag's inertness for the free path is recorded per scenario in
the corpus (the B1/B5 small-memory cases compute flag 1 — the flag
only feeds `set_pageblock_migratetype`/`init_pageblock_migratetype`,
whose boot-time call sites cannot observe it here).

## Status

TEST-ONLY tooling (AGENTS.md implementation constraints — nothing here
enters the kernel build). The differential evidence class for the
buddy unit is recorded in design §3.10 D17 (no direct golden print;
oracle-level differential + the consumer units' boot DIFF-PASSes).
