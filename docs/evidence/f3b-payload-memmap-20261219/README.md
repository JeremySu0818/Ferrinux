# F.3b — the payload memmap backing (real struct-page era in the boot)

**Date:** 2026-12-19 · **Unit:** F.3b (docs/inventory/08-functional-obligations.md)
**Tree:** pinned v7.3.9 `d88db0afbbce` · **Image:** `sha256 9e31b05ce8e118dab918856e06ba0c8589e184e175780171df4d10ae81b9b8dd`

## What landed

The boot flow (`mb5c_memory_accounting`) now carries the REAL page-object
era between the zone cluster and the buddy free path:

1. **calc_nr_kernel_pages RE-TIME** (mm_init.c:1856): the hash-sizing
   pair is computed at the free_area_init TAIL (the mb9 site), before
   the memmap allocation — the pinned C order (sparse_init runs AFTER
   free_area_init in mm_core_init_early, mm_init.c:2628-2635). The
   M-B.14 window previously recomputed it lazily at its own call site
   (percpu era); the pair now feeds `mb14_vfs_caches_early` as the
   mm_init.c:260-261 statics.
2. **The memmap arena** (sparse_init mm_init.c:2634): ONE memblock
   allocation `round_up(max_pfn, PAGES_PER_SECTION) × 64` bytes,
   PAGE_SIZE-aligned, ZERO-FILLED (the memblock_alloc_try_nid memset,
   memblock.c:1864), reserved in the LIVE MB5C_RESERVED before
   setup_per_cpu_areas / vfs_caches_init_early / memblock_free_all
   (the C position; every later top-down allocator lands below it).
   The `BuddyObjModel` is `init_in_place`-built into the never-dropped
   `MB11_OBJ_MODEL` static (no ~7.6 KiB boot-stack temporary; the
   buddy crate keeps `deny(unsafe_code)` with ONE documented
   `allow` on `init_in_place`).
3. **memmap_init** at mm_core_init_early:2635 — the per-zone
   `__init_single_page` walk + pageblock MOVABLE seeds + the
   `init_unavailable_range` holes over the real arena.
4. **The mb11 site** — `memmap_init_reserved_pages` over the FINAL
   reserved list (the pinned C runs it INSIDE memblock_free_all —
   free_low_memory_core_early, memblock.c:2454 — after per-cpu/HASH
   reserved their extents), then the object `memblock_free_all` with
   the mb10-window mobility gate.

## Verification (three gates, LIVE in every flag boot)

- **STATE GATE**: every arena slot vs the memblock-derived partition —
  initialized self-links, PG_reserved iff reserved-list membership in
  the C `[PFN_DOWN, PFN_UP)` bound, hole pages initialized+reserved,
  invalid/tail slots untouched-zero, flags zone-id == span zone.
  Witnesses recomputed from the region lists, never from the model.
- **OBJECT-vs-COUNT gate**: per-(zone,order,mt) intrusive-list
  lengths (strict walks) == the count model's `result.counts`;
  Σ-listed == NR_FREE_PAGES == totalram == total_freed == the count
  model's total; per-zone managed equal.
- **POST-FREE state gate**: every reserved-list pfn (incl. the arena
  itself) stays PG_reserved and never appears as a buddy page.

The gates caught TWO real bugs before green: (a) the reserved
membership predicate's tail-page bound (pfn_down vs the C pfn_up —
kernel image_end is not page-aligned); (b) the marking-walk TIMING
(early probe at the sparse site failed on the per-cpu page — the
pinned C marks reserved inside memblock_free_all, not at
mm_core_init_early).

## Observable delta (×4 geometries, per-boot log diffs vs f3a)

ONLY the Memory: line changes — reserved grows by EXACTLY the arena
(m256 +4 MiB, m512 +8 MiB, m2048 +32 MiB, m4096 +96 MiB incl. the
q35 2 GiB-low-RAM layout's max_pfn = 6 GiB sections), moving toward
the golden's real memmap consumption; check_meminfo stays structural.
Dentry/Inode hash sizes, zone lines, zonelist, SLUB, rcu window:
byte-identical.

## Recorded deviations

- Single flat arena vs the C per-section memmap allocations + the
  mem_section/usemap tables → **F.3c**.
- Arena clamped to the payload's identity-mapped 4 GiB window (the
  M-B.6 stub page tables; the mb18f3_percpu `min(0x1_0000_0000)`
  precedent — first m4096 smoke FAULTED at the 5 GiB arena until the
  clamp landed). The C direct map covers all RAM, so the C memmap may
  sit above 4 GiB on the q35 m4096 layout; consumption (the reserved
  total the free path skips) is identical either way. The payload's
  mapping unit removes the clamp.
- buddy crate: `#![forbid(unsafe_code)]` → `#![deny(unsafe_code)]` +
  the single reviewed `#[allow]` (AGENTS unsafe-invariant rule).

## Gates

workspace 570/0 · buddy clippy 0 · payload clippy exactly the
8-baseline · matrix `f3b-a` **20/20** (logs in `matrix-f3b-a/`;
REG-CMP e820/cmdline ×4 + check_meminfo/check_zonemap/
check_rcu_window/check_cmdline_logbuf ×4).
