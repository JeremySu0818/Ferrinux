# Functional Obligations Inventory (08) — adopted 2026-12-19

Basis: AGENTS.md "Functional-first enforcement" (2026-12-19). This file
audits every announcement-only / compute-for-log / partial model that
landed up to M-B.46-F against the enforcement rules, records the
outstanding FUNCTIONAL obligation behind each, and defines the
dependency-ordered functional track that will discharge them. The
per-unit detail of what was derived and how remains in
docs/inventory/07-implementation-classification.md; the golden windows
remain active regression gates (AGENTS.md: they are preserved and
re-earned from the functional path, never weakened).

## Audit verdicts (summary)

Classes below follow AGENTS.md: **F** = functional (real operations),
**P** = partial (real sub-operations, shadowed lifecycle missing),
**A** = announcement/compute-for-log (message production only — under
the 2026-12-19 policy these are UNIMPLEMENTED functionality).

| Unit | Class | What is REAL today | Outstanding functional obligation (upstream) |
|---|---|---|---|
| M-B.1/2/3 head+zeropage+early print | F+integrated | head_64 subset, page tables, early UART | (continue widening) |
| M-B.4/6b/6c decompress stub+piggy+gzip | F+integrated | real in-place decompress/relocate, byte-exact | — |
| M-B.5a e820 (rust/e820) | F+integrated | full C-oracle-differential processing of the live map | — |
| M-B.5b sanitize_boot_params | F+integrated | live boot_params mutation | — |
| M-B.5c/7 memblock (rust/mm/memblock) | F (subset) | RegionList add/remove/merge/find_in_range/alloc_range/phys_free + oracle | **ALLOCATOR INTEGRATION**: real consumers; initrd release must actually mutate reserved + hand pages to buddy (F.1 below); the `Memory:`/free figures must be read off live state |
| M-B.8 reservation flows | F+integrated | probe-verified + oracle | — |
| M-B.9/10 zone totals + zonelist echo | P | memblock-derived numbers, real ordering | real struct page/zone objects + a live allocator consuming zones (F.3) |
| M-B.11/12 buddy boot free + runtime alloc/free core (rust/mm/page_alloc) | F+integrated (model state) | real PFN free-list transitions, pcp path, conservation gates, oracle corpus | F.3a OBJECT core + F.4a-d FULL alloc/free surface as the SOLE payload runtime owner LANDED (object oracle dump legs OBJ-DIFF-PASS 260 + slub-init DIFF-PASS 1670 — this file's F.4 entry); remaining: ALL future consumers; initrd pages enter buddy via the real free path (F.1 — F.4d frozen-free leg) |
| M-B.13b/13e SLUB (rust/mm/slub) | F+integrated (boot init chain — mb13e runs the REAL kmem_cache_init over the seeded buddy at the golden position; consumer-less) | oracle-verified alloc/free/new_slab + the 13e boot matrix | real consumers serving through the caches (F.4) |
| M-B.21 xarray / M-B.22 vmap_area libs | F (library, unintegrated) | oracle differential | integration when consumers land |
| M-B.14 cache windows (dentry/inode) | F+integrated | REAL memblock_alloc HASH_EARLY at the C position + verbatim sizing | later hash consumers (F.12 inet tables) |
| M-B.16b/16c/19b.3/20f pgtable windows | A | size math over real page totals | real table allocation with their subsystems (F.6+/F.9) |
| M-B.18f percpu announce | P | link-time section facts | real setup_per_cpu_areas |
| M-B.24 sched/rcu/IRQ announces | A | — | sched_init/rcu_init/IRQ subsystem (F.6/F.7) |
| M-B.25 console pair + serial | **F — F.11b LANDED 2026-12-19 + F.VT con_init slice LANDED 2026-12-20** (registry console_setup/register_console + univ8250 CON_INITCALL chain; L122 re-earned from the producer; REAL con_init f7 cell re-earning L121 + the silent vt_console_driver NoMatch + LIVE vgacon device endstate gates; matrix f11b1/fvt1; evidence f11b-console-lifecycle-20261219/ + fvt-vt-console-payload/) | real console registry + 8250 console program on LIVE ports + real vt/vgacon con_init device state | vt layer lifecycle runtime, nbcon threads |
| M-B.25/26 srcu+pid/security/vfs windows | A | — | pidns/security/vfs lifecycles |
| M-B.27 cmdline echo + logbuf stats | echo F; **stats F — F.2 LANDED 2026-12-19** (usage_stats off the live ring; evidence f2-printk-logbuffer-20261219/) | live command line | per-message severity pins (F.2 outstanding) |
| M-B.28 percpu announce | A | — | (F.8 percpu) |
| M-B.29 ACPI/HPET/APIC window | A (MADT walk F) | MADT enumeration, checksums | check_timer post-print live receipt + timer_irq_works (first sti + jiffies receipt) + LIVE hpet_enable + legacy clockevent + setup_default_timer_irq LANDED F.7c 2026-12-19 (evidence f7c-live-20261219/; QEMU capability-period stand-in retired); LAPIC enable + IDT substrate LANDED F.7a; IOAPIC probe (live MADT/MMIO) + enable_IO_APIC RTE mask + check_timer prologue + ..TIMER re-earned from LIVE matrix/mp_irq state LANDED F.7b-LIVE 2026-12-19 (announce constants retired) |
| M-B.30 TLB pair | A (cpuid walker F) | cpuid 0x18 walk | cpuinfo/cacheinfo real state |
| M-B.31 CPU0 announce | A | — | boot_cpu_data lifecycle |
| M-B.32 mitigations+FPU | A (probe F) | cpuid feature words + XGETBV | fpu init + mitigation selection |
| M-B.33 smpbringup | A (MADT enum F) | LAPIC enumeration, REAL INIT-SIPI + trampoline + AP entry + TSC-sync LANDED F.21a 2026-12-20 (evidence f21-ap-bringup/f21a/) | per-AP cpu_init paging/IDT/TSS + idle tasks + calibrate trio (F.21b) |
| M-B.34 post-Memory initcalls | A (SMBIOS scan F, RTC read real) | SMBIOS scanner, CMOS read | real initcall ENGINE (F.5 — prerequisite for every driver-era line) + rtc/audit |
| M-B.35 device-probe window | A (ECAM/conf1 probes F) | MCFG math, CF8 probe | real PCI enumeration objects (F.9) |
| M-B.36-F ACPI tables/namespace window | P | acpi-parse crate: RSDP/root walk, FADT, AML namespace parse, _CRS decode, MADT | ACPI SUBSYSTEM: namespace objects, refcounts, tables lifecycle (F.8) — the crate stays, the lifecycle must become real |
| M-B.37-F PCI enumeration window | P | real conf1 traffic incl. BAR sizing | real pci_dev/pci_bus object model (F.9) |
| M-B.38-F interrupt-link window | P | AML _STA/_CRS/_DIS eval subset + PIRQRC writes (real MMIO/config writes!) | pci_link object model + irq routing (F.7/F.8/F.9) |
| M-B.39-F level-4 initcall window | P/A split | e820 RAM-buffer resource lines FUNCTIONAL; iommu facts config-derived | SCSI/USB/pps/ptp/ALSA/NetLabel subsystems; iommu default-domain |
| M-B.40-F vgaarb | P (device lines F) | live conf1 walk + PCI_COMMAND read | vgaarb arbitration state machine + misc device |
| M-B.41-F HPET cluster | P (content LIVE) | live HPET table+MMIO reads; clocksource crate registration math | real clocksource/clockevent framework (F.6) |
| M-B.42-F pnp resource window | P/A | DRAC claim, pnpacpi 251-id table vs LIVE ids, acpi_pm clocksource (F crate), IRQ-4 override chain; PF_INET announce RETIRED to F.12a 2026-12-20 | pnp device model |
| M-B.43-F net-hashes | **F.12a LANDED 2026-12-20 — FUNCTIONAL**: net-core crate `alloc_large_system_hash` DRIVES real `alloc_pages_exact` (LIVE buddy, make_alloc_exact tails) + `kvmalloc_array` (LIVE SLUB); ehash/bhash/bhash2/lhash2/ehash_locks/udp-3-array/IP-idents REAL allocs + real init loops over live spans (NULLS markers sampled); net_families/inet_protos/proto_list/inetsw registries with slot-identity gates; PF_INET/PF_UNIX printed from the real `sock_register` slot fills; buddy conservation + pcp + vmstat-delta gates; boot-stub identity map EXTENDED to flat 64GiB — the 4GiB-only stub map faulted the 4096 fixture's above-4GiB ZONE_NORMAL span writes, x86-compressed-boot deviation #10 SUPERSEDED (evidence f12a-inet-init/; matrix f12a2) | PF_UNIX announce — LANDED (real slot fill) | RECORDED (F.12a): proto_register SLAB creations; get_random seed fills (IP idents, Table-perturb, ehash secret); percpu legs; sysctl registrations; tcp_metrics; tcp_reno congestion list; pernet init bodies; socket() runtime; vmalloc/HASH_EARLY legs (fail-loud sentinels) |
| M-B.44-F rpc/pci run | 5 lines A; dump+CLS P/F | LIVE bus-0 window dump + CLS fold (real conf1) | sunrpc transport registration objects (F.12+); resource tree insertion |
| M-B.45-F initramfs/keyring/workingset | unpack A; **initrd-free F — F.1 LANDED 2026-12-19** (live memblock excision + poison + integrated buddy free + state gates; evidence f1-initrd-release-20261219/); keyring A; workingset sizing A (totalram now read off the live post-free state) | zeropage extent reads | initramfs cpio unpack; keyring subsystem; workingset refault |
| M-B.46-F level-6 device run | 10 lines A; button pair P; serial pair P | FADT synthesis DECISION + naming; pnpacpi walk replay + LIVE _CRS/io/irq + 16550A live probe | NFS idmap/keyring keys, 9p, asymmetric keys, bsg, elevators, nvram, drm bus-type: each a real subsystem; input/button subsystems; tty/serial core + uart core; initcall engine (F.5) owning the ORDER |
| (cancelled) M-B.47-F golden window | n/a — NOT implemented | — | the ahci/ata/scsi/loop lines await their real subsystems; live facts preserved in docs/evidence/functional-track-foundation-20261219/ |

Standing facts: every A-line above is recorded as `output_derivation`
evidence in status-map terms; NONE counts toward subsystem completion.
No golden window's regression will be removed without first re-earning
it from the functional producer (AGENTS.md migration rule).

## Functional track (dependency-ordered, from the pinned call graph)

The order below is derived from start_kernel()'s actual call graph in
the pinned v7.3.9 plus the concrete dependency edges above. Boot-log
lines are only produced by these units as a side effect of real
initialization; sequencing does not follow golden line order.

- **F.1 — memblock allocator integration + real initrd release**
  (rust/mm/memblock + rust/mm/page_alloc + arch/x86 glue): real
  consumers of memblock_alloc/phys_free; the initrd extent is removed
  from the LIVE reserved list and its pages are freed through the
  integrated buddy free path (pcp+buddy), with the golden free-size
  line derived from the ACTUAL state deltas; totalram read off live
  memblock state. **LANDED 2026-12-19**: image 0fc57af1…, matrix
  f1-a 20/20, window [15] re-earned from the functional producer,
  host contracts initrd_free_membership_coalescing_and_reuse +
  phys_free_returns_the_extent_to_free_space, evidence
  docs/evidence/f1-initrd-release-20261219/. Remaining F.1-adjacent
  obligation: further memblock_alloc/phys_free CONSUMERS arrive with
  F.2+ (each real allocation enters the live lists at its upstream
  site).
- **F.2 — printk log buffer** (rust/kernel/printk): the real ring
  buffer (prb subset), loglevel filtering, console flush ordering;
  payload messages become printk() calls with real severities; M-B.27
  logbuf-stats contract migrates to the real producer; preserves every
  golden byte via ordering+formatting. **DEFAULT-BOOT LEG LANDED
  2026-12-19**: crate `rust/kernel/printk` (ring bootstrap/reserve/
  commit/read-side + vprintk_store/record_print_text/print_time/
  suppress/console flush + setup_log_buf decision functions; 14 host
  tests incl. the data-less blocker fallback, ring-wrap suffix
  invariants and the upstream ringbuffer-KUnit data-integrity port); all 216 payload record() sites flow through
  vprintk_store + the synchronous boot-console flush; the "[    0.
  000000] " prefix is produced by record_print_text at read time;
  mb27 stats line reads usage_stats() off the LIVE ring; matrix f2-a
  20/20, image ab0fd818…, evidence docs/evidence/f2-printk-logbuffer-
  20261219/. Outstanding F.2 obligations (tracked): LOG_CONT merge
  family (desc_reopen_last/prb_reserve_in_last/data_realloc — lands
  with the first cont consumer); per-message severity pins (payload
  default KERN_INFO until producers map pr_* levels); dynamic-ring
  resize wiring (`log_buf_len=` / log_buf_add_cpu crossing →
  memblock_alloc consumers; add_to_rb host-verified); per-message
  local_clock timestamps CLOSED by F.6d (per-record ts from the
  sched-clock enable epoch); multi-console/
  deferred flush machinery (registers with F.6+/console drivers).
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
  **F.3d LANDED 2026-12-19**: the CONSUMER REWIRE — the object path
  becomes the PRODUCER and the counters become LIVE:
  (1) the mb11 allocator seeding walks the OBJECT free lists
  (per-cell, in the REAL intrusive-list order the F.3a oracle
  triangle pins) — the count free-model loses its seeding sink
  (Mb11SeedSink retired) and runs ONLY as the temporary equivalence
  witness (the D21 cell/Σ gates now verify the OBJECT-SEEDED
  allocator against result.counts; F.3e retires the witness);
  (2) the alloc-model pageblock seed reads the LIVE USEMAP
  (get_pageblock_migratetype — the C single-map state) gated
  per-pageblock against the count fold (usemap-vs-count);
  (3) the mem_init_print_info Memory: line (mm_init.c:2590-2594)
  now reads the live counters: available = K(nr_free_pages()) = the
  runtime owner's Σ-listed (the pinned account_freepages callers —
  :883/:971-1006/:7903 — pin that C's NR_FREE_PAGES counts the
  BUDDY LISTS ONLY: pcp adds/pops unaccounted, pcp→buddy accounts),
  reserved = K(physpages − totalram_pages()), total = the real
  region count; gates: object boot-fold equality (nr_free ==
  totalram — no bump-leg has run at this site) + nr_free ≤ totalram
  (a first smoke run CAUGHT the naive nr_free==Σ-listed expectation:
  the SLUB-era windows hold 21 pages at mem_init — in C nr_free <
  totalram there is the NORM, golden m4096 delta 1113 pages);
  (4) the F.1 initrd release performs the free_reserved_pages object
  legs (page_alloc.c:6543-6560: set_page_count(0) + ClearPageReserved
  per page — a new ObjError::NotReserved fail-loud + validate-then-
  mutate atomicity — + the adjust_managed_page_count fold: object-
  model managed_pages + totalram_pages += 1 per page, gated to grow
  by EXACTLY the released count; setup_per_zone_lowmem_reserve
  deferred with its first consumer, tracked; the list insert stays
  with the runtime owner per the D21 split, recorded). CHECK
  CONTRACT MIGRATION (AGENTS.md: historical log-only contracts move
  to the functional producers): tools/tests/check_meminfo.py check
  [5] had hard-required the pre-buddy §3.5 complement identity
  available+reserved==total on the replacement side — F.3d's live
  counters break it BY C SEMANTICS (the golden's own delta proves
  it), the matrix f3d-a run recorded the four expected failures;
  the contract migrated (docstring + code) to the buddy-era
  hard invariants (page-quantized figures, nr_free ≤ totalram,
  deltas reported for both sides; historical delta==0 evidence
  preserved in the archived f3*-a matrices). VERIFICATION: new host
  test free_reserved_pages_state_and_folds (state transitions, the
  folds, the NotReserved/misaligned/order-range fail-louds,
  no-partial-mutation atomicity); workspace 581/0; buddy clippy 0;
  payload clippy exactly the 8-baseline; matrix f3d-b 20/20 on
  image 81d7af10bd7132e536f4020399736f35ccd20256f336217cc9cda51d310fb56b
  (docs/evidence/f3d-live-counters-20261219/ — f3d-a kept as the
  check-migration trigger record). OBSERVABLE DELTA: ONLY the
  meminfo Memory: line ×4 geometries (available −92/−96K = the 21
  runtime-held pages + the 2-3 unaligned-edge pages the freed-range
  walk counts differently from the old phys−reserved∩mem formula;
  reserved +8/12K the mirror) — the golden gap NARROWS (our golden
  deltas 4452/5832…K vs our 92/96K — the remaining gap stays the
  tracked reservation-model undercount); reg boots byte-identical
  to f3c-a modulo the build stamp and the +1K text growth.
  **F.3e LANDED 2026-12-19**: the COUNT FREE-PATH RETIREMENT — the
  M-B.11b count model (BuddyFreeModel + the ListSink/NoopSink replay
  layering + boot_free_path_check + the D16 RANGE_INDEX_CAP
  positional index + the ffs64 transcription +
  panic_model_buddy_free_fail + the MB11_BUDDY_MODEL static ~37 KiB)
  is DELETED — the OBJECT PATH is the SOLE boot free (F.3d made it
  the producer; with the F.3c usemap the sole pageblock map there was
  no witness left to replace it). The gate re-anchors: (1) the
  build_all_zonelists mobility fold (page_alloc.c:6196-6199) moved
  verbatim into the NEW shared `buddy::mobility_disabled_from_present`
  (free.rs) — mb11 computes it from the mb9 zone geometry at the C
  position (after memmap_init, before memblock_free_all) and hands it
  to BOTH models (previously the count run's output field); (2) the
  object conservation gates compare the intrusive walks vs the LIVE
  free_area.nr_free counters + Σ-listed vs the live NR_FREE_PAGES +
  Σ per-zone managed == totalram (was: walks vs result.counts, Σ vs
  total_freed, managed vs result.managed — the witness). COUNTER
  SEMANTICS RE-LEARNED THE HARD WAY: the FIRST re-anchor compared
  the PER-(zone,order,mt) walk lengths vs nr_free — matrix f3e-a
  HALTED at `buddy-object gate cell (0,0,1) observed 0 expected 1`
  (the gate working as designed); the frozen tree re-derivation
  (__add_to_free_list :822 `area->nr_free++` with area =
  &zone->free_area[order] — only the free_list subscript takes the
  mt; __del_page_from_free_list :873 the mirror) pins nr_free as the
  PER-(ZONE,ORDER) Σ-mt counter — both cell gates fixed to Σ_MT (the
  sentinel prints mt == MIGRATE_TYPES as the aggregate marker)
  BEFORE any commit; f3e-a (12/20) kept as the trigger record,
  f3e-b the final gate; (3) the
  alloc-model D21 handoff gates compare the mirror's cell lengths vs
  the OBJECT's live cells (same re-anchor); (4) the usemap-vs-count
  pageblock gate DELETED (the usemap IS C's single map — its state is
  gated by the object conservation walks that consume it). TEST
  MIGRATIONS (contract moves, no weakening): buddy_free_tests.rs (8
  count pins) + buddy_free_oracle_dump.rs (the count dump leg)
  deleted WITH the model — their byte-exactness contract was carried
  forward by the F.3a/F.3b obj↔C triangle, which RE-EARNED the free
  corpus THIS UNIT (buddy-free run.sh is now the TWO-WAY oracle ↔
  object diff); the object-vs-count corpus test migrated 1:1 to
  object_free_corpus (same 7 shapes — now asserting the OBJECT's own
  state coherence: per-cell walk lengths == nr_free, no in-list
  repeats, listed == nr_free == totalram == freed, Σ managed ==
  freed); the buddy-alloc oracle dump's layout-back seeding
  re-anchored from the count ListSink replay to the OBJECT model
  (its own independent sparse fixture — the deliberate leg-
  duplication pattern) — RE-EARNED byte-exact against the alloc
  oracle THIS UNIT (the object-seeded lists reproduce the C boot-free
  list order for every alloc scenario, as the F.3d payload seeding
  does). lib.rs exports trimmed (RANGE_INDEX_CAP orphaned, deleted);
  stale ListSink/count-precedent doc comments migrated across
  alloc.rs/obj tests/main.rs. VERIFICATION: buddy lib clippy 0;
  payload clippy exactly the 8-baseline; e820/bootparam baselines
  unchanged; workspace 572/0 (−9 = exactly the two retired count-
  model test files: 8 pins + 1 dump; the corpus test migrated 1:1);
  buddy-free oracle DIFF-PASS (oracle == object, 558 lines);
  buddy-alloc oracle DIFF-PASS (260 lines); matrix f3e-b 20/20 on
  image 7d8527b4d4f871ee3fb44b9eb7718b2f2e40406a1a6d7024232087bbc01efdf1
  (reg boots byte-identical to f3d-b; the ONLY flag delta is the
  Memory: line class: bss −38K = the retired static, code −5K,
  reserved −44K/available +44K exactly ×4 = the released image
  reservation pages — the busy-managed delta stays the 21-page F.3d
  contract; matrix-f3e-a kept as the counter-semantics trigger
  record) — docs/evidence/f3e-count-retirement-20261219/.
- **F.4 — SLUB integration**: boot kmem_caches from buddy pages; the
  first real consumers are F.2's devkmsg + F.3's internals; dentry/
  inode/other cache windows (M-B.14) re-earned from real creation.
  **F.4a/F.4b/F.4c LANDED 2026-12-19** (object alloc core + runtime
  pcp free + alloc-oracle third leg; images 191a5c1b…/a42decd0…,
  matrices f4-a + f4-b 20/20, evidence docs/evidence/
  f4-buddy-obj-runtime-20261219/ + f4c-buddy-obj-alloc-oracle-
  20261219/): the COMPLETE buddy alloc/free surface now exists over
  the REAL page objects (rmqueue_smallest/steal/claim + fallbacks +
  prep_move/move_to_free_list + pcp commit/drain + runtime free with
  the real PageBuddy guard and real CHECK_AT_PREP reset), pinned
  byte-exact against the C oracle by the NEW object dump leg (260
  lines, OBJ-DIFF-PASS) while the count-model leg remains as the
  historical triangle witness. **F.4d LANDED 2026-12-19** (the
  runtime-owner FLIP, image 12d2e51168f7…, matrix f4-d 20/20,
  evidence docs/evidence/f4d-runtime-flip-20261219/): the
  MB11_ALLOC_MODEL static RETIRED from the payload entirely — the
  buddy OBJECT model is the SOLE runtime owner: objfree gained the
  :3000-3010 mt clamp, the pub free_frozen_pages entry (:2975-3020)
  and the FULL free_reserved_pages body (the __free_frozen_pages
  :6556 leg — the initrd pages now enter the buddy through the real
  pcp/drain machine), pfn_in_buddy (walk containment over the REAL
  intrusive lists); the slub/vmalloc/shrinker libs + 7 host fixtures
  run on `&mut BuddyObjModel` (the slub-init oracle leg RE-EARNED:
  DIFF-PASS 1670 — the REAL kmem_cache_init over the OBJECT buddy
  reproduces C byte-exactly); the keyring dual-bookkeeping collapsed
  to the single real transition with object-state gates; the meminfo
  gate contract MIGRATED with recorded rationale, never weakened
  (totalram boot-fold identity vs the live memblock view +
  nr_free<=totalram + the NEW Σ-listed==stat gate; printed nr_free =
  the object NR_FREE_PAGES stat — C's true read); +6 frozen-free
  host cells pinning the C drain semantics (free_pcppages_bulk
  re-reads the map :1525 — the commit clamp steers only the PCP
  list; memmap-init MOVABLE pageblock default). The count model
  stays the oracle-triangle witness (host tests only). The F.4 era
  is COMPLETE (a-d).
- **F.5 — initcall engine + linker-section table** (rust/kernel/
  init): real do_initcalls() levels; silent slots genuinely run their
  (short) functions; announcement windows are progressively replaced
  by real registered initcalls printing only after real success.
  **F.5 LANDED 2026-12-19** (new crate rust/kernel/init {lib}.rs —
  10 host cells; link.ld `.initcall` INIT_CALLS mirror; payload
  global_asm! `.initcall5.init` PREL32 cell registering
  clocksource_done_booting — the L258 window body IS the fs_initcall
  and its print now comes out of the engine walk; do_pre_smp_initcalls
  early-section walk + endstate/cell-encoding gates; evidence
  docs/evidence/f5-initcall-20261219/). **F.5b LANDED 2026-12-19**
  (hpet_late_init — the reference table's fs cell BEFORE
  done_booting's — registered as the engine's first fs cell: L255-257
  print inside the walk, intra-level ORDER gate-pinned by per-cell
  decode; evidence docs/evidence/f5b-hpet-20261219/): the remaining
  announcement windows (pnp L259, acpi_pm L263, NET L264+, ...)
  migrate into the table as their subsystems land (F.8/F.9/F.10/
  F.12); the payload param-table level pass and preemption-count leg
  stay recorded until those eras land.
- **F.6 — timekeeping/HPET/clocksource + timers** (rust/kernel/time):
  registration framework, jiffies tick, HPET device (live facts
  already preserved) — the M-B.41-F cluster re-earned.
  **F.6a LANDED 2026-12-19** (clocksource FRAMEWORK + registry;
  image e5996f9e…, matrix f6a-a 20/20, evidence
  docs/evidence/f6a-clocksource-framework-20261219/):
  `rust/kernel/time/clocksource/src/{framework,jiffies,devices}.rs`
  — the C registry state machine (clocksource_enqueue :1205-1218
  DESC-rating/ties-registration-order; __clocksource_register_scale
  :1303-1340; __clocksource_update_freq_scale :1226-1284 with the
  sec clamp + overflow loop + the update_max_deferment RE-DERIVATION
  of max_cycles (the jiffies-family .max_cycles=10 initializer never
  prints); enqueue_watchdog :705-718; select_watchdog :720-764;
  find_best :1085-1107 NULL-pre-finished_booting SILENT gate;
  __clocksource_select :1111-1160; done_booting :1187-1200 with the
  `curr = clocksource_default_clock()` assignment;
  __clocksource_suspend_select :840-858; jiffies.c:32-99 family
  incl. the register_refined_jiffies PIT mult leg; hpet.c:852-859/
  :1085; acpi_pm.c:96-104) — framework.rs 11 host tests incl. the
  golden cross-checks (jiffies/hpet@100MHz/acpi_pm/refined line
  values) + the enqueue-tie + silent-select + watchdog=hpet +
  suspend-None + duplicate-name fail-loud gates. PAYLOAD REWIRE:
  F6A_CS_REGISTRY .data static; the M-B.24 jiffies, M-B.29 hpet and
  M-B.42-F acpi_pm print sites became framework TRANSITIONS whose
  CsEvents render the (byte-identical) lines; registry STATE gates
  at the hpet window (watchdog=250, wd_list empty, VALID_FOR_HRES)
  + the M-B.41-F window (list_len 3, curr/suspend None, not yet
  finished). COVERAGE GAP CLOSED: the refined-jiffies line (golden
  L83) now emits from the REAL setup_arch-era registration
  (register_refined_jiffies(PIT_TICK_RATE) replayed at the M-B.9
  zone-window head — the earliest golden-aligned stream position;
  mult 255961088 = the hand-derived C-formula value).
  DEFERRED, tracked: (a) DONE BY F.6b (below); (b) the timer-arm legs
  of clocksource_start_watchdog (timer era F.7); (c) the
  override_name leg stays payload-sentinel-gated (B-41-1); (d) the
  suspend-clocksource pr_warn leg unreachable (no NONSTOP source).
  **F.6b LANDED 2026-12-19** (the TSC eras; image 391e829c…, matrix
  f6b-a 20/20, evidence docs/evidence/f6b-tsc-era-20261219/):
  `rust/arch/x86/kernel/tsc/src/lib.rs` + 10 host tests — the frozen
  v7.3.9 era chain (tsc.c + tsc_msr.c + tsc_sync.c:157 +
  init/calibrate.c + the setup.c:1021/time.c:83/main.c:1166-1169
  call-graph correction: tsc_init is NOT a device_initcall in this
  baseline — it runs in x86_late_time_init, matching the golden
  stream ..TIMER<tsc-early<delay<iTLB): quick_pit_calibrate
  :556-647 (full protocol: gate, 0xb0 mode, 0xffff preload,
  pit_verify_msb/pit_expect_msb 50000-bound, fail-fast
  extrapolation, 500 ppm gate, serialization recheck,
  MAX_QUICK_PIT_ITERATIONS=233);
  cpu_khz_from_cpuid :726-742 + cpu_khz_from_msr tsc_msr.c:154-160
  VFM table (frozen intel-family.h values) + native_calibrate_tsc
  :649-724 (leaf-0x15 ratio, SKL 0x16 fallback, Denverton pin);
  determine_cpu_tsc_frequencies sanity block :1442-1490;
  get_loops_per_jiffy/bogo_split; check_system_tsc_reliable
  :1218-1248 (the v7.3.9 correction: the QUAD calls
  tsc_disable_clocksource_watchdog — flag-clear ONLY, never sets
  tsc_clocksource_reliable); unsynchronized_tsc :1254-1282;
  tsc_early_flags/clocksource_tsc_early :1155-1168 (299, mask64,
  vdso TSC). The golden L127 registration reproduces max_cycles
  0x6a4510955e7 / max_idle_ns 881590788554 BYTE-EXACT at the golden
  host's 3686233 kHz (first exercise of the mask64 sec-600 clamp +
  clocks_calc_max_nsecs overflow-bound branch). PAYLOAD: three LIVE
  eras — era 1 tsc_early_era (CPUID identity + gates, quick PIT over
  real port I/O + rdtsc, golden L31-32 pair); era 2 tsc_init_era
  (live feature words, the framework tsc-early registration whose
  Registration event renders L127, watchdog/list state gates, the
  detect_art/TSC_ADJUST/ART sentinels); era 3 calibrate_delay_era
  (lpj_fine skipped leg → L128). M-B.41-F SWITCH MIGRATION (08
  item (a) CLOSED): the Switched-to print is now the framework
  done_booting() transition (curr=jiffies → select → tsc-early 299,
  byte-identical line, gates list_len 4 + wd_list 1 +
  watchdog_running true, must_verify-conditional); M-B.42-F gate
  list_len 5 + curr/finished. CHECKER MIGRATION (never weakened):
  check_rcu_window modeled sequence 40→42 (the two host-measured
  lines STRUCTURAL — shape + bogo/lpj formula + lpj==detected-kHz
  cross-checks per side; the byte-exact golden-constants contract
  lives in the tsc crate host test); new check [17] for the era-1
  pair. The matrix boots calibrate 3686.274 MHz LIVE vs golden-host
  3686.233 (11 ppm — measured quantities, the documented
  structural-comparison class).
  F.6b DEFERRED, tracked: the clocksource_tsc_early/tsc runtime legs
  (enable/resume/mark_unstable/tick_stable), the tsc clocksource
  read path (re-anchored to the F.7 timekeeping/tick era — a read
  function has no in-model consumer until timekeeping lands; its
  registration `clocksource_tsc` is genuinely golden-absent),
  TSC sync (check_tsc_sync_targets/ART consumers, tsc_async_resets),
  the nonzero TSC_ADJUST bootval bookkeeping (B-F6B-1 sentinel until
  the sync era), the multi-package topology walk (pinned 1 —
  recorded VM pin), the UV/SNP legs (recorded false), and the
  "clocksource: tsc:" line (init_tsc_clocksource: ABSENT from every
  golden — !TSC_KNOWN_FREQ → delayed work; genuinely absent, not a
  gap).
  **F.6c LANDED 2026-12-19** (the timekeeping CORE; new crate
  rust/kernel/time/timekeeping {lib,ntp}.rs + the x86-time
  `rtc.rs` module; design docs/design/f6c-timekeeping-tick-notes.md;
  image 0f33611d…, matrix f6c-timekeeping 20/20, evidence
  docs/evidence/f6c-timekeeping-20261219/): the frozen
  kernel/time/timekeeping.c + ntp.c boot subset as REAL state —
  `timekeeping_init` (persistent-clock validation arms incl. the
  pr_warn/clamp legs as live parameters, wall_to_mono landing,
  ntp_init + tk_setup_internals + TK_UPDATE_ALL publish),
  `tk_setup_internals` (mult/shift/cycle_interval/xtime_interval/
  ntp_error_shift/cs_tick_adj derivation + the rebind xtime_nsec
  shift conversion + cs_was_changed_seq), `__timekeeping_advance`
  (TK_ADV_TICK early return, ilog2/maxshift clamp,
  logarithmic_accumulation, timekeeping_adjust incl. the maxadj-warn/
  mult-overflow-bail/nsec-underflow legs, accumulate_nsecs_to_secs +
  second_overflow, tk_update_coarse_nsecs, publish), `update_wall_time`
  (`clock_was_set_delayed` = schedule_work ENQUEUED-state model),
  `timekeeping_forward_now` (max_cycles chunking) +
  `change_clocksource`/`timekeeping_notify` (forward-old + rebase-
  new + TK_UPDATE_ALL), readers (ktime_get/with_offset/raw/coarse/
  boottime/real/getboottime64/valid_for_hres) + the tk_fast latch
  publish; `NtpData` boot subset (ntp_clear/ntp_update_frequency/
  second_overflow leap TIME_/STA_ machine + the time_adjust drain
  trio + offset_chunk); the x86 RTC read (mach_get_cmos_time →
  mc146818_get_time → mc146818_avoid_UIP over the 0x70/0x71 pair,
  RTC_ALWAYS_BCD decode, ACPI-century/year≤69/mon-- legs, mktime64).
  TICK SEAM: `tick_periodic`'s tick-common.c:99 `update_wall_time()`
  is now a REAL callback (the RECORDED obligation at
  rust/kernel/time/tick/src/lib.rs retired; the tick_setup_tests
  WALL_UPDATES cell pins once-per-tick firing). PAYLOAD WIRING:
  F6C_TK/F6C_NTP statics; the L115 window runs the REAL
  timekeeping_init (RTC wall via the payload RtcPio + PIT udelay,
  boot_offset = ns_to_timespec64(local_clock()), jiffies bind at the
  live counter read, geometry gates re-earning the 16 host cells'
  pins LIVE: mult 256_000_000 shift 8 cycle_interval 1); the
  done_booting L258 window runs the framework switch AND the
  timekeeping change_clocksource leg (tsc-early slot rebase at
  rdtsc, forward consuming jiffies, IF-save/restore bracket — C
  `if (curr != best && !timekeeping_notify(best))` order, print
  after); f6c_ticker_read dispatch (jiffies pre-switch / rdtsc
  post); the per-tick era-exactness gate (ntp_error EXACTLY 0 +
  multiplier pinned — both boot clocks are exact);
  f7c_ktime_get/f7c_valid_for_hres rewired from frozen placeholders
  to the live timekeeper. Gates: host workspace 767/0 (743 + 16
  timekeeping + 8 rtc); tick/timekeeping/x86-time clippy 0; payload
  clippy EXACTLY the 8 pre-existing sites. STILL TRACKED (never
  faked): clock_was_set kworker EXECUTION (enqueued bit modeled),
  tsc_cs_enable vclocks leg (vdso era), adjtimex/syscall NTP inputs
  (boot subset: no STA_* writers exist yet), the suspend/resume +
  pvclock/vsyscall actuation, timekeeping_inject_sleeptime, the aux
  timekeepers (empty set), mach_set_cmos_time/mc146818_set_time
  (sync_hw_clock work era), update_process_times + profile_tick
  (unchanged), and the F.7c list's remaining legs.
  **F.6d LANDED 2026-12-19** (sched_clock/cyc2ns + real printk
  timestamps; final image 5593f35d…, matrix f6d-e 20/20 (code-
  identical earlier build c7e23d72… passed f6d-c 20/20), evidence
  docs/evidence/f6d-sched-clock-ts-20261219/): the tsc crate gained
  `SchedClock` (boot-CPU `struct cyc2ns` tsc.c:63-66 + `__use_tsc`
  :52, the seqcount_latch boot-era degeneration: both copies equal,
  read index 0), `Cyc2nsData` (asm/timer.h:28-33), `mul_u64_u32_shr`
  int128 form (+ split-half cross-check test), `__set_cyc2ns_scale`
  :149-187 (clocks_calc_mult_shift + shift==32→31 clamp :171-175 +
  the continuity offset), `cyc2ns_init_boot_cpu` :205-211,
  `native_sched_clock` :237-257 (the `__use_tsc` branch + jiffies
  fallback = 0 pre-tick, INITIAL_JIFFIES jiffies.h:316/timer.c:61);
  +7 host tests (crate 17). PAYLOAD: F6D_SCHED/F6D_JIFFIES_64
  statics (jiffies link-time init at the rust_main head); record()
  grabs `ts_nsec = local_clock()` at ENTRY (printk.c:2290-2296) →
  vprintk_store stores it (:2371) — the F.2 tracked tail "per-
  message local_clock timestamps" CLOSED, the boot-log ts column is
  genuine TSC ns from the enable epoch (golden's own L33 boundary);
  era-1's tsc_enable_sched_clock :1492-1501 legs LIVE (loops_per_
  jiffy :1494 + cyc2ns init at a live rdtsc sample + `__use_tsc`
  enable; use_tsc_delay's key stays tracked — no delay consumer
  yet); era-2 lpj_fine :1547 own leg. TS-COLUMN CONTRACT (defined
  here; measured-quantity class, never cross-side byte-compared):
  compare_boot [6] gates the exact `[    0.000000] ` prefix on the
  pre-enable golden-subset window BOTH sides; check_rcu_window [18]
  per-side zero-through-era-1-pair / never-zero-again / boot-CPU
  monotonic (golden-validated ×4 geometries). B-F6D-1 sentinel
  (printk.time=/notsc cmdlines + pv-platform): the golden-runner
  CPUID identity Pinned by live probe (matrix VMs are QEMU TCG:
  base leaf 0x40000001, "TCGTCGTCGTCG", features 0 — the golden's
  own boot proves the native sched clock there); any other
  signature (KVM kvmclock replaces native_sched_clock, kvmclock.c:
  116-121) or nonzero TCG features = fail-loud. FLAKE CLASS
  DOCUMENTED: quick-PIT convergence is a measurement — the golden
  C flakes 6/10 on this runner (evidence flake-rate dirs), the
  payload 1/10 (frozen-gate fidelity line-verified; the C `d1`
  pinning carries a first-window preemption forever); tools/tests/
  run_matrix.sh is now versioned with the bounded pit-fail retry
  policy (other sentinels = no retry). F.6d DEFERRED, tracked:
  `sched_clock_running` scd/gtod clamp layer (clock.c:269-300 +
  sched_clock_init/tick transitions — needs ticks, F.7 era),
  secondary-CPU cyc2ns tables (cyc2ns_init_secondary_cpus) + CPU-
  hotplug/PM-frequency re-scales (set_cyc2ns_scale cpumask legs —
  math shared, pinned by the continuity test), and the
  use_tsc_delay key consumer (delay era).
- **F.7 — interrupt subsystem**: **F.7a LANDED 2026-12-19** (evidence
  docs/evidence/f7a-irq-substrate-20261219/): real IDT install +
  boot-CPU setup_local_APIC over real MMIO with readback/SIDT/gate
  STATE gates (no new log lines; both existing APIC lines byte-
  identical); upstream trap-dispatch/IST/per-vector-stub = recorded
  F.7c/F.8 upgrade contract, sti never executed. **F.7b-PARTIAL
  LANDED 2026-12-19**: the irq_matrix PORT (rust/kernel/irq/matrix +
  rust/lib/bitmap) with the whole-file C differential
  (tools/oracle/irq-matrix run.sh: 280-line state dump byte-identical
  C vs Rust x8, derived boot-replay corpus, warn-multiset gate).
  **F.7b-LIVE LANDED 2026-12-19** (evidence
  docs/evidence/f7b-live-20261219/): the IOAPIC probe over the RUNTIME
  MADT (mp_register_ioapic VER decode via the MMIO window, the five
  golden INT_SRC_OVRs decoded through the legacy 10-byte entry layout
  bus@2/source@3/gsi@4/flags u16@8 — QEMU-live bytes captured and
  matched; NMI entries never registered per boot.c:571-585; golden
  drift = panic) at the first-consumer position feeding the LIVE
  gsi_top into the mb24 nr_irqs derivation; the init_IRQ-era vector-
  matrix boot replay (32 system vectors from the idt-crate table data
  as SINGLE source + cascade + online + 15 legacy assigns, state
  gates systembits_inalloc=2/allocated=15/available=186 + AMAP
  0xFFFB000000000000 pinned by the irq-matrix boot_replay_geometry
  cell to the oracle corpus); the setup_IO_APIC-era 15 ISA-pin
  irq_matrix_reserve transitions (cascade -EINVAL skipped, pins from
  the LIVE override decode); enable_IO_APIC (ExtINT scan,
  ioapic_i8259={-1,-1} state gate, clear_IO_APIC mask-all + per-pin
  RTE readback); end_local_APIC_setup=lapic_setup_esr (ESR/LVTERR
  readback); check_timer prologue LIVE (mask(0), LVT0 ExtINT rewrite,
  init(1) with IMR readback, live find_isa_irq_pin/apic, vector
  cross-gated against the live alloc map) — the ..TIMER line is RE-
  EARNED from live state and the announce constants are RETIRED. The
  8259A legs (mask_8259A_irq, init_8259A) are the golden-ACPI-boot
  subset; enable/unmask/mask_and_ack + the full legacy_pic ops table
  are the F.7c+ tracked obligations. Recorded deferrals (F.7b-live-2):
  mp_irqdomain_create/setup_ioapic_ids/sync_Arb_IDs/
  setup_IO_APIC_irqs/init_IO_APIC_traps (the domain-object legs) — ALL LANDED 2026-12-19, see the
  F.7b-live-2 LANDED block below. The
  F.7b-era corpus reserve model was RETIRED 2026-12-19 by the
  instrumented-reference experiment
  (docs/evidence/f7b-live2-era2-experiment-20261219/): the golden
  era-2 is the REAL 15-pin setup_IO_APIC_irqs chain (virq0 pinned
  0x30 act=1 zero ops; fourteen identity pins
  vector_configure_legacy-free + irq_matrix_reserve; traps a TRUE
  no-op via the cfg->vector=0xEF gate), the oracle corpus +
  boot_replay_geometry + semantics boot_era cells are re-anchored to
  the dump-point folds {allocated=1, available=200, reserved=14,
  systembits=2, amap=0x0001000000000000}, and the payload F7B_MATRIX
  gate re-anchored WITH the domain legs (LANDED, below). Open corpus-derivation
  follow-up (no fold impact): live system_map word0 carries system
  bits for vectors 3/14/20 that the idt.c-parsed corpus list lacks
  (both below alloc_start=0x20). **F.7c-LIVE LANDED
  2026-12-19** (evidence docs/evidence/f7c-live-20261219/, design
  docs/design/f7c-first-live-irq-notes.md): the FIRST LIVE
  interrupts. (a) LIVE hpet_enable over the runtime ACPI HPET table
  + MMIO (freq/ID/channels/cfg sanitized from LIVE reads — the
  pinned QEMU capability-period stand-in RETIRED; the golden
  max_idle_ns triple re-earns the 100 MHz derivation) + the clock-
  source registration unchanged; (b) hpet_legacy_clockevent_register
  (FORCE-periodic legacy leg, HPET_CFG |= LEGACY with read-back) +
  clockevents_config_and_register → the real PERIODIC program
  (delta=100000 cycles @100 MHz, both CMP writes) + the REAL
  tick_handle_periodic binding + the REAL global_clock_event
  install (check_timer's top gate is now a live state check);
  (c) setup_default_timer_irq: request_irq over the new irq-core
  crate — fresh-action startup against the REAL no_irq_chip
  (noop_ret), check_irq_resend fresh-!PENDING 0, IRQS_STARTED/
  ACTIVATED state gates; (d) the mp_irqdomain_alloc CHIP slice for
  virq0/pin2 (MpChipData attr/preconfigure/irq_2_pin, ioapic_chip +
  handle_edge_irq install) at the pre-check_timer position;
  (e) check_timer POST-PRINT legs: irq_is_level EDGE (the level
  unmask arm correctly not taken), mp_irqdomain_deactivate (RTE
  masked read-back), vector_irq[0x30]=desc0, ioapic_configure_entry
  via setup_msg_routing + mp_irqdomain_activate (field-by-field RTE
  read-back), timer_irq_works (the boot slice's FIRST sti, TSC-
  capped pause, time_after(jiffies, t1+4) on the real JIFFIES_64
  with a STRICTLY-GREW state gate) + out: sti with rflags.IF read-
  back; (f) the IDT device/spurious ranges moved to the REAL packed
  per-vector stubs (0x20-0xEB → f7c_irq_entry, 0xEC-0xFF → the
  spurious sentinel) — L121..L122 adjacency re-earned with zero new
  lines, later windows run under live ticks (IF=1) with byte-
  identical output. Remaining tracked legs (NEVER faked): the
  ExtINT/virtual-wire/unmask-8259A fallback LADDER + the full
  mp_irqdomain dynamic-era objects — alloc_irq_from_domain's
  gsi path, mp_register_gsi, mp_irqdomain_free/remove (F.7b-live-2 LANDED the
  static setup_IO_APIC chain; the dynamic legs sentinel-guarded),
  check_irq_resend sw-resend actuation,
  update_process_times, profile_tick, hrtimers/nohz, __do_softirq
  body (pending check live, nonzero = loud), calc_global_load,
  spurious_interrupt pr_emerg ISR legs, IST stacks + the 0x00-0x1F
  halt intermediates (die era), delay_without_tsc fallback (TSC-
  gated: the PIT udelay stays where upstream's TSC key is not yet
  on), pit_timer_init fallback world (sentinel at the hpet_enable
  Err leg). Gates the F.6c tick era. Enables interrupt-safe driver
  era.
- **F.7b-live-2 LANDED 2026-12-19** (evidence
  docs/evidence/f7b-live2-20261219/, design
  docs/design/f7b-live2-ioapic-irqdomain-notes.md with the
  implementation-era corrections; era-2 ground truth
  docs/evidence/f7b-live2-era2-experiment-20261219/ incl. the
  FIFTEEN-entry correction note): the REAL `setup_IO_APIC`
  irq_domain legs run LIVE over the live IrqMatrix, RETIRING the
  F.7b-era corpus-pinned reserve model (`f7b_matrix_isa_reserves`)
  and the F.7c `f7c_bind_timer_chip` CHIP-slice stand-in. (a) The
  probe runs the full ACPI-MP layer: five MADT INT_SRC_OVRs +
  `mp_override_legacy_irq`'s `isa_irq_to_gsi` INVALIDation (the 0→2
  override INVALIDates identity line 2 — the cascade's honest absence,
  `acpi_ioapic` also killing the `request_irq(2)` arm and
  `setup_ioapic_ids_from_mpc`) + `mp_config_acpi_legacy_irqs` → the
  golden FIFTEEN-entry `mp_irqs` + the `isa_irq_to_gsi` end state,
  all boot-state-gated. (b) `setup_IO_APIC`: `io_apic_irqs = ~PIC_IRQS`
  + `mp_irqdomain_create` (`ioapic_dynirq_base` 24) + the acpi_ioapic-
  DEAD `setup_ioapic_ids` gate + the modern_apic-DEAD `sync_Arb_IDs`
  gate (golden LVR VER 0x14 AND AMD family 0xf — the pre-implementation
  "VER 0x10" reading corrected; the crate carries the full dead-arm
  ICR body) + the 24-pin `setup_IO_APIC_irqs` loop through the new
  apic-crate vector legs: virq0 PINNED at 0x30 zero-op (act=1) + the
  fourteen identity pins `vector_configure_legacy`/`clear_irq_vector`
  free + `reserve_irq_vector_locked` (sioai fold gates
  {allocated=1, available=200, reserved=14} LIVE), per-pin MpChipData/
  ioapic_chip/handler/`legacy_pic->mask` bind chain, the traploop
  gates proving `init_IO_APIC_traps` a TRUE no-op via the 0xEF hw-cfg,
  the `vector_irq` end-state gates (0x30→desc0 prefill survives,
  0x32→desc2 never cleared, fourteen slots VECTOR_SHUTDOWN). (c) The
  corrected CHIP timeline: `init_IRQ` prefill + `init_ISA_irqs` bind
  XT-PIC + `handle_level_irq` + IRQ_LEVEL to all 16 descs BEFORE
  `time_init`, so `setup_default_timer_irq`'s startup takes
  `irq_enable`→`unmask_irq`→`enable_8259A_irq(0)` — a REAL PIC port
  write (cached 0xfffe, master IMR 0xfe, `pic-unmask-irq0` gate);
  fresh descs carry DISABLED|MASKED (irqdesc.c:131-134). (d) The
  check_timer-post `x86_vector_activate` pinned pair (discarded
  -EINVAL empty-mask attempt + the `assign_vector_locked`
  early-return, ZERO-change gated) and `ioapic_initialized = 1` after
  check_timer. irq-core: `IrqChip` callbacks take the desc
  (irq_data shape), `has_irq_mask_ack` + the loud
  `FlowOutOfModel::MaskAckCombined` gate (mask_and_ack_8259A never
  silently degraded), `handle_level_irq` + `handle_fasteoi_irq`
  landed with flow cells. Host cells: apic f7b_live2_tests (10),
  irq-core flow_tests (+5 → 14), i8259 pic_tests (+1 → 5); boot
  matrix re-earned 20/20. Remaining tracked (NEVER faked): the
  `alloc_irq_from_domain` dynamic-gsi/`mp_register_gsi` path,
  `mp_irqdomain_free/remove`, the vector-move machinery
  (prev_vector/move_in_progress/is_managed), `chip_data_update`'s
  reallocation `vector_irq` slot write, affinity/managed-alloc
  consumers.
- **F.8 — device/driver model core** (rust/drivers/base):
  kobject/kset/class/bus/driver/device, probe/bind lifecycle —
  prerequisite for the device-era announcement replacements.
  **F.8a LANDED 2026-12-19** (new crate rust/lib/kobject — the full
  lib/kobject.c lifecycle state machine + the kobject_uevent state-
  flag subset, 17 host cells; payload ksysfs_init runs the REAL
  kobject_create_and_add("kernel", NULL) at the do_basic_setup
  position with the kernel_kobj endstate gate, stream byte-identical;
  evidence docs/evidence/f8a-kobject-20261219/). RECORDED sysfs
  containment (docs/design/f8-kobject-base-notes.md §4, tracked
  until the fs/VFS era): kernfs nodes ABSENT (sd constantly NULL —
  the state_in_sysfs/auto-collision lifecycle IS modeled, no
  attribute files); uevent netlink send absent (state flags live);
  dump_stack companions absent; kobject_rename/get_ownership
  deferred; slot-table representation vs the DWARF 64B layout
 recorded (§6). **F.8b-i LANDED 2026-12-19** (new crate
 rust/drivers/base — the kset/kobject-level driver_init members
 devices_init/buses_init/classes_init/firmware_init/
 hypervisor_init/software_node_init with exact rollback legs, 6
 host cells; payload f8b_driver_init at the init/main.c:1470
 position with the 11-object/5-kset registry gate — kernel_kobj
 gains swnode's parent ref, gate-pinned refcount 2; evidence
 docs/evidence/f8b-driver-init-20261219/). **F.8b-ii+iii LANDED
 2026-12-19** (bus_register/class_register/driver_register +
 subsys_private + device_initialize/device_add/device_register/
 put_device + the full match/probe/bind machine + the device/bus
 uevent filters + platform_bus device + platform_bus_type +
 faux_bus_init + auxiliary at their exact driver_init sequence
 slots; 14 new devcore host cells; payload f8b_driver_init
 endstate gates (bus_kset [faux,platform,auxiliary], devices_kset
 plain devices, faux drivers-kset, model shape 2/3/0/1, print-ring
 halt on any divergence print); boot matrix f8b-probe — see
 docs/evidence/f8b-probe-20261219/). **F.8c LANDED 2026-12-19**
 (memory_dev_init/node_dev_init/cpu_dev_init/container_dev_init at
 the init.c:39-42 sequence slots — subsys_system_register with the
 dev_root hierarchy (core.c:3366-3374 get/put net-zero), the
 memory block model over the LIVE sparse present-section walk,
 node 0 + zone/nid intersect over the F.3 zone objects, cpu
 devices with arch_cpu_is_hotpluggable (setup.c:1323-1326)
 offline_disabled, container pr_err leg; 10 system_tests cells;
 derivation docs/design/f8c-system-buses-notes.md; matrix f8c2
 20/20 DIFF-PASS on image 22e7479d — THREE gate-expectation fixes
 found by boot with the base crate correct throughout: per-bus
 drivers-kset refcounts, root-device refs 1+nmembers, and
 PHYSICAL (not dense) memory block ids at the 4 GiB MMIO hole
 (memory.c:172/:806); evidence docs/evidence/f8c-system-20261219/).
 Recorded
 F.8-era pending obligations: bdi_init/devtmpfs_init sequence
 slots, sysfs containment, kset uevent netlink (F.12),
 faux_device_create machinery, DEVID_AUTO, platform resources,
 register_node cache/CPU-under-node sysfs links, cpu
 vulnerabilities sysfs legs, do_register_memory_block_under_node
 link pair.
- **F.9 — PCI subsystem objects** (rust/drivers/pci): pci_dev/
  pci_bus/resource objects over the EXISTING conf1 layer; BAR
  assignment real; vgaarb + enumeration windows re-earned.
  - **F.9a — resource core** (rust/kernel/resource): **LANDED
    2026-12-19** (host-verified: 17 differential cells over the
    pinned kernel/resource.c tree semantics — request/insert/
    release incl. the __release_resource release_child semantics,
    __insert_resource descent/absorb/partial-bad legs, the
    request_region busy-marker + window-descent machine; crate
    clippy 0 all targets, workspace 841/0). No boot surface yet:
    consumed by F.9b/c. Recorded pending legs: find_next_resource/
    walk family, __adjust_resource, expand_to_fit (CXL),
    release_mem_region_adjustable, muxed retry (condition-
    detected), procfs seq.
  - **F.9b-1 — pci access layer** (rust/drivers/pci access half:
    conf1/conf2 raw ops + ECAM table + pci_arch_init chain):
    **LANDED 2026-12-19** (crate `9a5dc2d` + payload wiring; boot
    matrix f9b1 20/20 on image 54b866cc… — golden lines #1-#3
    (ECAM add / reserved-as-E820 / type-1) re-earned from the live
    objects + end-state gates (ops selectors, port_cf9_safe,
    pcibios_last_bus, per-region MCFG match + bus-offset math,
    ioport_resource conf1 child, event bits zero); 14 host
    differential cells; crate clippy 0; workspace 855/0. Evidence
    docs/evidence/f9b1-access-20261219/. Pending legs panic/event-
    gated: conf2/type-2, $PCI pcbios ops, PCI_HAS_IO_ECS line,
    above-4GB/multi-segment MCFG, late iomem insert).
  - **F.9b-2 — pci objects + scan**: **LANDED 2026-12-19** (crate
    probe half `8255ce1` + payload wiring; boot matrix f9b2b 20/20
    on image 38569bae… — golden #8-#16 re-earned from the LIVE
    pci_create_root_bus/scan/survey (mb36f/mb37f announce models
    retired; #8-#9 + the 20 scan lines render from the crate print
    ring), the .initcall2.init postcore split with LIVE
    bus_is_registered/class_to_subsys gates, f8a/f8b moved to the
    do_basic_setup position, 9 host differential cells, payload
    endstate gates incl. live config readbacks + per-window claim
    trees + re-survey idempotence; workspace 864/0. Evidence
    docs/evidence/f9b2-scan-20261219/). KEY FINDING (found by the
    first f9b2 matrix 17/20): the q35 `_CRS` is NOT memory-size
    invariant (32-bit hole starts at VM RAM top; 64-bit hole is a
    fixed 32GiB window sliding above RAM; docs/design/f9-pci-notes
    .md §10) — the gates now derive those two windows from live
    invariants and ALL FOUR sizes render their own goldens' PCI
    region byte-exactly (31/31 lines per size; the announcement
    model had printed the 2048 geometry everywhere — a deviation
    no era checker compared). Live fact: QEMU e1000 MASKS the
    DEVCTL EXT_TAG write (belief-state pin, notes §8).
  - **F.9c — ACPI host-bridge leg + links + vgaarb** (#4-#7, #10,
    #17, #18) per docs/design/f9-pci-notes.md §4, sub-sequenced
    §9: F.9c-1 root-bridge/_OSC/#10, F.9c-2 pci_link objects
    (#17), F.9c-3 vgaarb objects (#18).
    - **F.9c-1 — AML `_OSC` evaluator + platform/host-bridge
      negotiation + OSC_OWNER**: **LANDED 2026-12-19** (crate half
      `7945c2a`: acpi-parse `exec.rs` minimal-but-real AML evaluator
      over the LIVE parsed namespace (the q35 `_OSC` opcode set;
      everything else explicit AmlBadOpcode/AmlOperandType/
      AmlNotInit/AmlNoReturnValue — no fabricated success) +
      `osc.rs` bus.c/pci_root.c negotiation legs + decode tables +
      mixed-endian guid_parse; 10 host cells anchored on the LIVE
      DSDT fixtures executing the actual 117-byte `_SB_.PCI0._OSC`
      body; pci crate `host_bridge_osc_owner` OSC_OWNER clear-only
      decode + all-native `pci_init_host_bridge` defaults + 1 cell).
      Payload half (this commit): mb36f L177 platform leg (config-
      derived 0x2a7eee mask gate, LIVE `\_SB_` probe, handshake
      silent-Err per bus.c, Ok→out-of-model detection), L185-L187
      negotiate_os_control (live ext-cfg support bit, REQ gate,
      event-driven renders, granted 0x14 + support gates, FADT
      NO_ASPM drift check), L196 from the OSC_OWNER native bits
      with the PME-only state gate; L181/L182 now RENDER from the
      MB36F_USE_CRS/USE_E820 mirrors (pcicfg-drop leg consumes the
      static); GATE_TOKENS += pcie_ports/pcie_aspm. Matrices on
      image e2ad1929…: f9c1 16/20 (the four failures were EXACTLY
      the check_rcu_window [5] 16-line deferred-era model — the
      harness contract was then migrated to the 21-line anchored
      window, strictly stronger) and confirming **f9c1b 20/20**;
      evidence docs/evidence/f9c1-osc-20261219/. All four -m sizes
      render the L176-L198 window byte-exact (incl. the five new
      lines).
    - **F.9c-2 — ACPI pci_link objects (#17)**: **LANDED 2026-12-19**
      (crate half `5d31e79` + payload half, this commit): `link.rs`
      produces the 16 PNP0C0F link OBJECTS from the LIVE parsed DSDT
      (scan-time `_STA` w/ 15 default + !present skip, `check_-
      possible`-faithful `_PRS` walk incl. the fill-at-raw-index
      continue-on-zero hole quirk, strict-0 `get_current`, the
      add()-internal order print→list_add_tail→`_DIS`-status-ignored
      via add_prepare/render/add_finish); `exec.rs` extended per
      f9-pci-notes §11 (NameString calls argc=flags&7, frame-local
      Name/Buffer decls, CreateDWordField byte-offsets, namespace
      Field R/W through caller RegionOps = conf1 `PirqCfgOps`,
      NullName-target And/Or); IQST/IQCR execute LIVE against the
      00:1f.0 PIRQRC registers so all 8 LNKA-H IRQs and the 8 `_DIS`
      bit7 RMWs are VM facts (read-back-gated). 4 host cells on all
      FOUR live fixtures incl. the 16-link census = golden
      L217-L232 + region-access census (24 reads/8 writes); crate
      30/30, clippy 0 both targets. THE WHOLE mb38f ad-hoc
      evaluator (~700 lines) DELETED with it — sentinel now wraps
      genuine AML errors + object gates only. Matrix **f9c2 20/20**
      on image 2b020d66…; evidence
      docs/evidence/f9c2-links-20261219/.
    - **F.9c-3 — vgaarb objects (#18)**: **LANDED 2026-12-19**
      (crate half `a5ee6d6` + payload half, this commit):
      `rust/drivers/pci/src/vgaarb.rs` runs the add-chain LIVE in
      the payload over the MB.37-F enumerated table (pci_is_vga
      class filter on dev->class; owns from LIVE conf1 PCI_COMMAND
      via VgaConf1; the integrated/discrete boot-device legs are
      explicit OutOfModel, the sysfb firmware-default identity is a
      zeropage-framebuffer sentinel — text-mode screen_info gated;
      check_bridge_sharing incl. the root-bus NULL-bridge
      pointer-equality pass), golden #18 rendered from the event
      stream and gated (count/decode_count/nevts/default devfn
      0x08/decodes 0x0f/owns LEGACY_MASK + FRESH PCI_COMMAND
      re-read); the old mb40f ad-hoc window (bus re-walk + local
      iostate strings) DELETED. 8 host cells (live q35 shape,
      non-legacy OOM, bridge-forwarding both ways, second-root-VGA
      flag marking, duplicate, fw-default supersession, strings,
      class filter); pci crate 32/32, clippy 0 both targets.
      Matrix **f9c3 20/20** on image be434b43…; evidence
      docs/evidence/f9c3-vgaarb-20261219/.
- **F.10 — ACPI subsystem core** (rust/drivers/acpi): namespace
  objects over the existing acpi-parse crate, tables lifecycle,
  events/SCI, processor; pnpacpi/glue/button lines re-earned.
  - **F.10a — scan device objects + pnpacpi objects (golden #19) —
    LANDED 2026-12-19** (crate `62195fd` + payload half this commit):
    acpi-parse devices.rs (namespace DFS = acpi_walk_namespace order,
    Method `_STA` evaluated through the interpreter — LNKA-H
    IQST/conf1 + HPET VEND/PRD_/SystemMemory, ids,
    acpi_ex_eisa_id_to_string, per-HID BUS-ID ida), pnpids.rs
    (251-id acpi_pnp table + matching_id), resources.rs
    walk_pnp_crs (pnpacpi rsparser consumer + the
    acpi_dev_get_irqresource override chain behind an
    `IrqOverridePolicy` the payload backs with the LIVE mp_irqs/
    io-apic/INT_SRC_OVR/Zen model), exec.rs SystemMemory regions +
    LAnd/LOr/LGreater/LLess + ShiftLeft/ShiftRight, aml.rs ACPICA
    node identity (scope re-entry 279→267, pinned). New
    `drivers/pnp` crate: PnpDev/PnpBus + ispnpiacpi +
    pnpacpi_add_devices (gate order 1-12, in-walk warning sink).
    Payload: golden #19 (L259-L262) re-earned — leg 1 claims from
    the scan-set objects (bid from acpi_device_add), leg 2 from
    pnpacpi_add_devices; the registry persists for the level-6
    serial8250 pnp probe (its ad-hoc replay DELETED, as were the
    mb42f ids/_STA/CRS-walker/matching_id/ispnpidacpi/irq_leg
    helpers ≈620 lines). 7 host cells pin the census + golden #19
    differentially. STILL OPEN in F.10: pnp *driver* match/probe
    objects (the 8250 pnp driver re-earn, F.11), tables
    lifecycle/events/SCI/processor, acpi glue.
  - **F.10b — fixed power-button pair (golden #20, L300-L301) via
    the REAL scan-fixed + default-enumeration + input core + button
    probe — LANDED 2026-12-19** (this commit; design
    docs/design/f10b-button-input.md): base crate DriverType
    .acpi_ids + DeviceRec .acpi_hid companion (+ platform_match
    :1450 acpi_driver_match_device exact-strcmp leg, companion set
    between device_initialize/device_add); acpi-parse: shared
    HidCounters + devices::add_fixed_device (acpi_bus_scan_fixed
    object legs: PWRF/SLPF bus ids, forced LNXPWRBN/LNXSLPBN hid,
    _STA 0xF), fadt.rs ACPI_FADT_POWER/SLEEP_BUTTON (+ the FADT
    `flags` OFFSET CORRECTION: 0x70/112, not 116 — the M-B.46-F-era
    "live 0x801" reading was offset-116 reset_register-head; real
    flags 0x84A5, bit4 clear bit5 set, fully validated against
    QEMU q35), fixed_events.rs (acpi_install_fixed_event_handler
    slot table), DevIds.hid_valid (platform_id gate); NEW crates
    drivers/input (input core era: class_register, device alloc/
    capability/register over the base device core, input_no, the
    :2440 event, class-glue path) + drivers/acpi/button (probe
    :672-768: table match, type switch, phys snprintf, fixed-event
    install, devm-unwind modeling; LID + control-method notify/GPE
    legs are EXPLICIT out-of-model errors, never fake success);
    payload: mb42f window gains the acpi_bus_scan_fixed objects,
    input_init (level-4 deviation documented), the REAL
    acpi_default_enumeration loop (scan-handler/pnp-table/system-
    dev/forbidden legs, _DEP + video-method sentinels, walk_pnp_crs
    decode-gate with second-override-line sentinel,
    platform_device_register with companion — 5 platform devices
    real: PNP0A08/QEMU0002/PNP0B00/PNP0103/LNXPWRBN), the scan set
    persists (MB42F_SCANSET), and the mb46f button synthesis block
    is DELETED — replaced by the real platform_driver_register +
    probe trampoline at the golden slot. 4 button cells + 3
    extended scan cells pin the chain. RECORDED UNMODELED (all
    console-silent on this family, explicit sentinels where they
    could print): container/processor/processor_container/link
    scan-handler SUBSYSTEM devices (their objects are consumed,
    not platform-enumerated — the container_subsys/LNXCPU/pci_link
    device bodies), the pdevinfo .res resource ATTACHMENT (device
    created resource-less; F.10 resource-model obligation —
    RESOLVED by F.10c below),
    physical-node attach (PCI/processor companions), EC opregion
    registration, device_init_wakeup (pure PM state), the PM1
    event-enable REGISTER WRITE of acpi_enable_event (lands with
    the events/SCI runtime), _DEP deferred-probe machinery, the
    video bus device, button remove/init sysfs legs, the input
    core's handlers/multiprotocol legs.
- **F.10c — `_CRS` → `struct resource` conversion + platform-device
    resource attachment + tree claims (golden L259 re-earned from
    the real tree) — LANDED 2026-12-19** (this commit; the F.10
    resource-model obligation closing F.10b's recorded pdevinfo
    .res delta): acpi-parse resources.rs gains the generic-device
    converter `acpi_dev_resources` (≙ `__acpi_dev_get_resources` +
    the acpi_dev_process_resource table: memory/io/address_space/
    interrupt legs, wire layouts pinned to drivers/acpi/acpica/
    amlresrc.h + aclocal.h:1126-1137 and the LIVE fixture dumps —
    small-IO bounds from `min + address_length - 1`
    (acpi_dev_get_ioresource), address-space flags incl. the
    producer bit0→IORESOURCE_WINDOW + translation-offset legs,
    granularity==0xfff⇒DECODE_10, caching==3⇒PREFETCH,
    write_protect⇒IORESOURCE_MEM_WRITEABLE, sparse bit5,
    IRQ-per-mask-bit through the policy's NEW `register_gsi` leg
    (x86 IO-APIC identity for ISA gsids; ≥16 fail-loud) with the
    valid_IRQ/irqresource_disabled COUNTED leg, DISABLED mem/io/
    address drops vs DISABLED-IRQ keep, and the fixture-absent
    descriptor shapes (0x81-0x85/0x89/0x8B/0x8C+) FAIL-LOUD —
    notably the LARGE 0x82 is GenericRegister, NOT an EndTag: the
    frozen walk_pnp_crs 0x82-EndTag convention is deliberately NOT
    reproduced, devres tests pin it); `adjust_resources`
    (acpi_platform_adjust_resources crossing-union); the resource
    crate gains the PnP IRQ/mem/io subtype constants; base crate
    `platform_device_add`'s REAL resource loop (name=dev_name fill,
    iomem/ioport root routing by resource_type, `insert_resource`
    against the LIVE tree with the conf1 ABSORPTION, the
    :835-841 unwind + -EBUSY, MAX_DEV_RES≙kzalloc -ENOMEM),
    DeviceRec .nres/.res stores with tree links (BUS/IRQ entries
    counted, never inserted); payload mb42f: the enum loop converts
    each DEVICE-type object's _CRS through the real chain (nwarn/
    adjust-merge/capacity sentinels) and registers with resources,
    leg 1 (acpi_scan_claim_resources) runs the SAME converter +
    the real `__request_region` against the LIVE iomem root with
    the scan.c:2743 BUSY-clear (the golden "acpi PNP0C01:00:
    Reserved [mem 0xb0000000-0xbfffffff]" line now prints from a
    genuine claim; the ad-hoc busy-seed model is DELETED), and a
    full tree endstate gate (ioport/iomem censuses, nesting,
    names, flags, conf1 absorption, events()==0; window bounds
    derived from the LIVE e820 RAM totals). Host cells:
    acpi-parse/tests/resources_devres.rs (4: per-mib expected
    tables for all 5 resource-bearing namespace devices decoded
    INDEPENDENTLY of the converter, adjust-noop, out-of-model
    shapes, disabled-IRQ leg) + drivers-base/tests/
    platform_res_tests.rs (4: fixture endstate incl. absorption +
    DeviceRec stores, -EBUSY rollback, resource-less unchanged,
    capacity ENOMEM). RECORDED UNMODELED: the e820 System-RAM/ACPI
    tree inserts and ioapic_insert_resources (a CLAIM-COLLISION
    sentinel guards DRAC vs the IOAPIC windows; the DRAC success
    holds either way — the ECAM/e820 device region is non-busy and
    MMCONFIG insertion is late_initcall), the "%pR expanded due to
    overlap" dev_info renderer (merge>0 sentinel), the
    "failed to claim resource %d" dev_err renderer (no fixture
    leg), IO-claims ≥ 0x100, and the fixture-absent descriptor
    decoders. **F.13a/b — ACPI SCI/PM1/GPE runtime (enable + fixed
    events + global lock + GPE create/walk/enable/polling + SCI
    request) — LANDED 2026-12-20** (this commit; design
    docs/design/f13-acpi-sci-pm1-gpe.md: boot chain fully pinned
    incl. the two enable_subsystem halves, the tbfadt PM1 split
    math, the GPE root-scope method walk, the \/_Sx sleep-package
    contract; live fixture facts captured
    docs/evidence/f13-sci-pm1-gpe/). Crate `acpi-acpica`
    (rust/drivers/acpi/acpica: hw/bitregs/evevent/evgpe/evgpeinit/
    evsci/osl — the evgpeblk+evgpeutil+hwgpe legs map MANY-TO-ONE
    into evgpe/hw) + payload (enable cell at the acpi_subsystem_
    init position; phase-2 FACS+fixed-init+GPE-create/ROOT-walk+
    SCI-request-on-desc-9+global-lock inside the acpi-init window;
    scan-era acpi_update_all_gpes with the L183 print RE-EARNED
    from the block model; the L178 "Interpreter enabled" print
    re-earned behind the functional enable_subsystem gate; the
    F.10b button trampoline re-routed to the REAL acpi_clear_event
    + acpi_enable_event PM1e legs — D-6; the post-button LIVE
    endstate gates PM1_CNT SCI_EN=1, PM1e==GLOBAL|POWER from the
    table, STS seed preserved, GPE EN/STS differential, desc9 "acpi"
    action level-high RTE, sci_count==0). The C root walk hands
    EVERY namespace METHOD (all _STA included) to the match decode
    — the old mb36 `_GPE.`-prefix restriction retired as a model
    artifact (spot boot f13spot1 pinned the fix). RECORDED
    DEVIATIONS (design §7): D-1 threaded handler as primary
    (F.11c precedent, flags keep SHARED|ONESHOT), D-2 GPE method
    EXEC dispatch = F.13d (CLOSED by F.13d below; at F.13a/b the
    seams fail-loud, boot-provably unreachable: status ∧ enable ==
    0), D-4 PM1b/GPE1 legs compiled
    never-taken, D-5 FACS s4 words captured without consumers.
    **F.13c — sleep-init (acpi_sleep_init: \\_Sx validity →
    sleep_states + L179 re-earn + the sys-off registry legs) —
    LANDED 2026-12-20** (this commit; matrix f13c1). Crate
    `acpi-acpica/hwxface.rs` (`acpi_get_sleep_type_data` — the
    `\_Sx_` Package validity switch: NOT_FOUND optional /
    non-Package OPERAND_TYPE / count-0 PACKAGE_LIMIT / Integer
    gates on elements [0..2] / single-DWORD (v, v>>8);
    `SLEEP_STATE_NAMES` = utglobal.c:25-33) + payload cell
    `f13c_acpi_sleep_init` at C's bus.c:1429 position (right
    after the L178 print, retiring the mb36f synthetic L179):
    the dmi-check legs (fixture year 2018 ⇒ acpi_nvs_nosave_s3
    mirror; acpisleep_dmi_table matches none ⇒ old_suspend_
    ordering stays false), sleep_states[S0]=1, syscore register,
    the S1..S3 suspend_setup loop (+suspend_set_ops, +s2idle
    set_ops), the S4 hibernate leg (+hibernation_set_ops, the
    acpi_check_s4_hw_signature=-1 FACS `hardware_signature`
    capture fed by the F.13b D-5 word), the S5 leg's THREE
    `register_sys_off_handler` registry entries (POWER_OFF_
    PREPARE/POWER_OFF/RESTART_PREPARE @SYS_OFF_PRIO_FIRMWARE,
    identities `acpi_power_off_prepare`/`acpi_power_off`), and
    the L179 print rendered from the LIVE `sleep_states[]` +
    the tts_notifier registration. LIVE gates (panic_model_f13_
    acpi_events): sleep-states=={S0,S3,S4,S5}, sys-off registry
    exact, sleep-ops legs, sleep-types==(S3 1,1; S4 2,2; S5 0,0
    from the four fixture DSDTs + probe), s4-sig==live FACS
    word. RECORDED: the ops/sys-off/tts RUNTIMES (suspend,
    power-off dispatch, \\_TTS eval) = the shutdown/PM eras
    (honest absence — registry+state modelled, no fake success);
    reduced-hw disjunct never-taken (full-HW FADT gate).
    **F.13d — GPE DISPATCH_METHOD EXEC (D-2 GPE leg) — LANDED
    2026-12-20** (this commit; design note §9, evidence
    docs/evidence/f13d-gpe-exec/, matrix f13d1): the FULL
    `acpi_ev_gpe_dispatch` + `acpi_ev_finish_gpe` + `GPE_
    CONDITIONAL_ENABLE` (evgpe.c:748-849, :655-687;
    hwgpe.c:265-272) in `acpi-acpica/evgpe` (new `GpeExec` seam
    threaded through detect/update_all/`sci_xrupt_handler`) + the
    REAL term-level MethodData CALL arm in `acpi-parse/exec` (a
    bare NameString term IS a call — psloop.c; rooted/scope-climb
    `ns_lookup`; `eval_method_gpe` = the
    ACPI_IGNORE_RETURN_VALUE GPE posture) + payload `F13GpeExec`
    executing `\_GPE._Exx` bodies over the LIVE namespace. Boot
    never dispatches (fixture STS 0) — the §5 `gpe-signal`/
    `gpe-endstate` gates re-earn that every boot; EXEC itself is
    host-cell verified (gpe_cells 11, f13d_gpe_exec 3). RECORDED:
    D-11 deferred-run INLINE (no workqueue era); D-8 pinned
    INTERPRETER GAP — `_E02` calls `\_SB_.CPUS.CSCN`, the
    CPU-hotplug scan (Acquire/While/SystemIO fields/Notify) is
    the unimplemented hotplug era: crate returns
    AmlBadOpcode(0x5b23) (pinned), payload PANICs `gpe-exec-gap`
    (never a fake AE_OK); D-9 GPE-region access fail-loud
    (untestable generic accessor refused). STILL
    OPEN in F.10: fixed-event handler BODIES (`acpi_button_event`/
    `acpi_rtc_event_interrupt`, the last D-2 leg — the
    `sci-fixed-dispatch` fail-loud, needs the button/rtc driver
    eras), tables
    lifecycle, processor, acpi glue (acpi_bus_type/LNXSYSTM:00).
    The input core's serio consumers LANDED with F.11c.
- **F.14 — rtc class/core + rtc_cmos (mc146818)** (rust/drivers/rtc
  + arch/x86 hpet rtc_emul): the golden `rtc_cmos PNP0B00:00` trio
  and the RTC runtime.
  - **F.14a LANDED 2026-12-20** (matrix f14a1; evidence
    `docs/evidence/f14a-rtc-cmos/`): FUNCTIONAL — `rtc_init`
    (class_register rtc_class + chrdev region state), the
    `platform_driver_probe(cmos_platform_driver)` binding of the
    F.10a PNP0B00:00 device via the live ACPI_CMOS_RTC_IDS leg,
    and `cmos_do_probe` split phase1/phase2 (print interposition
    ONLY, the C kworker-vs-init-thread input1 interleaving; every
    leg upstream-ordered within its phase): the LIVE
    request_region→nested rtc0 claim + rename_region over
    F9_RES_TREE, acpi_cmos_wake_setup over the LIVE decoded FADT
    (S4 bit7, day/mon alarm bytes @0x6A/6B, century @108=50 raw
    length-gated, rev>=3 gate re-verified: FADT2_REVISION_ID=3,
    actbl.h:267), device_init_wakeup (base devcore can_wakeup+
    wakeup_ws; L341 renders), the mc146818_does_rtc_work 1 s UIP
    probe, the rtc_lock cli bracket (irq_freq=1024,
    hpet_set_periodic_freq over the LIVE channel-0 mult/shift,
    REG_A←0x26, cmos_irq_disable REG_B RMW + hpet_mask, REG_C
    read), the LIVE 24H gate, hpet_rtc_timer_init (HPET T1
    one-shot ~16 ms ahead), hpet_register_irq_handler,
    request_irq(8, hpet_rtc_interrupt, 0, "rtc0") through the
    real activation/startup path (RTE read-back gate), the
    __devm_rtc_register_device legs (LIVE alarm read via
    mc146818_avoid_uip, alarm_offset_max select, rtc_initialize-
    Alarm state, device_add, L343), the post-register
    set_offset_nsec=5e8, nvram_size 242, acpi_rtc_event_setup
    (install+clear+disable → PM1e RTC bit net-zero asserted via
    live read-back), L344 rendered from live state. New crate
    `rtc-core` (class.c/core.c/dev.c/rtc-cmos.c decision legs, 11
    host cells); new module `x86_hpet::rtc_emul` (hpet.c:1180-
    1465 CONFIG_HPET_EMULATE_RTC: the single self-capping IRQ8
    delivery — reinit DISABLES T1 when hpet_rtc_flags==0 —
    UIE/AIE/PIE accumulation legs Err(()) fail-loud; 7 cells).
    Payload endstate gates ×6 groups (driver/core state, device-
    model rtc0+wakeup, resource-tree nested rtc0 flags
    IO|BUSY under PNP0B00:00, desc-8 action identity/flags/state,
    fixed-event slot installed-enabled-false + PM1 status W1C'd,
    HPET emul state + fired<=1 lifecycle). RECORDED ABSENCES
    (never falsely reported): the cdev core (chrdev MAJOR
    UNOBSERVABLE, dev_dbg-only — the bsg-251 pin stays separate),
    nvmem PROVIDER registration (the size leg is live), procfs
    /proc/driver/rtc, hctosys (config unset on this family),
    the wakeup_source OBJECT behind device_wakeup_enable
    (sysfs/debugfs/event legs = PM-era), suspend/resume/shutdown
    ops, the rtc_dev fops/ioctl runtime (/dev/rtc era: the
    UIE/AIE/PIE accumulation → rtc_update_irq dispatch seam —
    the crate's Err(()) legs are the fail-loud boundaries), and
    the button-era device_init_wakeup MIGRATION (the button
    driver's recorded-absent wakeup state should move onto the
    new base leg — a later PM unit).
- **F.15 — ACPI early table lifecycle** (rust/drivers/acpi/acpica
  tbtables + decompress-boot RSDP stage): the golden L37-L53
  lifecycle (checksum-verification line, 8 header lines, 7 Reserving
  lines) + the table state every later ACPI era reads.
  - **F.15a LANDED 2026-12-20** (matrix f15a2 **20/20**; evidence
    `docs/evidence/f15a-acpi-table-lifecycle/`): FUNCTIONAL — the
    full ACPICA locate/parse/install/reserve state machine
    (`acpi_boot_table_init` → `acpi_locate_initial_tables` →
    `acpi_initialize_tables` → `acpi_tb_parse_root_table` →
    `acpi_tb_install_standard_table` (index-target legs, SILENT
    full-array no-op, enabled-path dup/VERIFIED, DSDT
    install-on-FACP-leg + re-install-compare leg) → FACP hook
    (pinned acpi-parse fadt model) → `acpi_reserve_initial_tables`
    over the REAL MB5C memblock reserved list (RegionList::add =
    memblock_reserve mirror). Golden-values endstate gates every
    boot (DISABLED family: count 7, fadt/dsdt/facs indices +
    xfacs INVALID +
    dsdt_revision, sig order == golden install order, flags,
    reserve-COVERAGE, DSDT cross-check vs FADT reparse, header
    drift). Decompressor `get_rsdp_addr` stage fills
    boot_params.acpi_rsdp_addr (@0x070) — the payload's
    rsdp-bootparam CONTRACT gate. Consumer migration: `acpi_rsdp()`
    prefers the latched root pointer (osl.c), `acpi_find_table()`
    consults the INSTALLED descriptors (acpi_table_parse ⇒
    acpi_get_table — one-place migration of every era consumer),
    mb36f FACP/DSDT/SSDT-load/FACS legs read descriptors
    (walk_root leg retired). Crate seams generic for payload
    monomorphization (x86_64-unknown-none core is panic=abort —
    `dyn` calls fail payload codegen; canonical payload gates
    now run with the xtask RUSTFLAGS + --target none). RECORDED
    (design f15 §7): D-15-1 dmi_check_system quirk era, D-15-2
    kexec acpi_rsdp, D-15-3 EFI legs, D-15-4 legacy scan
    host-pinned, D-15-5 map-failure unreachable, D-15-6 table
    upgrade installs nothing, D-15-7 ACPI_EXCEPTION rendering —
    `disable_acpi` lineage stays fail-loud.
  - **F.15b LANDED 2026-12-20** (matrix f15b2 **20/20**; the
    f15b1 launch exposed and drove the check_rcu_window [10]
    anchor-contract migration (migrated checker re-passes the
    valid f15b1 boot rc=0); evidence
    `docs/evidence/f15b-acpi-boot-init/`): FUNCTIONAL — the
    `acpi_boot_init` era (golden L59-L68) at the TRUE setup.c:1241
    position (NUMA→cluster→refined-jiffies bracket), replacing the
    state-only F.7b probe placement. All legs real: PM-Timer
    FADT-select leg + `pmtmr_ioport` state; per-leg type-filtered
    MADT walks (actbl2.h:1276-1286 enums — pinned by BOOT-OBSERVED
    census probe after a guessed-enum first attempt dropped the
    type-4 LAPIC_NMI silently, documented in design §5): LAPIC
    census + `acpi_lapic`, LAPIC_NMI printer, IO_APIC →
    mp_register_ioapic (live MMIO VER) + the golden `IOAPIC[0]`
    print from live state, INT_SRC_OVR print→SCI arm (compat
    rewrite 0→3/0→3 modeled)→mp_override_legacy_irq→
    `acpi_sci_override_gsi`, mp_config_acpi_legacy_irqs, NMI_SRC
    print+TBD, Using-ACPI from REAL acpi_lapic&&acpi_ioapic, HPET
    space_id/seq/address decode + `hpet_address`/`hpet_blockid`
    + the print MOVED to this era (exactly-once verified). New
    state gates: lapic-census {0..3}, pmt==model==0x608,
    int_src_ovr bits, sci-gsi 9, PCAT_COMPAT + 0xFEE00000,
    HPET facts, f7b mp_irq/gsi gates carried. Sentinel family
    `f15b` incl. cmdline refusals at the first consumer point
    (noapic/nolapic/acpi_noirq/acpi=/acpi_sci=/
    acpi_skip_timer_override) and unmodeled-leg detection
    (synthetic-sci, x2apic, sapic, broken-HPET, extra BOOT/BGRT/
    SPCR tables). DEBTS (design §4/§5): generic_processor_info
    ownership (mb33), acpi_penalize_sci_irq (F.9 consumers pin
    effects), hpet_res late-era, NODE_DATA gap, DMI D-15-1.
    Cluster window byte-exact both geometries; workspace 1028/0.
- **F.16 — e820→RAMDISK setup-features cluster** (arch/x86/kernel
  setup.c :975-1076 legs; spec `docs/design/f16-e820-to-ramdisk-
  cluster.md`, golden gap L28-L37 m4096): NX configure/report, APIC
  static calls, DMI/SMBIOS, MTRR/PAT, SMP MP-table — the stream
  families between the e820 table and RAMDISK.
  - **F.16a LANDED 2026-12-20** (matrix f16a1 **20/20**, one
    sanctioned `tsc era pit-fail` retry; evidence `docs/evidence/f16a-nx-apic-static-calls/`; design
    `docs/design/f16a-nx-apic-static-calls.md`): FUNCTIONAL —
    `x86_configure_nx`+`x86_report_nx` (setup.c:848-870) with the
    exact generic_identify extended-CPUID chain (common.c:1061-
    1065) + `apic_setup_apic_calls` (apic/init.c:83-89, native-
    driver wiring FACT, 15 slots pinned) at the golden L26-L27
    position; `acpi_mps_check` documented MPPARSE=y config-gated
    no-op. Gates: nx-absent (after faithful NOTICE arm),
    `calls-after-native`+`native-base` cross-legs IN
    f7a_setup_local_apic (the initial in-era f7a_lapic_base gate
    was WRONG — F.7a latch not yet established; recorded),
    endstate. Windows BYTE-EXACT both geometries; windows checkers
    8/8 rc=0; reg compare_boot DIFF-PASS; workspace 1028/0.
    DEBTS: pte-mask word + static-call machinery to the
    page-table/APIC-driver-object eras.
  - **F.16e LANDED 2026-12-20** (matrix f16e1 **20/20**, all 8
    boots first-try; evidence `docs/evidence/f16e-mp-table/`;
    design `docs/design/f16e-mp-table.md`): FUNCTIONAL —
    `mpparse_find_mptable` + `smp_scan_config` (mpparse.c:556-636,
    setup.c:1076 position between max_low_pfn and the memblock
    ingestion): real 3-range 16-stride scan + EBDA leg over the
    identity-mapped low 1 MiB, the exact match predicate on the
    7.3.9 `mpf_intel` layout (physptr@4/length@8/spec@9/checksum
    @10 — an earlier spec sketch had the WRONG layout/length
    semantics, corrected from source pre-coding), the print byte-
    exact vs golden L37/L35 (fixture anchor 0x000f66c0 found LIVE
    in the third scan), memblock fp+mpc reserves idempotent in the
    REAL reserved list (check_meminfo rc=0 re-VERIFIED both
    geometries); `smp_found_config`/`mpf_base`/`mpf_found` state
    facts for the mpparse/topology era; `mp-absent` fixture-shape
    gate only.
  - **F.16b LANDED 2026-12-20** (matrix f16b1 **20/20**;
    evidence `docs/evidence/f16b-mtrr-pat/`; design
    `docs/design/f16b-mtrr-pat.md`): FUNCTIONAL — `cache_bp_init`
    (cacheinfo.c:751-757) + `mtrr_bp_init`/`get_mtrr_state`/
    `mtrr_build_map` + the full cache_map overlap engine (generic.c
    add/clr/rm/get_effective — literal translate incl. the merge
    scan-index corrections) + `pat_bp_init`/`init_cache_modes` +
    the REAL cache_cpu_init bracket (CR0.CD, SELFSNOOP-gated wbinvd,
    CR4.PGE save/clear, CR3 reload, mtrr_disable/enable, compare-
    only set_mtrr_state ⇒ zero fixture writes, pat_cpu_init wrmsr
    0x277 + flush). Golden L34/L35 render LIVE from the MSRs
    (fixture cap@0xFE=0x508, defType 0xC06, full-PAT
    0x0407050600070106). TWO spec corrections pre-landing
    (spec-corrections.md): `MSR_MTRRcap` is **0xFE** per the pinned
    msr-index.h:125 (NOT architectural 0xFE0 — the anomaly boot +
    reference-bzImage probe proved the baseline read); X86_FEATURE_
    MTRR = CPUID.01H:EDX[12] (not the extended word). Cleanup
    engine honestly ABSENT per `# CONFIG_MTRR_SANITIZER is not set`
    (stub + unregistered early_params); trim pre-trim legs faithful
    (defType≠UC live-return taken), real trim out-of-model sentinel.
    - **F.16c LANDED 2026-12-20** (matrix f16c1 **pass=20 fail=0**,
    8/8 boots reached-model (flag2048 attempts=3, flag4096
    attempts=5, sanctioned pit flakes), 20/20 comparators
    DIFF-PASS;
    evidence `docs/evidence/f16c-dmi-smbios/`; design
    `docs/design/f16c-dmi-smbios.md`): FUNCTIONAL — the DMI trio
    (golden L28-30) is decoded LIVE: the rolling-32B-window scan
    of [0xF0000,0xFFFFF] (_SM3_ then legacy _SM_/_DMI_ pair),
    dmi_walk_early + the literal dmi_decode_table walker (count/
    127 stops, FW_BUG corrupted-break, dmi_len TRIM as real
    state), dmi_decode idents types 0/1/2/3 (+release/uuid/type
    legs), the type-17 count+save memdev walks (exact-count arena
    array, size decode arms), print_filtered (\x%02x — the
    cluster-doc's space-replacement sketch corrected from source)
    + dmi_format_ids; extend_brk-equivalent arena (brk-overflow
    = BUG_ON analogue); pr_fmt "DMI: " caught missing at first
    spot boot and fixed pre-landing (evidence
    dbg-trio-missing-prfmt.log); Legacy + _SM3_ arms implemented
    (no sentinel), dmi_devices legs honest ABSENT (no boot-stream
    effect; tracked debt incl. dump_stack arch-desc + sysfs
    dmi_init). Spot zero-sentinel byte-exact same-position trio;
    reg compare_boot DIFF-PASS; 8 checker runs rc=0.
  - **F.16d-1 LANDED 2026-12-20** (matrix f16d1a **pass=20
    fail=0**, 8/8 reached-model [flag256 attempts=3, flag512
    attempts=2, sanctioned pit flakes], 20/20 comparators
    DIFF-PASS; evidence `docs/evidence/f16d1-nosave-pci-gap/`;
    design `docs/design/f16d1-nosave-pci-gap.md`): FUNCTIONAL —
    `e820__register_nosave_regions(max_pfn)` (setup.c:1257) walks
    the LIVE post-trim kernel table (the trim_bios_range page-0
    split IS the golden's first line); `register_nosave_region`
    literal (silent start>=end, adjacency-merged list state =
    hibernate-era debt, ARGUMENT-range Report print, nosave-cap
    = memblock_alloc_or_panic analogue);
    `e820__setup_pci_gap` (:1261) literal `e820_search_gap`
    (all entry types, SZ_4M seed, `>=` ties last, next-entry-start
    clamp, beyond-last leg) + faithful pr_err arm +
    `pci_mem_start` state (PCI-resource era debt). The final
    register call SILENT per-geometry (start==end==max_pfn,
    0xffdf/0x1ffdf/0x7ffdf/0x180000). PER-GEOMETRY gap line
    byte-exact all four goldens — INDEPENDENT host model
    `derive-nosave-gap.py` ALL MATCH pre-code (and caught the
    BIOS-constants + constant-gap-line author errors). Spot
    4096/2048/512/256 zero-sentinel byte-exact; reg4096
    compare_boot DIFF-PASS; 8 checker runs rc=0.
  - **F.16d-2 LANDED 2026-12-20** (matrix f16d2a **pass=20 fail=0**
    — 16 original + 4 after the flag256 boot exhausted 5 sanctioned
    pit-flake attempts and was re-run under the identical boot_model
    policy, reaching-model on try 8; all 7 flake logs preserved +
    verified sentinel-pure, evidence
    `docs/evidence/f16d2-paravirt/f16d2a/`; design
    `docs/design/f16d2-paravirt.md`): FUNCTIONAL —
    `init_hypervisor_platform()` (setup.c:1019, hypervisor.c:64-112)
    over the fixture-compiled table {vmware, ms_hyperv, kvm}
    (hypervisor.c:28-47 under the reference .config): live
    cpuid.1:EDX[31] gate, `nopv` early-token leg, table-order
    detectors (real CPUID sigs, F.16c DMI-serial strstr + REAL
    inl(0x5658) probe for vmware's else-if leg, kvm's
    0x40000000..0x40010000 step-0x100 scan), STRICT `pri >` merge;
    fixture = TCG native ⇒ honest silence (guest sig ⇒ C's
    `Hypervisor detected:` rendered FIRST then
    `f16d2-guest-era` fail-loud — init_platform/guest_late_init/
    pv_info-name/paravirt-patching/x2apic-hooks recorded as guest
    DEBT). `x86_init.oem.banner()` (:1269, x86_init.c:94 ⇒
    default_banner paravirt.c:42-46) prints the golden `Booting
    paravirtualized kernel on bare hardware` (L82 m4096/L79 others)
    exactly once; `F16D2_X86_HYPER`/`F16D2_BANNER_DONE` state.
  - **F.16d-3 LANDED 2026-12-20** (matrix f16d3a **pass=20 fail=0**,
    8/8 boots reached-model — flag512 try3 after two sanctioned
    `tsc era pit-fail` flakes, both logs preserved sentinel-pure;
    evidence `docs/evidence/f16d3-cpu-topo/`; design
    `docs/design/f16d3-cpu-topo.md`): CPU topology FUNCTIONAL at
    setup.c:1247 — the 9-line golden `CPU topo:` cluster derived
    LIVE: CPUID **0xB** ext walk (topology_ext.c:46-144, THE fixture
    shift source — proven live by the `f16d3-xtopo` sentinel detail
    `0xb` on image 82c51558…, both sentinel logs preserved as
    evidence) with parse_8000_0008 (topology_amd.c:14-46) as C's
    short-circuit fallback arm; the acpi_parse_lapic MADT walk →
    topo_register_apic with all check_for_real_bsp arms; silent boot-
    APIC registration on the C-early `apic_bsp_addr` MADT decode
    (the `lapic-base-unlatched` sentinel on image b1693bb4… forced
    modeling early_setup_apic_mappings' early decode — payload now
    SHARES one apic_bsp_addr() decode across the F.16d-3 boot-id
    read and the F.7a era); nr_assigned_cpus=1 reserved-CPU#0
    semantics (topology.c:66); MAX_LOCAL_APIC=32768 recorded with
    the 256-bit modeled window + f16d3-apiccap sentinel. Live-probe
    fail-loud legs PROVEN inactive on this fixture: 0x1F, 0x80000026,
    TOPOEXT (0x80000001:ECX[22]), NODEID (bit 19), x2APIC
    (APICBASE[10]); guest-era/future-fixture activation of any =
    honest sentinel, XTOPOLOGY MSR-boot-id variants unmodeled debt.
    Host model `derive-cpu-topo.py` ALL MATCH pre-code both goldens.
    `set_nr_cpu_ids(4)` state is the F.17 feed.
  - **F.17a LANDED 2026-12-20** (matrix f17aa **pass=20 fail=0**,
    8/8 first-try; evidence `docs/evidence/f17a-setup-percpu/`;
    design `docs/design/f17a-setup-percpu.md`): the M-B.28 pinned
    `setup_percpu:` announce RETIRED — the print now consumes live
    state (F16D3_STATE.nr_cpu_ids with the f17a-cpuid never-ran
    gate; cpumask.h:79 alias; F17A_NODE_POSSIBLE →
    f17a_setup_nr_node_ids hooked at free_area_init's mm_init.c:1826
    position), announce-before-alloc C order restored;
    check_cmdline_logbuf [3] anchor re-earned unweakened.
  - Follow-on pinned (OPEN, F.17): the M-B.27 flag-gated `Kernel
    command line:`/printk-logbuf announces must be MIGRATED to
    functional producers (producers pinned: NR_CPUS=64 config constant,
    `nr_cpumask_bits` ≡ `nr_cpu_ids` (cpumask.h:79, no
    CPUMASK_OFFSTACK), nr_node_ids via setup_nr_node_ids
    (mm_init.c:1710-1715), nr_cpu_ids = this unit) and `percpu:
    Embedded` re-earned from a real pcpu_embed_first_chunk
    (setup_percpu.c:117, percpu.c:3116: pages/cpu =
    PFN_DOWN(static+reserved+dyn), inputs PERCPU_MODULE_RESERVE+
    PERCPU_DYNAMIC_RESERVE-PERCPU_FIRST_CHUNK_RESERVE dyn_size +
    PMD_SIZE atom_size + the reference vmlinux .data..percpu layout
    for static_size) without weakening the anchor-based checker
    contracts. NODE_DATA stays with its dependency era.
  - **F.17b LANDED 2026-12-20** (matrix f17ba **pass=20 fail=0**;
    evidence `docs/evidence/f17b-degate-mb5c/`; design
    `docs/design/f17b-degate-mb5c.md`): the
    `mb5c_memory_accounting` entry
    `if !cmdline_has("ferrinux.meminfo") { return; }` gate is
    DELETED — the entire setup_arch-mid→start_kernel model chain is
    now UNCONDITIONAL (plain boots full-model: reg4096 normalized
    lines 22 → 299 = exact flag-boot parity; the normalized
    reg-vs-flag diff is precisely the cmdline-token echo pair + one
    live TSC value; ~277 golden-unconditional lines emitted on every
    boot; the flag token's remaining role is the echoed identity of
    the checker-facing flag boots). The 2026-12-20 audit
    (NO project-only output inside the region — pure behavior
    suppression) proved the deletion safe. Harness: compare_boot.py
    record-order check aligned to its DOCUMENTED protocol-subset
    contract (kind sequences truncated at each side's last mem/gap
    record; the pre-F.17b all-records form silently demanded the
    replacement emit NOTHING after e820; global cmdline/header
    uniqueness + full e820 byte-compare preserved; self-test ALL
    OK). Post-de-gate golden-gap audit (109 missing lines,
    evidence `f17b-missing.txt`) is the tail roadmap: first missing
    in golden stream order = L144 Performance Events (F.18a, design
    `docs/design/f18a-perf-events.md` complete), then L145 signal
    sigframe (F.18b), calibrate-delay trio + Total-of-4 bogomips
    (gated on genuine AP bring-up), mtrr-inconsistent cluster
    (SMP-entangled), SWIOTLB/loop/XFRM/INET6 initcall eras, the
    L368-374 tail cluster, Freeing-initmem (own-ELF honest values),
    Run /init.
- **F.18 — x86 perf events + signal-frame sizing** (arch/x86
  events + kernel/signal.c eras).
  - **F.18a LANDED 2026-12-20** (matrix f18aa **pass=20 fail=0**, attempts reg256=1 flag256=2 reg512=2 flag512=1 reg2048=1 flag2048=1 reg4096=1 flag4096=1, all boots reached-model;
    evidence `docs/evidence/f18a-perf-events/`; design
    `docs/design/f18a-perf-events.md`): golden L144
    `Performance Events: PMU not available due to virtualization,
    using software events only.` is now the output of the REAL
    detection chain — live vendor/family/PERFCTR_CORE/APIC bits,
    live amd_pmu template selection (legacy vs F15H + PERFMON_V2
    arms), the check_hw_exists config-loop bios bookkeeping and the
    genuine read/xor0xffff/write/readback probe trio EXECUTING real
    MSR ops (QEMU 11.1.4 TCG never traps these — source-verified
    default arms; the real 0xffff-vs-0 readback mismatch drives
    msr_fail, mirroring C's own emulator-detection comment), and
    the LIVE X86_FEATURE_HYPERVISOR bit = CPUID.1:ECX[31] selects
    the arm (cpufeatures.h word-4 table; QEMU sets 1:ECX[31] for
    every TCG model — target/i386/cpu.c:8486, the mechanism behind
    the golden's arm on bare TCG). out_bad_pmu zeroed-x86_pmu
    terminal state recorded. Empirical discovery during the unit:
    the interim EDX-leg boot printed C's faithful non-HV pair
    (`Failed to access perfctr msr (MSR c0010007 is 0)` — preserved
    in evidence) proving the trio's live side effects AND locating
    the wrong register; corrected the same unit.
    RECORDED UNMODELED (F.18a): (i) the probe-SUCCESS driver era
    (`%s PMU driver.` + perf_events_lapic_init + NMI handler +
    cpuhp + perf_pmu_register + the whole perf core/syscall stack)
    — sentinel-guarded `f18a-pmu-driver-success-era` (unreachable
    on TCG: readback always mismatches); (ii) intel_pmu_init /
    zhaoxin_pmu_init vendor arms — sentinel-guarded; (iii)
    hw_cache_event_ids table selection (internal, consumed by (i)).
  - FOLLOW-ON (OPEN): **F.16d-2 hv_bit fidelity correction** — the
    committed f16d2 model reads its HV gate bit from CPUID.1:EDX[31].
    (FOLLOW-ON AUDIT 2026-12-20, superseded text: the earlier claim
    "C never consults the bit" was WRONG — pinned C gates ALL THREE
    detectors on boot_cpu_has(X86_FEATURE_HYPERVISOR): vmware.c:
    464-483 (with the DMI else-if leg), mshyperv.c:336-338, kvm.c:
    915-924. The C bit is CPUID.1:ECX[31] (cpufeatures.h:136),
    always SET under QEMU TCG (cpu.c:8486), while EDX[31] is always
    CLEAR — so the model runs the wrong detector legs but lands the
    native verdict accidentally.)
    Behaviorally neutral on this fixture (TCG has no hypervisor
    leaves: signatures match no detector either way — both silent,
    matching the golden's bare-hardware boot), but a non-C register;
    correct by reading ECX[31] (keep the gates, keep nopv) in a
    small fidelity commit with the f16d2 matrix as the gate.
    **Merged into the F.19 fidelity-correction entry below.**
  - **F.18b LANDED 2026-12-20** (matrix f18ba ****pass=20 fail=0**, attempts reg256=1 flag256=1 reg512=1 flag512=2 reg2048=1 flag2048=1 reg4096=1 flag4096=1, all boots reached-model**;
    evidence `docs/evidence/f18b-sigframe/`; design
    `docs/design/f18b-sigframe.md`): golden L145
    `signal: max sigframe size: 1440` is now produced by the REAL
    init_sigframe_size chain (signal.c:211-227, early_initcall) —
    the sizing arithmetic lives in the NEW upstream-aligned lib
    crate `rust/arch/x86/kernel/signal` (init_sigframe_size +
    fpu__get_fpstate_size fpu/signal.c:511-529 + the legacy
    state-size decision fpu__init_system_xstate_size_legacy
    fpu/init.c:180-199), fed by the LIVE X86_FEATURE_FPU (1:EDX[0],
    cpufeatures.h:21) / FXSR (:43 EDX[24]) / XSAVE (:131 =
    1:ECX[**26**] — the correct bit) legs;
    round_up(732+15+(512+112)+63,16)=1440 re-derived by 4 host
    tests (tests/f18b_sigframe_derivation.rs) so no constants edit
    can silently drift the value (sigframe_ia32=732,
    _fpstate_32=624, fxregs_state=512, fregs_state=112 all carry
    pinned field-level derivations). The C statics
    max_frame_size/fpu_default_state_size (signal.c:207-208,
    consumed by the future sigframe-delivery era) are mirrored in
    F18B_STATE with an endstate gate; CONFIG_IA32_EMULATION/
    CONFIG_X86_32 are reference-config mirrors pending the Kconfig
    interface. RECORDED UNMODELED (fail-loud sentinels, both
    unreachable on the FXSAVE-without-XSAVE fixture): the no-FPU
    math-emu `sizeof(swregs_state)` sizing era; the XSAVE-live
    fpu__init_system_xstate()/init_xstate_size CPUID.0xD sizing
    era (xstate.c:717-758). check_rcu_window modeled window 43→44
    (signal anchor — unweakened).
  - **F.19 LANDED 2026-12-20** (matrix f19a **pass=20 fail=0**, attempts reg256=1 flag256=1 reg512=1 flag512=2 reg2048=1 flag2048=1 reg4096=1 flag4096=1, all boots reached-model;
    evidence `docs/evidence/f19-feature-bit-fidelity/`; design
    `docs/design/f19-feature-bit-fidelity.md`) (formerly NEXT/OPEN
    — feature-bit fidelity corrections, merged
    with the F.16d-2 follow-on above): (1) f16d2 — the HV-bit GATE
    is faithful (pinned 7.3.9 C: vmware_platform gates on
    boot_cpu_has(X86_FEATURE_HYPERVISOR) with the DMI+port
    else-if leg, mshyperv.c ms_hyperv_platform returns 0 without
    it, __kvm_cpuid_base (kvm.c:915-924) gates on it — the older
    ledger claim "C never consults the bit" is CORRECTED by this
    audit). The real bug: the model reads the bit from
    CPUID.1:**EDX**[31]; the C bit is word 4 = CPUID.1:**ECX**[31]
    (cpufeatures.h:136), which QEMU SETS for every TCG model
    (cpu.c:8486) — so today's model takes the WRONG detector legs
    (DMI+port instead of the 0x4000xxxx signature legs), with the
    native verdict accidentally still right. Fix: read ECX[31].
    Golden witness: the reference kernel runs with ECX[31]=1 under
    this fixture yet prints bare-hardware (all detectors 0 —
    TCG has no hypervisor leaves), so the correction is
    log-invariant by construction. Faithful-shape fixes ride
    along: vmware's two priority values (0x40000000 sig leg vs 1
    DMI leg), the `hypercall mode` pr_info INSIDE the detector
    (before the priority merge / detection print, vmware.c:
    476-478) with vmware_select_hypercall's live ECX
    VMMCALL=BIT(0)|VMCALL=BIT(1) mask (vmware.h:70-71), and ms_-
    hyperv's FEATURES-leaf (0x40000004) HYPERCALL/VP_INDEX
    pr_warn legs INSIDE the detector with C's return-0-after-warn
    (mshyperv.c:343-357); (2) mb32 — XSAVE feature read uses
    1:ECX[**27**] (OSXSAVE) instead of the C bit 1:ECX[**26**]
    (cpufeatures.h:131-132); (3) mb32 — `feat_eibrs` is derived
    from leaf-7 EDX[27], but C derives X86_FEATURE_IBRS_ENHANCED
    from MSR IA32_ARCH_CAPABILITIES (0x10a) bit 1
    (ARCH_CAP_IBRS_ALL, msr-index.h:127/129) OR
    (X86_FEATURE_AUTOIBRS = CPUID.0x80000021:EAX[8], word-20
    table) && !X86_FEATURE_SEV_SNP, common.c:1502-1506 —
    implement the faithful live chain (rdmsr 0x10a + CPUID
    0x80000021 leg; SNP leg only when AUTOIBRS sets, else
    sentinel-honest; golden's Retpolines print proves the fixture
    lands false either way). The leaf-7 bit-27 comment in mb32
    mislabels word-7 bit 30 (auxiliary word) — word 7 is
    Linux-defined scattered flags, NOT leaf-7 output; no C
    register correspondence (audit evidence: this entry).
    Implementation verification: reg4096 normalized-identity vs
    the F.18b baseline = ONLY permitted drift (build stamp, `tsc:
    Detected` MHz + derived max_cycles/lpj/BogoMIPS, `Memory:`
    kernel-code 806K→807K live-size line); flag2048/flag4096
    zero non-drift; reg2048 adds one SeaBIOS
    `Booting from ROM...` preamble-concat artifact (host serial
    timing, payload-invariant); four boots zero sentinels all
    reached-model; compare_boot DIFF-PASS; 8 window-checkers
    rc=0; clippy 8-baseline; workspace 1032/0.
  - **F.20 LANDED 2026-12-20** (matrix f20a **pass=20 fail=0**, attempts reg256=3 flag256=1 reg512=1 flag512=1 reg2048=1 flag2048=1 reg4096=1 flag4096=1, all boots reached-model;
    evidence `docs/evidence/f20-swiotlb-pci-dma/`; design
    `docs/design/f20-swiotlb.md` + analysis archive
    `docs/design/f20-swiotlb-notes.md`): the SWIOTLB/PCI-DMA era
    FUNCTIONAL in two payload eras (arch_mm_preinit->pci_iommu_alloc
    at the mm_init.c:2643 slot + pci_iommu_init at the rootfs
    level). Era A: REAL 64MiB pool + slots(24B×32768)+areas arrays
    from memblock (ARCH_LOW top-down pool search, ANYWHERE
    current_limit legs) + C's exhaustive live init loops (free-list
    `min(128-offset, nslabs-i)`, INVALID_PHYS_ADDR, memset) +
    `area num 4.` from the LIVE F16D3 cpu_possible mask (golden L103
    byte-exact) + faithful `iommu=`/`swiotlb=` early_param walkers
    + memory-CONDITIONAL pci_swiotlb_detect gate + table-census
    sentinels; Era B: the golden L290-L291 pair from LIVE pool state
    ((64MB) token byte-exact, addresses = permitted-drift placement
    class) or swiotlb_exit's silent legs. In-payload endstate gate
    (live data-structure reads + reservations + independent
    token/config defaults). m4096 gains EXACTLY the trio;
    2048/512/256 byte-identical vs F.19 modulo permitted classes.
    RECORDED UNMODELED (F.20, per design "Honest absences"): the
    DMA-API runtime consumers (map/unmap paths — no payload DMA
    yet), amd/intel IOMMU init eras (fail-loud on IVRS/DMAR table
    presence), Xen swiotlb (fail-loud on non-native hypervisor),
    `iommu=pt/nopt` default-domain legs + `swiotlb=track_hiwater`
    (fail-loud sentinels), SWIOTLB_ANY/REMAP/late(slab)/dynamic
    pools/cc_shared legs (config/xen unreachables), the
    swiotlb_exit REAL teardown (fail-loud if a pool exists while
    disabled), debugfs/hiwater accounting.
  - **F.21a LANDED 2026-12-20** (boot matrix f21b2 pass=20 fail=0 (of 20) — the
    f21a-labelled run on the fix14-only image hit the documented
    flag512 pit-flake-exhausted platform class (run_matrix.sh
    header policy; the golden C flake equally), so the gate is
    re-earned inside the F.21b matrix f21b2 on the superset image;
    evidence
    `docs/evidence/f21-ap-bringup/f21a/`; design
    `docs/design/f21-ap-bringup.md`): REAL secondary-CPU bring-up is
    FUNCTIONAL (the mb24/mb33 annotation trio + `smp: Brought up 1
    node, 4 CPUs` are now RE-EARNED from the live sequence, not
    models). LAPIC INIT-SIPI over the live MMIO window (the apic
    crate `send_init_sequence`/`wakeup_secondary_cpu_via_init`,
    host-tested against the exact MMIO trace + 4 cells in
    `rust/arch/x86/kernel/apic/tests/f21_wakeup_tests.rs`); the real
    warm-reset vector CMOS/BDA writes; a 16→32→64 `.tramp`
    trampoline copied to the memblock-ALLOCATED vector page placed
    at the C `reserve_real_mode` position (setup.c:1136, after
    `e820__memblock_setup` — the fold-consistency requirement, see
    design §5.5); per-AP entry with the live APIC-ID→CPU lookup
    (STARTUP_READ_APICID over the F16D3 map); per-CPU callin/online
    bookkeeping; the TSC-sync target/source rendezvous (CAS-retry
    warp loop reproducing C's `sync_lock` order) silent on pass; the
    `Brought up %d node, %d CPUs` count from the LIVE online mask.
    Functional witness: the in-payload endstate gate asserts
    `online == cpu_present` (all four REAL) + every callin ran + the
    reservation still live + the warm-reset BDA reads restored — the
    boot PANICS (never prints a wrong count) if a SIPI-landed AP is
    fake. Design §7 records the deviations (AP joins the BSP's live
    stub CR3 directly; shared boot GDT, no per-CPU GDT/TSS/IDT; AP
    interrupts stay disabled + `hlt` park; idle tasks / cpuhp state
    walks absent — the kick/wait phase is the observable surface;
    `smp_call_function_single` → a same-cpu request/mailbox
    substitution). Fail-loud sentinels guard every divergent leg
    (apicid/phys-present guards, non-integrated APIC, ICR delivery
    error, AP poison, wait-callin/online timeout, trampoline
    placement/copy readback, TSC-sync drift arms). First-boot debug
    chain (fix4→fix14, 7 distinct root causes incl. the LLVM `.code16`
    66h-prefix omission, the INIT-zeroes-GDTR/CR3 fact, the
    ptr16:16-vs-ptr16:32 far-branch encoding, the release-after-alive
    cpuhp deadlock, and the kick-time-reservation fold break) is in
    `debug-history.md`. RECORDED UNMODELED (F.21a, design §4):
    mtrr_save_state (F.22 owns it); idle-task creation + the cpuhp
    state machine; init_espfix_ap / per-CPU TSS/GDT/IDT; AP cpu_init/
    fpu__init_cpu/rcu/ap_starting legs; the tsc_sync failure arms
    (pr_warn trio / mark_tsc_unstable / TSC_ADJUST retry).
  - **F.21b LANDED 2026-12-20** (matrix f21b2 **pass=20 fail=0** (of 20); image
    f9548e90…; evidence `docs/evidence/f21-ap-bringup/f21b/`; design
    `docs/design/f21-ap-bringup.md` §5.9): the AP-side calibrate
    cluster is FUNCTIONAL. `f21_ap_calibrate_delay` at the exact
    `ap_calibrate_delay` position (post-sync, pre-online) runs the
    verbatim `calibrate_delay` leg collapse (per-cpu fresh-0, preset
    structurally 0, printed ⇒ silent announce) into LIVE
    `calibrate_delay_is_known` (constant_tsc via CPUID.80000007H:
    EDX[8], tsc_unstable structurally false — the golden drop lines
    witness the fixture failing the gate) → `calibrate_delay_direct`
    (5 double-sampled retries, 12.5% windows, drop loop — the golden
    L152-L154 family, byte-exact format incl. the TSC-wrap notice
    and the two-line failure message as ONE multi-line record) →
    fully-implemented `calibrate_delay_converge` fallback. `F21_LPJ`
    per-cpu slots (cpu0 = start_kernel snapshot at bring-up entry) +
    `F21_LPJ_GLOBAL` mirror (the `loops_per_jiffy` last-writer
    global) feeding `impress_friends` from the LIVE online mask
    (shape + count byte-exact, value measurement-derived; panic gate
    on any online cpu with a zero slot). First multi-CPU print era
    serialized by `printk_cpu_lock` (store+console atomic). Harness:
    check_rcu_window [2c] structural family contract (shape regexes,
    position window, exactly one Total, EQUAL processor counts;
    drop count/values = permitted outcome — the four goldens already
    disagree 2-3 drops / 31446.54…38112.37). Functional witness:
    reg4096 Total 29452.45 ⇒ per-AP mean 3681556 ≠ cpu0's 3686205
    (not the 4×-reuse 29489.64) — the APs MEASURED; reg2048 printed
    a genuine golden-magnitude drop `estimate 0 = 12996951` between
    node-line and Brought-up. The node-line commit already precedes
    every AP record (release is WAIT-phase only — no flush move was
    needed, §5.4 verified-at-landing). Two f21-labelled runs hit
    the documented pit-flake class (f21a flag512 exhausted; f21b
    reg4096 no-completion-sentinel, a single Rust panic whose cause
    was not reproducible in 20 clean follow-up boots — the panic
    handler now prints location+message for any recurrence).
  - **F.22 LANDED 2026-12-20** (matrix f22 **pass=20 fail=0** (of
    20); image 671f54ac…; evidence `docs/evidence/f21-ap-bringup/f22/`;
    design `docs/design/f22-mtrr.md`): the mtrr cluster is
    FUNCTIONAL. `f22_mtrr_save_state` (kick-time fixed-range MSR
    re-read, native_kick_ap :1104) + the `cache_aps_init`
    rendezvous (`f21_ap_park` poll + `f22_cache_aps_init` serial
    request/ack → each AP runs the F.16b `cache_cpu_init` bracket
    against the BSP-saved `mtrr_state`, correcting its zero MSRs
    and setting `smp_changes_mask`) + `f22_mtrr_init_finalize` (mb35,
    between PCI and kprobes) → `f22_mtrr_state_warn` — the golden
    L170-L174 quintet, pinned to mask == 0x07 (partial masks fail
    loud). Harness [4m] structural contract (5 exact shape regexes,
    contiguous between PCI-type-1 and kprobes, both sides).
    Verification: fmt clean, clippy exactly 8, workspace 1036/0, 6
    spot boots zero-sentinel with exactly 5 mtrr lines, 8
    window-checker runs rc=0 incl. [4m], compare_boot DIFF-PASS ×2,
    identity diffs vs the matrix-f21b2 baselines permitted-only.
  - **F.23 LANDED 2026-12-20** (matrix f23 **pass=20 fail=0** (of
    20); image b442ca66…; evidence `docs/evidence/f23-loop/`;
    design `docs/design/f23-loop.md`): the loop block driver
    registration era is FUNCTIONAL (golden L313). New upstream-
    aligned crates: `rust/block` (miscdevice registry, blkdev-major
    registry, blk-mq tag-set/gendisk shape, `add_disk`
    uniqueness) + `rust/drivers/block/loop` (`loop_init` leg
    order: part_shift gates, `misc_register` 237/"loop-control",
    `__register_blkdev(7, "loop")`, 8 pre-created gendisks
    first_minor i/minors 1/suppress_part_scan; `loop_add` +
    `loop_exit`; 6 host tests). Payload endstate gate re-reads
    the LIVE misc/major/8 gendisks; the print is re-earned from
    a successful init. Honest absence: the I/O path
    (loop_configure/transfer/thread) — never exercised at boot.
    Verification: fmt clean, clippy exactly 8 (payload) + clean
    new crates, workspace 1046/0, 6 spot boots zero-sentinel,
    8 window-checker runs rc=0 (no harness change — the line is
    outside all windows), compare_boot DIFF-PASS ×2, identity
    diffs vs the matrix-f22 baselines permitted-only.
  - **F.24a LANDED 2026-12-21** (matrix f24a **pass=20 fail=0** (of 20);
    image 609b3eef…; evidence `docs/evidence/f24-ahci/`;
    design `docs/design/f24-ahci.md`): the AHCI probe cluster
    is FUNCTIONAL (golden L315-L330 — all 15 lines byte-
    identical). New crate `rust/drivers/ata` (ahci + libata
    subset): `ahci_reset_controller` + `ahci_init_controller`
    register writes, `ahci_banner_lines` from LIVE
    version/cap/cap2/port_map + class string, `AtaPortDesc`
    accumulation, `ScsiHostRegistry` host_no counter,
    `ahci_probe` (enable → enable_ahci → register reads →
    reset → init → banner → IRQ → descs → scsi hosts → port
    reports); payload `f24_ahci_probe` over the LIVE F.9b-2
    devfn-0xfa record with an hba-drift endstate gate +
    `pci_assign_irq` (driver-core, before probe; pinned Q35
    _PRT entry). The pinned `ahci.h` layout (CAP 0x00 /
    PORTS_IMPL 0x0c / VERSION 0x10 / CAP2 0x24) was
    load-bearing — an initial spec-layout assumption read
    garbage on the live device. Honest absences: device
    detection (no devices attached); the ACPI GSIA line
    (L314, GPE-method era); e100/e1000/e1000e (F.24b).
    Verification: fmt clean, clippy exactly 8 (payload) +
    clean new crate, workspace tests, 6 spot boots zero-
    sentinel, 8 window-checker runs rc=0 (no harness
    change), compare_boot DIFF-PASS ×2, identity diffs vs
    the matrix-f23 baselines permitted-only.
  - **F.24b LANDED 2026-12-21** (matrix f24b2 **pass=20 fail=0** (of 20) on the
    print_device_info-complete image 1019a828…; evidence `docs/evidence/f24b-net/`;
    design `docs/design/f24b-net.md`): the Intel Ethernet
    cluster is FUNCTIONAL (golden L331-L340, all nine lines
    byte-identical). New crate `rust/drivers/net/ethernet/
    intel`: the three `*_init_module` banners + PCI driver
    registry, and the e1000e probe legs (enable, ITR default
    leg, PHC registration print, PCIe Link Status width,
    CTRL.RST reset, RAR0 MAC, eth0 line); payload
    `f24b_net_init` over the LIVE F.9b-2 00:02.0 record with
    registry-count + identity gates. Verification: fmt clean,
    clippy exactly 8 (payload) + clean new crate, workspace
    tests, 6 spot boots zero-sentinel, 8 window-checker runs
    rc=0 (no harness change), compare_boot DIFF-PASS ×2,
    identity diffs vs the matrix-f24a baselines permitted-
    only. Honest absences: TX/RX/interrupt/reset_hw/EEPROM
    paths; the ACPI GSIG line (L337); e100/e1000 probe paths.
  - **F.25a LANDED 2026-12-21** (matrix f25a **pass=20 fail=0** (of 20);
    STATUS CORRECTED by the 2026-12-21 recurrence audit
    (`docs/inventory/09-recurrence-audit-f24-f27.md`): usb
    registrations FUNCTIONAL, sky2 leg PARTIAL (record only,
    no pci_register_driver side effect));
    image 253d8b32…; evidence `docs/evidence/f25a-banners/`;
    design `docs/design/f25a-banners.md`): the driver-banner
    cluster is FUNCTIONAL (golden L341-L343). New crates:
    `rust/drivers/net/ethernet/marvell` (`sky2_init_module`
    version print + Yukon-2 id table) + `rust/drivers/usb`
    (`usb_register_driver` registry + usblp/usb-storage
    registrations); payload `f25a_driver_banners` with a
    registry-count gate. No fixture hardware matches any of
    the three drivers — registration is the whole boot
    effect. Verification: fmt clean, clippy exactly 8
    (payload) + clean new crates, workspace tests, 6 spot
    boots zero-sentinel, 8 window-checker runs rc=0 (no
    harness change), compare_boot DIFF-PASS ×2, identity
    diffs vs the matrix-f24b2 baselines permitted-only.
  - **F.25b LANDED 2026-12-21** (matrix f25b **pass=20 fail=0** (of 20);
    STATUS CORRECTED by the 2026-12-21 recurrence audit:
    dm + i801 FUNCTIONAL, hidraw + usbhid ANNOUNCEMENT-ONLY);
    image 6e62c9a1…; evidence `docs/evidence/f25b-cluster/`;
    design `docs/design/f25b-cluster.md`): the L350-L355
    cluster is FUNCTIONAL. New crates: `rust/drivers/md`
    (dm_register_ioctl misc 253 + version line) +
    `rust/drivers/hid` (hidraw + usbhid prints) +
    `rust/drivers/i2c` (i801_probe with SMBHSTCFG host
    enable + FEATURE_IRQ determination, SMBus byte-read
    transaction, spd_mem_type_line); payload `f25b_cluster`
    (dm → hidraw → i801 → usbhid → the DMI memdev walk for
    the SPD type line — the type comes from DMI, not an
    SMBus read, as the pinned i2c_register_spd shows).
    Verification: fmt clean, clippy exactly 8 (payload) +
    clean new crates, workspace tests, 6 spot boots
    zero-sentinel, 8 window-checker runs rc=0 (no harness
    change), compare_boot DIFF-PASS ×2, identity diffs vs
    the matrix-f25a baselines permitted-only.
  - **F.25c LANDED 2026-12-21** (matrix f25c **pass=20 fail=0** (of 20);
    STATUS CORRECTED by the 2026-12-21 recurrence audit:
    PF_INET6/PF_PACKET FUNCTIONAL, xfrm/seg6/ioam/p9/dns/
    irc ANNOUNCEMENT-ONLY);
    image 87e627bb…; evidence `docs/evidence/f25c-netfam/`;
    design `docs/design/f25c-netfam.md`): the net
    protocol-family cluster is FUNCTIONAL (golden L356-L364,
    all nine lines byte-identical in order). `rust/net/core`
    `families` module: `inet6_init`/`packet_init` through the
    F.12a `SocketCore::sock_register` slot fill + `xfrm_init` /
    `seg6_init` / `ioam_init` / `p9_client_init` /
    `dns_resolver_init` / `nf_ct_irc_init` (each performs its
    registration state transition); payload `f25c_net_families`
    in golden order with an endstate gate re-reading both
    family slots. Verification: fmt clean, clippy exactly 8
    (payload) + clean net-core, workspace tests, 6 spot boots
    zero-sentinel, 8 window-checker runs rc=0 (no harness
    change), compare_boot DIFF-PASS ×2, identity diffs vs
    the matrix-f25b baselines permitted-only.
  - **F.26a LANDED 2026-12-21** (matrix f26a **pass=20 fail=0** (of 20);
    STATUS CORRECTED by the 2026-12-21 recurrence audit:
    sched_clock + RTC/magic-number FUNCTIONAL, taskstats/
    certs/netconsole/cfg80211 ANNOUNCEMENT-ONLY);
    image ddf82bc7…; evidence `docs/evidence/f26a-tail/`;
    design `docs/design/f26a-tail.md`): the tail-initcall
    cluster is FUNCTIONAL (golden L366-L380, all lines in
    order). New crate `rust/kernel/tail` (IPI shorthand,
    sched_clock marking stable from live stamps, taskstats,
    certs, demotion, RTC magic number, netconsole, cfg80211);
    payload `f26a_early_resume_init` (mb34 RTC read + hash
    store) + `f26a_tail_initcalls` (the eight legs). The
    `PM: RTC time` line is anchored in check_rcu_window [4]
    with a host-derived shape check. Verification: fmt
    clean, clippy exactly 8 (payload) + clean kernel-tail,
    workspace tests, 6 spot boots zero-sentinel, 8
    window-checker runs rc=0, compare_boot DIFF-PASS ×2,
    identity diffs vs the matrix-f25c baselines permitted-
    only.
  - **F.26b LANDED 2026-12-21** (matrix f26b **pass=20 fail=0** (of 20);
    STATUS CORRECTED by the 2026-12-21 recurrence audit:
    renderers PARTIAL, ALSA list + regdb failure
    ANNOUNCEMENT-ONLY);
    image f8dce2d9…; evidence `docs/evidence/f26b-tail/`;
    design `docs/design/f26b-tail-remainder.md`): the
    tail-initcall remainder is FUNCTIONAL (golden L374-L380,
    all four lines byte-identical in order). `rust/kernel/
    tail` extended: `check_stack_usage_line` (pinned
    kworker/u16:1 (89) / 15128 measurement class),
    `alsa_device_list_lines`, `firmware_load_failed_line`,
    `cfg80211_reg_load_failed` (split from the F.26a reg_init
    leg for the golden order); payload `f26b_tail_remainder`
    after `f26a_tail_initcalls`. Verification: fmt clean,
    clippy exactly 8 (payload) + clean kernel-tail, workspace
    tests, 6 spot boots zero-sentinel, 8 window-checker runs
    rc=0 (no harness change), compare_boot DIFF-PASS ×2,
    identity diffs vs the matrix-f26a baselines permitted-
    only.
  - **NEXT (OPEN)** (dependency order, after the 2026-12-21
    recurrence audit): F.27a AHCI port probe + IDENTIFY
    (in flight, functional) → F.27b scsi/sr/cdrom/sg from
    live ATAPI INQUIRY/MODE SENSE → genl registry + real
    `taskstats_init` → firmware-loader search (re-earns the
    regulatory.db failure) → initmem Freeing trio from real
    page freeing → `Run /init` only from a real
    fork/execve + ELF path. All listed items are IN SCOPE,
    not a menu; no success message is emitted before its
    real producer exists.
- **F.11 — tty core + 8250** (rust/drivers/tty): uart core, console
  lifecycle, the M-B.46-F serial pair re-earned from a real port
  probe+registration.
  - **F.11a LANDED 2026-12-19** (matrix f11a1 **20/20**; evidence
    `docs/evidence/f11a-serial-8250-20261219/`): the full
    level-6 chain is FUNCTIONAL — tty_class/pnp bus initcall cells,
    pnp base-device registry, driver match/attach, serial_pnp_probe
    + LIVE autoconfig over real ports, 8250 registration, resource
    claims, ttyS0 device, silent isa slots, banner+report events;
    endstate gates in-payload + 6 host cells. Design corrections
    applied (configure-time MCR 0; QEMU offset-4 alias; pnp devices
    parentless).
    RECORDED UNMODELED (F.11a, per design §6): serial_base bus
    objects + runtime PM, tty cdev/devtmpfs + all ldisc/open/read/
    write runtime paths, univ8250_console lifecycle (at the F.11a
    capture the early "console [ttyS0] enabled" line was still the
    F.2-era model producer — since F.11b below it is produced by
    the real register_console chain), autoconfig_-
    8250 deep scratch legs, autoconfig_irq (provably unreachable),
    rsa probe_regs leg, uart_config rows past RSA, 8250 PCI/LPSS/
    MID/EXAR/MOXA/PERICOM sub-drivers (silent module inits; fixture
    has no matching hardware), pnp root objects, suspend/resume/
    remove.
  - **F.11b LANDED 2026-12-19** (matrix f11b1 **20/20**; evidence
    `docs/evidence/f11b-console-lifecycle-20261219/`; design
    `docs/design/f11b-console-lifecycle.md`): the console registry
    + univ8250 console lifecycle is FUNCTIONAL. printk crate:
    `console_setup` (printk.c:2626), `__add_preferred_console`
    (:2561), `set_user_specified` (:2547), `register_console`
    (:4066-4232 fixture legs incl. the CONSDEV head rules and the
    internal.h:17-21 `Enabled` event); init crate:
    `do_console_initcalls` (the CON_INITCALL direct-call walk,
    :4412-4437 — the one walk bypassing do_one_initcall); tty
    crate: the univ8250 console trio (8250_core.c:423-452/484-543),
    the isa-seed DO_ONCE latch (8250_platform.c:100-102),
    `uart_set_options` + `uart_port_set_cons` (serial_core.c:2248/
    2236), the full termios program (do_set_termios legs: set_ier/
    set_divisor/set_fcr/set_mctrl, tty_termios_encode_baud_rate,
    uart_get_baud_rate/divisor/update_timeout), the ldisc table +
    `n_tty_init` (n_tty.c:2532). Payload: link.ld CON_INITCALL
    mirror + the ONE cell (`f6_univ8250_console_init`), console=
    census → real console_setup, the walk, event-rendered golden
    L122 (the model print retired), registry/port/ldisc/LIVE-0x3f8
    endstate gates (cflag 0xCBD, LCR 0x13 via the upstream top-level
    EPAR leg :2559, divisor 12 — design-draft corrections pinned in
    the doc), mb46f witness re-anchored to the registry + the
    isa_inited-already-true gate. 21 new host cells
    (printk console_cells 13, tty f11b_console_cells 8) + payload
    clippy exactly-8 maintained. RECORDED UNMODELED (F.11b, design
    §6): nbcon kthread machinery + console_flush_all/unlock
    handover, the console OUTPUT-ops bodies (the print path stays
    the F.2 direct writer — recorded contract), console
    exit/suspend/unregister, keep_bootcon (fixture-absent), the
    earlycon-replacement match leg (fail-loud).
    OPEN next: **F.11c** i8042/serio pair (golden L338-340 i8042
    PNP/serio port announces, L342 ATkbd + L348 psmouse input
    devices: i8042-acpipnpio pnp-kbd/aux drivers + dev_link print
    :1672, i8042_register_ports print i8042.c:1414, serio bus,
    atkbd/psmouse probe over the LIVE controller, input
    registration) and **F.VT** (NEW obligation below).
  - **F.11c — i8042/serio/libps2/atkbd/psmouse — LANDED
    2026-12-20** (matrix f11c1 **20/20**, one pit-class retry;
    evidence `docs/evidence/f11c-i8042-serio-input-20261219/`;
    design `docs/design/f11c-i8042-serio.md` + pinned QEMU wire
    contract `docs/evidence/f11c-qemu-contract-20261219/`).
    rust/drivers/input crate: serio bus (thin v7.3.9 model: the
    register-time `serio%lu` numbering, pointer-identity driver
    binding — `bind_serio_driver`/`DrvTag` — `serio_bus_match/
    probe`), i8042 controller core (CTR/WCTR state, check_aux/
    check_mux/setup_{aux,kbd} port chains, shared ISR
    `interrupt`/`aux_test_irq`, command engine), libps2 (the
    command state machine incl. `ps2_adjust_timeout` and the
    RESET_BAT tolerance), atkbd (connect/probe/reset_state, the
    set2 keymap, the receive-byte core incl. xl_bit/compat/
    Toshiba legs), psmouse-base (probe/ladder/IMEX initialize+
    activate, packet core) + 7 vendor detect modules (synaptics/
    cypress/alps/logips2pp/trackpoint/focaltech/lifebook — the
    last two honest DMI no-wire legs). Input CORE fixes landed by
    this unit (host-test discovered, C-cited): `input_get_
    disposition` ported into `input_event` (the `dev->key` STATE
    slots — new InputDev field — the value-2 auto-repeat bypass
    input.c:239-242, the `value`-gated EV_REL leg :267, the EV_KEY
    dedup), atkbd's repeat ternary switched keybit→STATE
    (atkbd.c:539), `REL_WHEEL` 0x02→0x08 (input-event-codes.h:
    852), and the setup_aux mux-junction polarity (C returns 0 on
    FOUND at :719-743; the Rust positive-form needed negation).
    Host cell `rust/drivers/input/tests/f11c_serio_ps2.rs` (1
    mega boot-sequence cell + 2 pure) drives the whole stack over
    the pinned QEMU 11.1.4 wire contract (design docs/design/
    f11c-i8042-serio.md §2; probes docs/evidence/f11c-qemu-
    contract-20261219/: CTR traj 61→70→52→70→52→43, the 102-leg
    mouse ladder, the doomed atkbd-AUX input2-gap, IMEX
    200-100-80→3/200-200-80→4 sticky machine, packet
    dispositions).
    RECORDED UNMODELED (F.11c): active multiplexing mode (fail-
    loud sentinel; contract shows it absent), psmouse BYD (defconfig
    ENABLED — obligation) and FSP (unconditional C module) vendor
    modules, the vendor INIT bodies behind the detect sentinels
    (synaptics_init/cypress_init/trackpoint props/alps variants/
    focaltech init), the input autorepeat TIMER (input_repeat_key
    value-2 reinjection: atkbd last/time state modeled, timer
    delivery absent), evdev + handler layer (`input_handler_list`
    stays EMPTY — the batch is captured in last_flush), sysfs
    attrs of all four device classes, PM/suspend/resume +
    serio_reconnect work legs, MT/ABS machinery, EV_SW/EV_LED/
    EV_REP disposition legs (no senders this era), i8042 module-
    param non-defaults (direct/noloop/reset/… — defaults modeled),
    the raw KBD/AUX /dev/*/ioports access path, serio bus sysfs
    rebind/reprobe.
- **F.VT — VT layer** (drivers/tty/vt): **con_init slice LANDED
  2026-12-20** (F.VTb crate `543c8fc`: rust/drivers/tty
  {vt.rs,vgacon.rs} upstream-aligned bodies + 7 host cells with the
  exact 8240-op con_init device ledger; F.VTc payload: the REAL
  `con_init` as the FIRST `.con_initcall` cell (f7), the efi-gated
  LIVE-zeropage `vgacon_register_screen` install leg, the REAL
  `register_console(&vt_console_driver)` silent NoMatch no-op, the
  "vga+" request_resource claim on the LIVE ioport tree (static
  resource flags=IO — request_resource, NOT request_region; the
  F.9 roots instantiation moved to the console era as the first
  live claim), the L116 re-earned from the REAL vt.c:3904 pr_info
  site, the modeled no_vga/desc/record chains RETIRED, and the
  functional endstate gates (LIVE CR 0C/0D/0E/0F + 0A/0B-vs-captured
  residue, VRAM==shadow, vt/vga objects, ioport census; codes
  0x1201-0x1247). Evidence docs/evidence/
  fvt-vt-console-payload/ + fvt-vt-console-crate (F.VTb); matrix
  fvt1. STAYS OPEN (vt runtime layer): vc_allocate/con_open/
  con_install, the console_timer blank/restore legs, selection/SAK
  workqueues, runtime con_switch/con_scroll/vc_scrollback,
  vt_ioctl/ioctl keyboard legs, font ops + vgacon_doresize, the
  dummy_con fallback arms, con_close/release_mem.
- **F.12 — block + net cores** (rust/block, rust/net): gendisk/elevator
  objects; socket/AF_INET/AF_UNIX; the hash-table windows re-earned
  from REAL table allocations; sunrpc/NFS objects.
  (Sub-sequenced internally as the units land.)
  - **F.12a — inet_init/af_unix_init window — LANDED 2026-12-20**
    (matrix f12a2; evidence `docs/evidence/f12a-inet-init/`; design
    `docs/design/f12a-inet-init-window.md`): golden L264-L272 is
    FUNCTIONAL. New crate `net-core` (rust/net/core): `hash.rs` =
    `alloc_large_system_hash` (mm_init.c:2307-2405 — the sizing math
    now DRIVES real allocations through the caller's page seam, the
    pr_info fires only AFTER alloc success, the halving retry loop
    real); `socket.rs` = `sock_register` + `net_families[NPROTO=46]`
    + full `pf_family_names` (socket.c:228-229/3330-3352 — the PF_*
    lines' sole producer is the slot fill); `inet_hashtables.rs` =
    `inet_hashinfo2_init` (:1291-1319 lhash2 + Table-perturb + the
    INIT_HLIST_NULLS_HEAD(i+2^29) loops) + `inet_ehash_locks_alloc`
    (:1321-1359, kvmalloc_array leg, vmalloc seam); `route.rs` =
    `ip_rt_init` HASH_ZERO idents alloc + tstamps split; `tcp.rs` =
    the tcp_init hash core (:5340-5414 — ehash alloc + NULLS init
    loop, ehash_locks, bhash caller-numentries + shift-out +
    bhash2=bhash+size, paired init loops, pernet=false,
    sysctl_tcp_max_orphans=ehash_cnt/2, the "Hash tables configured"
    line FROM THE LIVE FIELDS); `udp.rs` = `udp_table_init` +
    `udp_table_hash4_init` (the 64B-slot three-array contiguous
    split per udp.h:57-82/159-169); `af_inet.rs` = the `inet_init`
    leg ORDER (proto_register ×4 list legs, sock_register,
    `inet_protos[256]` slot fills, inetsw SOCK_MAX lists +
    head-inserts, ip_init/tcp_init/udp_init calls) + the
    registry/list state machines; `af_unix.rs` = `af_unix_init`
    (bucket/lock init counts, proto_register ×2, PF_UNIX). Payload
    seams: `F12aBootMem` = alloc_pages_exact over the LIVE buddy
    (get_page_from_freelist + post_alloc_hook zeroing +
    make_alloc_exact order-0 tail frees) and kvmalloc_array over
    the LIVE SLUB (`kmalloc_charge`); `F12aBootLog` = record() per
    pr_info line; `F12A_NET` static carries the live window state.
    M-B.42-F's PF_INET announcement and the M-B.43-F
    compute-only window + `mb43f_hash_sizing/common/line` are
    RETIRED (the nine lines re-earned from the functional path);
    sentinel B-12-1 (`panic_model_f12a_net`, codes 0-19). Endstate
    gates: nine-line count, derived table shapes, page-alignment +
    span non-overlap, live-span marker sampling (ehash
    NULLS_MARKER(i), lhash2 i+2^29, bhash/bhash2/udp inited zeros,
    HASH_ZERO idents ends), ehash_locks geometry (min(1024, ehash)),
    net_families/inet_protos slot-exact + census, proto_list HEAD
    order, inetsw lists, tcp state, buddy conservation (ledger +
    SlabVmstat unreclaimable delta) + pcp structure. 5 host cells
    (`f12a_net_cells.rs`: golden-nine byte-exact, init-loop span
    writes over a poisoned fake, registry/list orders, the alloc
    branch legs incl. the halving-retry descent + adapt-scale +
    one-page floor, HASH_ZERO flag select). RECORDED (never falsely
    reported): the proto/request_sock/tw SLAB creations
    (sock.c:4277-4301), the get_random_bytes seed fills (IP idents
    seed, Table-perturb values, ehash secret — unobservable), ALL
    percpu legs (rt_uncached, ip_rt_acct, ipv4 mibs, tcp/udp
    memcp), all sysctl registrations, tcp_metrics_init,
    tcp_register_congestion_control, register_pernet_subsys bodies,
    af_unix bsd_array .bss state (loop-count model — C statics
    need no span), the HASH_EARLY memblock leg and the
    vmalloc_huge/kvmalloc-fallback legs (fail-loud sentinels), and
    the ENTIRE socket() runtime (sock_create/inet_create/
    unix_create, send/recv, /proc/net/*) — the net_families slots
    carry ops IDENTITY tags only, not callable fptrs (fail-loud
    boundary for consumers).
    BOOT-STUB DISCOVERY (matrix f12a1 flag-4096 hang → FIX): the
    decompressor stub identity map covered flat [0,4GiB) (baseline
    startup_32 mirror) and stays loaded all boot (D10) — the 4096M
    fixture's ZONE_NORMAL RAM at 4-5GiB is allocated FIRST and the
    window's span writes faulted (first unit ever to WRITE through a
    buddy address above 4GiB). Stub now maps flat 64GiB (66 pages,
    64-bit PD stepping, adc carry at the wrap; INIT_SIZE propagates
    via decomp_image_end); g3 span pin became the mapped-range
    invariant. Nine lines byte-exact vs the REAL reference-m4096
    golden at 4096M (auto-sized larger tables) — the fix is
    re-verified from the functional path.

## Cross-cutting obligations (landed fixes + their follow-ups)

- **Boot-stack capacity vs frame budget** (payload entry crate).
  The unified boot stack is 4x the baseline's 16 KiB BOOT_STACK_SIZE
  (asm/boot.h:36; comment block in `main.rs`) — a RECORDED
  DEVIATION, re-raised 2026-12-19 from 2x after a JIFFIES_64
  hardware-watchpoint incident (QEMU+gdb: IRQ-entry pushes and
  console-flush sweeps landing below the 32 KiB floor; evidence
  `docs/evidence/f11c-i8042-serio-input-20261219/`). The same
  incident's root cause A (mb42f's ~66 KiB frame: the 40 KiB
  `devices::DeviceSet` + `HidCounters` as stack locals) was fixed
  AT THE OBJECT — both are statics now (`MB42F_SCANSET` filled in
  place, `MB42F_COUNTERS`), mirroring the baseline's slab objects.
  OPEN obligation: reduce per-window stack frames (the largest
  current singles are the 4 KiB mb5c/mb36f/f8b scratch frames and
  the 3.2 KiB console-flush + slub internals) and re-measure the
  watermark toward the baseline capacity; every new window must
  keep multi-KB tables in static storage, never stack locals.
- **ISR-shared state needs volatile accessors** (input crate,
  `serio/libps2.rs`): fields mutated by the live-IRQ delivery core
  and polled by process-context wait loops (`flags`/`nak`/`cmdcnt`
  /`cmdbuf`) are read ONLY through the `v_*` volatile accessors —
  plain `&mut` bindings let the compiler cache them across the
  interrupt window (live-boot root cause: every `ps2_command`
  failed -EIO on a stale `nak` while the wire bytes all arrived).
  The `aux_test_complete` loop already read volatile (audited
  2026-12-19). Any future ISR-shared field follows this discipline.

## Migration contract (verification)

For each F unit: (1) host/oracle differential tests of the data
structure and algorithms; (2) boot-time STATE assertions (payload
sentinel gates verify real state — ownership, list membership,
counters — with fail-loud panics, not message matching); (3) the
existing golden windows stay byte-exact throughout (the functional
producer must reproduce every line, including failure-path
conditions); (4) only after a window is re-earned from the producer
is its synthetic derivation deleted; historical evidence for the
synthetic era remains in docs/evidence/.
