# F.3c — SPARSEMEM section era (sparse walks + per-section memmap in the boot)

**Date:** 2026-12-19 · **Unit:** F.3c (docs/inventory/08-functional-obligations.md)
**Tree:** pinned v7.3.9 `d88db0afbbce` · **Image:** `sha256 2457050168f1a36803cbfe09e280e02ebed60a912d4f68538a85404ae71b9bbd` (see `image-sha256.txt`; builds are not byte-reproducible — all logs below are from THIS build)
**Toolchain:** rustc 1.99.1 (58cf8f9c3 2026-10-13) · QEMU q35 (unchanged harness, tools/qemu/run_kernel.sh)
**Layout oracle:** `/home/jeremy/ferrinux-ref/builds/btf-20261218T135138Z` (reference .config: CONFIG_SPARSEMEM=y + SPARSEMEM_EXTREME=y + SPARSEMEM_VMEMMAP=y)

## What landed

The F.3b single FLAT arena is REPLACED by the real sparse machinery
(`rust/mm/page_alloc/src/sparse.rs` + the rebuilt section-backed
`store.rs` PageArena):

1. **DWARF-pinned structures** (pahole): `mem_section` 16 B
   (section_mem_map@0, usage@8); `mem_section_usage` = rcu 16 +
   `subsection_map[1]`@16 + `pageblock_flags[4]`@24 = **56 B/section**
   (supersedes the pre-F.3c 32 B derivation); SECTION bits
   MARKED=0/HAS_MEM_MAP=1/IS_ONLINE=2/IS_EARLY=3/VMEMMAP_PREINIT=4 →
   `SECTION_MAP_MASK = ~0x1F`, NID_SHIFT=5.
2. **SPARSEMEM_EXTREME shape** (MAX_PHYSMEM_BITS 46):
   SECTIONS_SHIFT 19, NR_MEM_SECTIONS 524288, SECTIONS_PER_ROOT 256,
   NR_SECTION_ROOTS 2048 → 16 KiB root table (align
   `1<<INTERNODE_CACHE_SHIFT` = 64, allocated at the
   memblocks_present position, sparse.c:203-209) + 4 KiB index chunks.
3. **The walks** (mm/sparse.c mirrors): `memory_present` first-writer
   stamp `nid<<5 | SECTION_IS_ONLINE` then `|= SECTION_MARKED_PRESENT`
   (the `__highest_present_section_nr` C bss-global init 0 — the
   earlier `u64::MAX` sentinel was a REAL bug the marking test
   caught); `memblocks_present`; `sparse_init → sparse_init_nid →
   sparse_init_one_section` (the CODED `section_mem_map` =
   block − base_pfn×64, the VM_WARN_ON coded-collision →
   `CodedMapOverflow`, SECTION_IS_EARLY — x86 never sets the PREINIT
   bit, the hook is hugetlb-only, so every present section
   populates) + `sparse_init_subsection_map`.
4. **Per-present-section ONE PMD_SIZE memmap block** (the x86
   vmemmap_populate_hugepages block shape, init_64.c;
   size = align = 2 MiB, min `__pa(MAX_DMA_ADDRESS)` = 16 MiB — the
   RAW memblock variant). Allocated through the payload callback
   `(size, align, min) -> addr` = LIVE `memblock::alloc::alloc_range`
   + zero-fill + the recorded 4 GiB identity-map clamp.
   `memmap_boot_pages` (sparse.c:309 fold) → `F3C_MEMMAP_BOOT_PAGES`
   for the F.3d Memory: line.
5. **Usemap pageblock flags** (4 bits/pageblock, NR_PAGEBLOCK_BITS=4)
   REPLACE the F.3a/interim flat `[u8; 4096]` pageblock map;
   `BuddyObjError::PageblockMapOverflow` retired. `pfn_valid(pfn,
   max_pfn)` = table `section_present_pfn` ∧ bound.
6. **Payload rewiring**: the mb5c sparse site (sparse_init
   mm_init.c:2634) runs memblocks_present + sparse_init for real; the
   `PageArena` is section-backed (reviewed unsafe deref accessors);
   the mb11 STATE GATE now iterates PRESENT SECTIONS (absent sections
   are honestly UNBACKED — the upstream state); the three C panic
   sites (+ the boot-slice registry/coded bounds) share the
   `panic_model_sparse_fail` sentinel.

## Deviations (recorded)

- **Registry reverse translation**: `pfn_of_addr` binary-searches the
  `MemmapSpan` registry (boot static, cap 256 spans = 32 GiB max_pfn,
  fail-loud `SpanRegistryFull`) — replaces C's flat-vmemmap
  `page_to_pfn` arithmetic (the payload maps the memmap blocks at
  their identity addresses, no vmemmap range).
- **4 GiB clamp** on the memmap allocations persists (M-B.6 stub page
  tables; the mb18f3_percpu precedent; consumption-identical — the
  payload mapping unit removes it).
- **Defensive zero-fill** of the RAW-variant blocks (upstream raw
  allocations are not memset; we zero so the state gate's zero
  expectation holds on reused qemu memory).

## Verification

- **Host tests:** `buddy_sparse_tests` 10/10 (layout pins;
  memory_present marking + idempotence; hole sections stay absent;
  the sparse_init encoding + the 56 B usage stride + the
  memmap_boot_pages fold; scattered DESCENDING blocks round-trip the
  registry; the pfn_valid partition EQUALS the old region-overlap
  predicate; usemap 4-bit fields incl. the word-straddle pageblocks
  15/63; subsection_map bits 4..=8; the five fail-loud legs
  IndexAllocFail/UsageAllocFail/MemmapAllocFail/SpanRegistryFull/
  NoPresentSections). `buddy_obj_tests` 9/9 + the oracle-dump third
  leg now run the REAL sparse walks (leaked-heap bump backing) —
  oracle triangle re-earned byte-exact. Workspace: **580 passed / 0
  failed**. buddy lib clippy: 0.
- **Gates:** payload clippy exactly the 8-warning baseline; build
  once via `cargo run --release -p xtask --quiet -- build` (xtask
  output in the image sha line above).
- **Boot matrix `matrix-f3c-a/`: 20/20** (reg cmp + meminfo/zonemap/
  rcu/cmdline_logbuf checks × m256/m512/m2048/m4096).
- **Regression vs f3b-a:** reg-boot logs byte-identical except the
  build-stamp line; the meminfo Memory: line moved EXACTLY as
  predicted:
  | geom | reserved f3b → f3c | delta |
  |------|--------------------|-------|
  | m256 | 8792K → 8816K | +24K section tables (root 16K + chunk + usemap; memmap totals equal — no holes) |
  | m512 | 13272K → 13296K | +24K (same) |
  | m2048 | 40152K → 40180K | +28K section tables (memmap totals equal) |
  | m4096 | 108760K → 76020K | **−32,740K** (4 HOLE sections × 2 MiB no longer over-allocated; +28K tables) — moving toward the golden memmap consumption |
- `matrix-f3c-a/smoke-m4096.log` — the post-build smoke boot
  (byte-identical to f3b-a's reg-4096 modulo the build stamp; no
  panic sentinels).
