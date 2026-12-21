  **F.3c LANDED 2026-12-19**: the SPARSEMEM section era — the F.3b
  flat arena is REPLACED by the real sparse machinery in
  `rust/mm/page_alloc/src/sparse.rs` + the rebuilt section-backed
  `store.rs` PageArena. DWARF-pinned structures (pahole on
  btf-20261218T135138Z): `mem_section` 16 B (section_mem_map@0,
  usage@8); `mem_section_usage` = rcu 16 + subsection_map[1]@16 +
  pageblock_flags[4]@24 = **56 B/section** (supersedes the earlier
  32 B derivation); SECTION bits MARKED=0 HAS_MEM_MAP=1 IS_ONLINE=2
  IS_EARLY=3 IS_VMEMMAP_PREINIT=4 → SECTION_MAP_MASK ~0x1F,
  NID_SHIFT=5. EXTREME shape (MAX_PHYSMEM_BITS 46 → SECTIONS_SHIFT
  19, NR_MEM_SECTIONS 524288, SECTIONS_PER_ROOT 256,
  NR_SECTION_ROOTS 2048: 16 KiB root table align 64
  (INTERNODE_CACHE_SHIFT) + 4 KiB chunks). Walks mirror mm/sparse.c:
  memory_present FIRST-WRITER stamp `nid<<5 | SECTION_IS_ONLINE`
  then `|= SECTION_MARKED_PRESENT` (the `__highest_present_section_nr`
  C bss-global init 0 — the earlier u64::MAX sentinel was a real bug
  the marking test caught); memblocks_present (root table inside,
  sparse.c:203-209); sparse_init→sparse_init_nid→
  sparse_init_one_section (the CODED section_mem_map = block −
  (pnum<<15)×64 + the VM_WARN coded-collision → CodedMapOverflow +
  SECTION_IS_EARLY — x86 never sets PREINIT (hugetlb-only hook), so
  every present section populates) + sparse_init_subsection_map;
  per-present-section ONE PMD_SIZE memblock block (align 2 MiB, min
  __pa(MAX_DMA_ADDRESS) = 16 MiB — the RAW memblock variant upstream,
  with a RECORDED defensive zero-fill so the state gate's zero
  expectation holds); usemap pageblock flags (4 bits,
  NR_PAGEBLOCK_BITS=4) REPLACE the flat [u8;4096] pageblock map
  (BuddyObjError::PageblockMapOverflow retired); pfn_valid(pfn,
  max_pfn) = table section_present_pfn ∧ bound — host-tested
  EQUIVALENT to the old region-overlap predicate; the reverse
  translation pfn_of_addr = binary search over the MemmapSpan
  registry (RECORDED DEVIATION: replaces C's flat-vmemmap
  page_to_pfn arithmetic — the payload has no vmemmap mapping; the
  boot-slice registry cap 256 spans fail-loud as SpanRegistryFull).
  Payload: the mb5c sparse site runs memblocks_present + sparse_init
  through an (size,align,min)→addr callback = LIVE memblock
  alloc_range + zero-fill + the recorded 4 GiB identity-map clamp;
  the memmap_boot_pages fold (sparse.c:309) lands in
  F3C_MEMMAP_BOOT_PAGES for the F.3d Memory: line; the three C panic
  sites get the panic_model_sparse_fail sentinel (+ the boot-slice
  legs). The mb11 STATE GATE now iterates PRESENT SECTIONS (Class C
  — untouched zero — only inside present sections; absent sections
  are honestly UNBACKED, the upstream state). VERIFICATION: 10 new
  buddy_sparse_tests host tests (the layout pins, marking +
  idempotence, hole sections stay absent, the sparse_init encoding +
  the 56 B usage stride + the boot-pages fold, scattered DESCENDING
  blocks round-trip through the registry, the validity-partition
  equivalence, usemap 4-bit fields incl. the word-straddle
  pageblocks 15/63, subsection bits 4..=8, and the
  IndexAllocFail/UsageAllocFail/MemmapAllocFail/SpanRegistryFull/
  NoPresentSections fail-louds); the buddy_obj_tests + oracle-dump
  fixtures now run the REAL sparse walks (leaked-heap bump backing),
  oracle triangle third leg re-earned byte-exact; workspace 580/0;
  buddy clippy 0; payload clippy exactly the 8-baseline; matrix
  f3c-a 20/20 on image
  2457050168f1a36803cbfe09e280e02ebed60a912d4f68538a85404ae71b9bbd
  (docs/evidence/f3c-sparse-memmap-20261219/). OBSERVABLE DELTA:
  ONLY the meminfo Memory: line — m4096 reserved −32,740 K (the flat
  arena's 4 HOLE-section over-allocation −32 MiB, +28 K of tables:
  16 K root + 4 K chunk + usemap) moving toward the golden's memmap
  consumption; m256/m512/m2048 reserved += exactly the 24 K section
  tables (no holes there — memmap totals equal); reg-boot logs
  byte-identical to f3b-a modulo the build stamp.
