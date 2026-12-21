- **F.3 — struct page / zones / free_area real objects**
  (rust/mm/page_alloc + rust/mm/sparse): replace pfn-side shadow with
  per-page state; managed/totalram become real counters; buddy model
  consumes page objects; mem_init figures from real state.
  Sub-sequence (derived 2026-12-18 from the mm_core_init_early/
  mm_core_init call graph): F.3a object core (struct-page mirror +
  memmap arena + Zone/free_area/intrusive lists + buddy core + the
  memmap_init/reserved-marking/memblock_free_all walks) → F.3b
  payload memmap backing (memblock-allocated arena, real
  __init_single_page walk, PageReserved marking re-earned) → F.3c
  sparse mem_section/usemap structures + per-section memmap
  allocation (memory_present/sparse_init) → F.3d consumer rewiring
  (nr_free_pages/totalram_pages/managed become the LIVE counters
  feeding the Memory: line + the mb9 zone lines re-earned; mb12
  gates re-earned from the object path) → F.3e count-model free-path
  retirement once fully superseded (the alloc-side model retires with
  its consumers).
  **F.3a LANDED 2026-12-19**: `rust/mm/page_alloc/src/{obj,store,
  objfree}.rs` — the DWARF-pinned 64-byte struct page (layout
  extracted from a reference-.config DEBUG_INFO build
  /home/jeremy/ferrinux-ref/builds/btf-20261218T135138Z: flags@0,
  buddy_list@8/16, mapping@24, index@32, private@40, page_type@48,
  _refcount@52, align 16; free_area 72; ZONE bits 56..57, NODE
  58..63, PGTY_buddy 0xf0<<24, CHECK_AT_PREP 0x3fffff); flat
  SPARSEMEM_VMEMMAP arena; BuddyObjModel with real intrusive lists
  (link values = the C &page->buddy_list field addresses), the
  full merge loop (page_is_buddy checks LIVE, buddy_pfn carrier,
  buddy_merge_likely, the accounted/bare del split exactly as C),
  the __free_pages_prepare non-debug effect subset,
  __free_pages_core, memmap_init + init_unavailable_range (the
  pfn_valid section model), memmap_init_reserved_pages,
  memblock_free_all with the max_low clamp; NR_FREE_PAGES/managed/
  totalram/NR_FREE_PAGES_BLOCKS/nr_free_highatomic/highest_memmap_pfn
  counters. VERIFICATION: the oracle TRIANGLE —
  tools/oracle/buddy-free/run.sh now diffs C oracle == count model
  == OBJECT model byte-for-byte (558 lines, 8 scenarios); 9 object-
  core host tests (layout pins, page-state semantics incl. the
  VM_BUG colliders, 16 MiB pinned free case, the object-vs-count
  per-cell list-ORDER differential over 7 geometries, hole/reserved
  page states, both buddy_merge_likely FPI_NONE legs, the corrupt-
  list guard); workspace 570/0; payload clippy exactly the 8-
  baseline (no payload code change); matrix f3a-a 20/20 on image
  3df4faa0… (the object core is dead code in the payload until
  F.3b — the boot path is UNCHANGED).
  **F.3b LANDED 2026-12-19**: the payload memmap backing — the boot
  flow (mb5c site) now runs the REAL page-object era: (1) the
  calc_nr_kernel_pages pair RE-TIMED to the free_area_init tail
  (mm_init.c:1856 — before the memmap allocation; the M-B.14 window
  consumed it lazily at its own call site — the re-time PINS the C
  order; golden hash bins unchanged ×4); (2) the FLAT SPARSEMEM_VMEMMAP
  ARENA: one memblock_alloc (round_up(max_pfn,PAGES_PER_SECTION)×64B,
  PAGE_SIZE-aligned, zero-filled per memblock.c:1864) reserved in the
  LIVE MB5C_RESERVED at the sparse_init position (after
  calc_nr_kernel_pages, before setup_per_cpu_areas/HASH/free_all —
  every later top-down allocator lands below it; the arena's own
  struct pages end PG_reserved exactly like the C memmap pages),
  BuddyObjModel init_in_place'd into the MB11_OBJ_MODEL static (the
  ~7.6 KiB value is not a boot-stack temporary — the buddy crate
  gained a documented single `allow(unsafe_code)` on
  init_in_place, the crate default stays deny(unsafe_code));
  (3) memmap_init (the __init_single_page walk + pageblock seeds +
  init_unavailable_range holes) at mm_core_init_early:2635; (4) at
  the mb11 site: memmap_init_reserved_pages over the FINAL reserved
  list (the C free_low_memory_core_early order, memblock.c:2454 —
  the pinned tree marks reserved INSIDE memblock_free_all, NOT at
  mm_core_init_early: an early probe at the sparse site caught this
  — per-cpu/HASH pages are reserved-list pages with
  memmap_init_reserved_range marking); (5) the object
  memblock_free_all + the mobility gate from the mb10-window value.
  VERIFICATION (three gates, all LIVE in the boot): the FULL-ARENA
  STATE GATE (every slot vs the memblock-derived partition:
  initialized-self-link / PG_reserved [PFN_DOWN,PFN_UP) / hole-init /
  zero-tail + flags zone-id — the init+marking walks' functional
  state, witnesses recomputed from the region lists), the
  OBJECT-vs-COUNT handoff gate (per-(zone,order,mt) intrusive-list
  lengths == the count model's result.counts + Σ-listed /
  NR_FREE_PAGES / totalram / per-zone managed equalities), and the
  POST-FREE state gate (every reserved-list pfn stays PG_reserved,
  never a buddy page). STATE-GATE WITNESSES CAUGHT TWO REAL BUGS
  before green: (a) the reserved-membership predicate's tail-page
  bound (pfn_down vs the C pfn_up — image_end is not page-aligned);
  (b) the marking-walk timing (see (4)). OBSERVABLE DELTA ×4
  geometries: ONLY the Memory: line (reserved += exactly the arena
  — 4096/8192/32768/98304 K — moving toward the golden's memmap
  consumption; the check_meminfo contract stays structural; total /
  hash sizes / zone lines / zonelist / SLUB byte-identical).
  RECORDED DEVIATIONS: single flat arena (F.3c lands the per-section
  split + mem_section/usemap); arena CLAMPED to the payload's 4 GiB
  identity map (the M-B.6 stub page tables — the mb18f3_percpu
  precedent; the C direct map covers all RAM, so C's memmap may sit
  above 4 GiB on the q35 m4096 layout — consumption-identical; the
  payload mapping unit removes the clamp). Gates: workspace 570/0;
  buddy clippy 0; payload clippy exactly the 8-baseline; matrix
  f3b-a 20/20 on image 9e31b05c…
  (docs/evidence/f3b-payload-memmap-20261219/).
