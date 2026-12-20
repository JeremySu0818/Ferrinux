# F.20 — SWIOTLB / PCI-DMA era (design)

Status: DESIGN FINAL (2026-12-20). Deep source-analysis archive:
`docs/design/f20-swiotlb-notes.md` (all pins + golden census). Unit
id (maps): `f20-swiotlb-pci-dma`.

## Scope: ONE unit, two payload eras (one image, one matrix)

- **Era A `f20a_arch_mm_preinit`** — `pci_iommu_alloc()` (called
  via the 7.3.9 `arch_mm_preinit` weak hook, init_64.c:1338-1341,
  invoked at mm/mm_init.c:2643 INSIDE `mm_core_init`, BEFORE
  `init_zero_page_pfn` + `build_all_zonelists`): detect legs +
  the REAL 64MB memblock pool allocation + data-structure init;
  produces golden m4096 **L103** `software IO TLB: area num 4.`
  (and NOTHING on ≤4GiB-max_possible_pfn memory models — the
  gate returns before the print; defconfig/m2048 golden census:
  zero swiotlb lines, witness-verified).
- **Era B `f20b_pci_iommu_init`** — `rootfs_initcall`
  (pci-dma.c:165-184; lds level between fs(5) and devices(6)):
  `x86_init.iommu.iommu_init` (noop — assert) then the
  `x86_swiotlb_enable` branch printing golden **L290-L291**:
  `PCI-DMA: Using software bounce buffering for IO (SWIOTLB)` +
  `software IO TLB: mapped [mem %pa-%pa] (%luMB)` — from LIVE
  pool state. Payload insertion: right after
  `mb44f_rpc_pci_run` (PCI: CLS), before
  `mb45f_initramfs_keyring_workingset` (Unpacking initramfs —
  same rootfs level, later by link order).

Era A insertion: between `mb14_vfs_caches_early` (Inode-cache,
start_kernel:1059) and `mb10_zonelist_cluster` (Fallback order,
build_all_zonelists) in the main chain (~main.rs:27407).

## State inputs (all LIVE)

- `max_possible_pfn = max_pfn` (setup.c:1053; the era variable
  already threads the main chain (mb9)); gate
  `!no_iommu && max_possible_pfn > MAX_DMA32_PFN(0x100000)` —
  TRUE only for the q35 4GiB spill (m4096 ⇒ ~0x137…> 0x100000;
  2048/512/256 ⇒ below) ⇒ memory-conditional golden trio, no
  memory-size special case anywhere in the model.
- `num_possible_cpus()` = F16d3State.cpu_possible.count_ones() =
  4 (topology_init_possible_cpus era) → `swiotlb_adjust_nareas(4)
  (pow2 → no roundup) → default_nareas=4` + the `area num 4.`
  print; `round_up_default_nslabs()` (:131-143): default_nslabs
  32768 ≥ 128·4 ∧ pow2 ⇒ false ⇒ NO roundup print (golden ✓).
- `no_iommu`/`x86_swiotlb_enable`: `iommu=` early_param
  (pci-dma.c:104-163) over the REAL cmdline (token walker:
  off/force/noforce/biomerge/panic/nopanic/merge/nomerge/
  forcesac→pr_warn/allowdac→pr_warn/nodac→pr_warn/usedac/soft/
  pt/nopt; fixture: no token ⇒ defaults; pr_warn arms reachable
  only with tokens present — model them faithfully, never fire
  silently). `swiotlb=` early_param (swiotlb.c:252-289):
  default_nslabs=ALIGN(digits,128), `,Nareas`, force/noforce
  legs; absent ⇒ default_nslabs = CONFIG_SWIOTLB_DEFAULT_SIZE_MB
  (64, reference .config :5120) << 20 >> 11 = 32768 (config-
  compile mirror, f18b precedent).
- IOMMU detectors (ALL SILENT here — pins in notes §4): gart =
  inline no-op (CONFIG_GART_IOMMU unset); amd_iommu_detect
  legs: no_iommu(0) → sme_check (cc false ⇒ true) →
  `iommu_go_to_state(IOMMU_IVRS_DETECTED)` — derive IVRS
  ABSENCE from the LIVE F15_LIST table list (same census
  pattern as f15b's extra-table assertion) — fail-loud if an
  IVRS table ever APPEARS (`f20 amd-iommu-detect-era`); intel:
  DMAR absent in F15_LIST likewise (`f20 intel-iommu-detect-
  era` sentinel on presence); xen_pv_domain: F16D2_X86_HYPER
  NATIVE assert.
- cc_platform_has: both attrs const-false (fixture, golden-
  witness: no cc lines; documented pending the cc era).
- `current_limit` for the allocation search =
  `get_max_mapped()` = max_pfn << 12 (setup.c:1158, modeled
  since M-B.18); `memblock_alloc_low` =
  `alloc_range(mem, rsv, bytes, PAGE_SIZE, 0, min(0xFFFF_FFFF
  (memblock.h:399), current_limit))` via the crate's
  top-down `memblock_alloc_range_nid` mirror.

## The real operations (functional core)

swiotlb_init_remap (swiotlb.c:472-535), flags=0:
1. gate `!addressing_limit && !force_bounce ⇒ return` (silent —
   this is what makes 2048/512/256 boots emit NOTHING, matching
   their goldens); `swiotlb_force_disable ⇒ return`.
2. nareas=limit_nareas(4, 32768)=4; alloc loop:
   `tlb = alloc_low(PAGE_ALIGN(32768<<11)=0x4000000, PAGE_SIZE)`;
   on fail: `nslabs ≤ IO_TLB_MIN_SLABS(512) ⇒ return` else
   `nslabs = ALIGN(nslabs>>1, 128)` + the
   `SWIOTLB bounce buffer size adjusted %lu -> %lu slabs`
   print (halving loop implemented; success on first pass here).
3. `mem->slots = alloc_range(PAGE_ALIGN(24·nslabs)=0x30000,
   PAGE_SIZE, current_limit)`; `mem->areas = alloc_range(16·
   nareas=64, SMP_CACHE_BYTES 64, current_limit)` (io_tlb_area
   = used(8)+index(4)+lock(4)=16, io_tlb_slot = orig_addr 8 +
   alloc_size 8 + list 2 + pad_slots 2 ⇒ 24, mm.h:111
   INVALID_PHYS_ADDR=~0); each failure: faithful pr_warn +
   return (pool left unset — the L291 leg then prints the
   `No low mem` pr_warn exactly like C).
4. `swiotlb_init_io_tlb_pool` (:385-412) REAL writes over the
   identity map: nslabs/start/end/late_alloc=false/nareas=4/
   area_nslabs=8192; areas[i].{used=0,index=0,lock=0};
   SLOT FREE-LIST INIT for i in 0..32768:
   `list = min(128 - i%128, nslabs - i)` (u16),
   `orig_addr = ~0`, `alloc_size = 0`, `pad_slots = 0`;
   `memset(vaddr, 0, 0x4000000)` — 64 MiB of REAL zeroing
   (C does the same).
5. `add_mem_pool` (non-dynamic, :427-429): io_tlb_default_mem.
   nslabs = pool.nslabs. SWIOTLB_VERBOSE(1<<0) unset ⇒ NO
   early print (L291 is Era B's job — matches golden 0.084 vs
   0.906 separation).
6. Endstate gate (in-payload, silent success): pool state +
   slot samples read back FROM LIVE MEMORY (slot0.list=128,
   slot127.list=1, slot32767.list=1, orig_addr=~0, areas
   zeroed, vaddr first/last byte 0, end-start=0x4000000,
   PAGE_SIZE alignment, end ≤ current_limit ∧ ≤ 0xFFFFFFFF,
   memblock reservations present) — else
   `panic_model_f20(b"endstate", n)`.

Era B: `iommu_init_noop` (x86_init.c:108) — x86_init.iommu
.ioroute model state asserted noop (an IOMMU having claimed it ⇒
sentinel `f20 iommu-init-era`); enable branch prints the two
lines from live pool state (start/end via the e820-style
0x+16-hex emitter, `(64MB)` = (nslabs<<11)>>20); else branch =
`swiotlb_exit` legs faithfully short (:655-663
force_bounce-return / !nslabs-return — the fixture's silent
path; the real free legs are reachable only when a pool exists
while disabled ⇒ sentinel-honest `f20 swiotlb-exit-era` there).

## Value contract for the `mapped [mem …]` line

The addresses come from OUR memblock top-down placement
(consumption history differs from the golden's) —
PERMITTED-DRIFT class (like Memory:/TSC lines): invariants
asserted in-payload (64MB size, alignment, alloc_low bound,
containment in e820 RAM — the last via the reservation
succeeding inside the memory list); size token `(64MB)` IS
byte-exact vs golden. The `area num 4.` line is byte-exact.
No checker spans L103/L290-L291 (anchor census in notes); if
any checker run disagrees, an anchor is ADDED (never weakened).

## Honest absences (registered)

- amd/intel IOMMU init eras (sentinels on table presence).
- Xen swiotlb (xen_pv asserted NATIVE), SWIOTLB_ANY/REMAP legs,
  late (slab) init, dynamic pools (CONFIG_SWIOTLB_DYNAMIC
  unset), cc_shared/set_memory_decrypted (cc const-false),
  the DMA-API runtime (map/unmap paths — consumers hit the
  fail-loud boundary), debugfs/hiwater legs.
- `swiotlb=track_hiwater` parse leg (CONFIG_DEBUG_FS: check —
  if enabled in reference config, token leg = sentinel).

## Verification

fmt; clippy exactly 8 baseline sites; workspace tests; boot
census: m4096 reg/flag gain EXACTLY the trio (lines 301→304
normalized… L103+L290+L291 = 3 lines) with zero sentinels;
2048/512/256 boots BYTE-IDENTICAL to f19 baselines (the
conditionality proof); compare_boot DIFF-PASS; 8 checkers
(4096 gains L103 near the window start — anchor if needed);
matrix f20a pass=20 fail=0.
