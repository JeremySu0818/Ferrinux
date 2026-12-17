# Buddy allocator — chain skeleton (SUPERSEDED by design §3.10)

> **Status 2026-12-17: SUPERSEDED.** The M-B.11a design analysis landed
> as `docs/design/x86-memory-slice.md` §3.10 (design §6 LANDED M-B.11a),
> which extends and corrects this skeleton — notably D18: the Dentry/
> Inode-cache prints are MEMBLOCK-based (alloc_large_system_hash
> HASH_EARLY → memblock_alloc, mm_init.c:2372-2377), NOT the first
> buddy consumer via alloc_pages_exact (that branch serves non-EARLY
> hashes only). The free-path map below remains accurate (re-verified
> cite-by-cite in §3.10); the allocation-path skeleton was completed
> there. This file is kept as the working-notes record.

> Resumption aid for the M-B.11a design analysis (Phase 3.2 next unit —
> PLAN §4 item 1 remainder: boot/memory-map → **buddy** → page tables/VM;
> Phase 3.1 closed at M-B.9c, M-B.10 closed at acc1480). Status: the
> BOOT FREE PATH is mapped with line-verified citations (below); the
> ALLOCATION path is skeleton-only. The M-B.11a design note
> (docs/design/x86-memory-slice.md §3.10) must re-verify every cite
> against the frozen tree (v7.3.9 d88db0afbbce) and complete the
> allocation-side analysis before any implementation. Slice rule:
> design note → implementation → unit tests → differential tests →
> status-map.

## Boot free path — MAPPED (citations line-verified 2026-12-17)

Chain (start_kernel → mm_core_init, init/main.c:1062 → mm/mm_init.c):

1. **memblock_free_all** (mm/memblock.c:2492-2503):
   - `free_unused_memmap()` (memblock.c:2280-2323) — **NO-OP in the
     slice config**: the early return `if (!IS_ENABLED(CONFIG_HAVE_ARCH_
     PFN_VALID) || IS_ENABLED(CONFIG_SPARSEMEM_VMEMMAP)) return;` —
     SPARSEMEM_VMEMMAP=y (reference defconfig; the generator's
     IS_ENABLED-assertion pattern covers extraction).
   - `reset_all_zones_managed_pages()` (memblock.c:2477-2489 →
     reset_node_managed_pages :2469-2475): managed_pages = 0 for every
     online pgdat's zones, ONCE (reset_managed_pages_done latch).
     CONSISTENT with the zonelist-window model: build_all_zonelists
     (mm_init.c:2648) runs BEFORE memblock_free_all (:2668) — managed =
     present at window time (design §3.9 step 3), reset here after.
   - `memblock_clear_kho_scratch_only()` — KHO (design §3.8 D9 recorded).
   - `pages = free_low_memory_core_early()` (memblock.c:2446-2465):
     memblock_clear_hotplug(0, -1) + memmap_init_reserved_pages() +
     `for_each_free_mem_range(i, NUMA_NO_NODE, MEMBLOCK_NONE, &start,
     &end, NULL)` → `count += __free_memory_core(start, end)` — the
     walk covers the NON-RESERVED memblock.memory ranges (the payload's
     RegionList memory model minus the reserved list — the reservation
     flows (M-B.7/M-B.8) established the reserved side).
   - `totalram_pages_add(pages)`.
2. **__free_memory_core** (memblock.c:2355-2370): start_pfn = PFN_UP
   (start), end_pfn = PFN_DOWN(end); `if (!IS_ENABLED(CONFIG_HIGHMEM) &&
   end_pfn > max_low_pfn) end_pfn = max_low_pfn;` (HIGHMEM unset → the
   clamp is LIVE); start >= end → 0; `__free_pages_memory(start_pfn,
   end_pfn)`; return end_pfn - start_pfn.
3. **__free_pages_memory** (memblock.c:2329-2350) — the chunk
   decomposition: while start < end: `order = min_t(int, MAX_PAGE_ORDER,
   __ffs(start))` (start == 0 → MAX_PAGE_ORDER — the __ffs(0)
   undefined-behaviour comment is in the frozen text); shrink while
   `start + (1UL << order) > end`; `memblock_free_pages(start, order)`;
   start += 1 << order. MAX_PAGE_ORDER = 10 (mmzone.h:31 —
   ARCH_FORCE_MAX_ORDER unset) → chunks ≤ 1024 pages, largest aligned.
4. **memblock_free_pages** (mm/mm_init.c:2409-2425):
   - DEFERRED_STRUCT_PAGE_INIT branch — config unset (dead).
   - `kmsan_memblock_free_pages(page, order)` — KMSAN unset → the stub
     returns true (verify the !KMSAN stub at include/linux/kmsan.h when
     writing §3.10) → pages proceed.
   - `__free_pages_core(page, order, MEMINIT_EARLY)`.
5. **__free_pages_core (meminit_context overload)** (page_alloc.c:
   1617-1665): nr_pages = 1 << order; MEMINIT_HOTPLUG branch dead
   (MEMORY_HOTPLUG? — verify config when writing §3.10); the EARLY
   branch: per page `__ClearPageReserved(p)` + `set_page_count(p, 0)`;
   then `atomic_long_add(nr_pages, &page_zone(page)->managed_pages)`
   ("memblock adjusts totalram_pages() manually" — managed RESTORED
   here, per freed range); clear_page_tag_ref (MEMCG — verify config);
   page_contains_unaccepted (memory encryption/TEE — verify x86 slice
   config; likely false) → accept_memory branch; finally
   `__free_pages_ok(page, order, FPI_TO_TAIL)` (:1665 — "Bypass PCP
   and place fresh pages right to the tail").
6. **__free_pages_ok** (page_alloc.c:1608-1616):
   `if (__free_pages_prepare(page, order, fpi_flags)) free_one_page(...)`.
7. **__free_pages_prepare** (page_alloc.c:1331+ / free_pages_prepare
   :1476-1479) — the bad-page/range checks (FPI flags) — TO MAP.
8. **free_one_page** (page_alloc.c:1569-1605): the FPI_NOLOCK trylock
   branch (boot uses the lock branch — verify flags); the
   trylock_free_pages llist drain (deferred pages — boot: empty?);
   **split_large_buddy(zone, page, pfn, order, fpi_flags)** (:1601) —
   THE buddy insert + coalesce core (:1537 — TO MAP; helpers: expand
   :1734, page_del_and_expand :1762, split_large_buddy callers :2161).

## Allocation path — SKELETON ONLY (TO MAP for §3.10)

- Slowpath: __alloc_pages → __alloc_pages_slowpath →
  get_page_from_freelist → rmqueue/rmqueue_buddy; watermark checks
  (zone_watermark_ok / __zone_watermark_unusable_free :3600+);
  migratetype selection + find_suitable_fallback (:2293, callers
  :2427/:2466); per-cpu pageset (pcp) batching — the boot path uses
  boot_pageset (build_all_zonelists_init :6157-6158 per_cpu_pages_init).
- First boot OBSERVABLE consumer: `__alloc_hash_table` (mm_init.c
  ~2360-2405 — the "Dentry cache hash table entries: ..." / "Inode-cache
  ..." prints, golden :63086/:63349) via alloc_pages_exact — these
  prints sit BETWEEN the M-B.9 zone cluster and the M-B.10 zonelist
  window in the golden (vfs_caches_init_early main.c:1059) — a FUTURE
  unit emitting them must position them BEFORE the zonelist window
  (recorded here for the D13-adjacent ordering analysis).
- Later consumer: kmem_cache_init (SLUB print, golden :67736+... —
  the slab unit).

## Config facts to verify when writing §3.10 (reference defconfig)

MEMCG / CGROUP / MEM_INIT / COMPACTION / MEMORY_HOTPLUG / KMSAN /
MEMORY_ENCRYPT (SEV) / TRANSPARENT_HUGEPAGE (known unset) /
CONFIG_ARCH_FORCE_MAX_ORDER (known unset → MAX_PAGE_ORDER 10) /
MAX_ORDER / SLUB vs SLAB / PREEMPT model (affects the alloc fastpath
locking) — each fragment's IS_ENABLED/config branch must be resolved
against .config with the generator-assertion pattern (M-B.9c precedent).

## Proposed sub-unit decomposition (for §3.10 to confirm/adjust)

- M-B.11a — design note §3.10 (this skeleton completed + allocation
  path mapped + verifiable-core plan + corpus plan).
- M-B.11b — boot free path payload (memblock→buddy bridge: the
  RegionList-minus-reserved walk + chunk decomposition + managed/
  refcount/reserved page-state model) + oracle leg (frozen fragments
  __free_pages_memory/__free_memory_core/memblock_free_pages/
  __free_pages_core-early + the free-list/coalesce core over a layout
  corpus → free-list-state dump differential).
- M-B.11c — allocation slowpath core (watermarks + migratetypes +
  rmqueue) + oracle leg (synthetic allocation corpus).
- M-B.11d — pcp/boot_pageset + fastpath (scope per §3.10).

## Verifiability notes

- Boot-level observability: the buddy unit has NO direct golden print
  until a consumer unit (Dentry/Inode-cache = vfs_caches slice; SLUB =
  slab). Differential evidence = oracle-level (free-list state,
  allocation outcomes) + the consumer units' boot DIFF-PASSes later.
  Record this honestly in §3.10 (the M-B.9/M-B.10 emission pattern does
  NOT apply).
- The free-list state after boot free IS a strong differential target
  (the chunk decomposition + coalesce are deterministic per layout —
  corpus = the M-B.9c/M-B.10c scenario shapes + holes/pageblock edges).