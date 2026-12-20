# F.20 — SWIOTLB / PCI-DMA era (DRAFT analysis notes — NOT yet a complete design)

Status: SOURCE ANALYSIS ONLY (2026-12-20, pre-unit; written while the
F.18b matrix ran). Golden lines (m4096): L103 `software IO TLB:
area num 4.`, L290 `PCI-DMA: Using software bounce buffering for IO
(SWIOTLB)`, L291 `software IO TLB: mapped
[mem 0x000000007bfcf000-0x000000007ffcf000] (64MB)`. The 2048/512/
256 goldens contain NO swiotlb lines (memory-conditional — see
§2). Unit will be split: F.20a = paging_init-era (detect + pool
alloc + area num), F.20b = rootfs_initcall print pair (or one
unit if the chain lands coherently in one).

## 1. Producers (pinned 7.3.9)

- arch/x86/kernel/pci-dma.c: `pci_iommu_alloc()` — called from
  arch/x86/mm/init_64.c:1340 (INSIDE paging_init — position in
  our model: after the Memory: e820/memblock accounting, at the
  paging_init point of the mb-era chain): `xen_pv_domain()`? no ⇒
  `pci_swiotlb_detect(); gart_iommu_hole_init();
  amd_iommu_detect(); detect_intel_iommu();
  swiotlb_init(x86_swiotlb_enable, x86_swiotlb_flags);`
- `pci_swiotlb_detect` (:39-61): `!no_iommu && max_possible_pfn >
  MAX_DMA32_PFN ⇒ x86_swiotlb_enable` + cc_platform legs (both
  false). `iommu=` early_param (:104-163) parses off/soft/...
  over the REAL cmdline.
- kernel/dma/swiotlb.c (pr_fmt `software IO TLB: ` :21):
  - `setup_io_tlb_npages` early_param "swiotlb" (:252-289):
    default_nslabs default = IO_TLB_DEFAULT_SIZE>>IO_TLB_SHIFT;
    CONFIG_SWIOTLB_DEFAULT_SIZE_MB=64 in the reference .config
    (:5120) ⇒ 64MB ⇒ default_nslabs = 32768.
  - `swiotlb_init_remap` (:472-535): gate `!addressing_limit &&
    !swiotlb_force_bounce ⇒ return` (addressing_limit=
    x86_swiotlb_enable); `swiotlb_adjust_nareas
    (num_possible_cpus())` PRINTS `area num %d.` (:161) — the L103
    line; golden value 4 = possible-CPUs at paging_init (cross-check
    vs F.16d-3 num_possible state); `limit_nareas` (:177-182);
    halving loop (:502-507, IO_TLB_MIN_SLABS = 512 :64).
  - `swiotlb_memblock_alloc` (:436-457): flags=0 ⇒ `memblock_alloc_low(PAGE_ALIGN(64MB), PAGE_SIZE)` — REAL memblock allocation (our mm/memblock model: does memblock_alloc_low exist? mirror needed — allocation below MAX_ADDR 32-bit limit; the golden's range 0x7bfcf000-0x7ffcf000 sits in the q35 LOW region below 4G — top-down placement ⇒ derives from OUR memblock state).
  - `mem->slots = memblock_alloc(PAGE_ALIGN(24*nslabs)=196608, PAGE_SIZE)`; `mem->areas = memblock_alloc(nareas*sizeof(io_tlb_area), SMP_CACHE_BYTES)`; `struct io_tlb_slot` = orig_addr 8 + alloc_size 8 + list 2 + pad_slots 2 ⇒ sizeof 24 (swiotlb.c:75-82).
  - `swiotlb_init_io_tlb_pool` (:385-412): nslabs/start/end/
    late_alloc/nareas/area_nslabs fields; areas loop (lock init,
    index=0, used=0); SLOTS FREE-LIST INIT
    `slots[i].list = min(IO_TLB_SEGSIZE - i%128, nslabs - i)` +
    orig_addr=INVALID_PHYS_ADDR (~0ULL) + alloc_size=0 +
    pad_slots=0; memset(vaddr, 0, bytes) — ALL real state,
    endstate-gate sampleable (slot0 list=128, slot127 list=1,
    slot32767 list=1, orig_addr sentinel).
  - `if (flags & SWIOTLB_VERBOSE) swiotlb_print_info()` — NOT
    taken (flags=0): no early print (matches golden: only the
    area-num line appears early).
- `pci_iommu_init` rootfs_initcall (pci-dma.c:165-184):
  `x86_init.iommu.iommu_init()` = `iommu_init_noop`
  (x86_init.c:108 — silent); `x86_swiotlb_enable ⇒ pr_info
  "PCI-DMA: Using software bounce buffering for IO (SWIOTLB)"` +
  `swiotlb_print_info()` (→ `mapped [mem %pa-%pa] (%luMB)`, size
  = (nslabs<<11)>>20 = 64, deterministic) `else swiotlb_exit()`
  (silent when nothing allocated).

## 2. Memory-conditionality (matrix shape!)

- MAX_DMA32_PFN = 4GiB/PAGE = 0x100000; condition STRICT `>`.
  q35: ≤4GiB guests fit entirely below 4G EXCEPT 4096MB whose
  RAM spills ABOVE 4G via the MMIO-hole split ⇒ max_possible_pfn
  > 0x100000 ONLY at m4096. Golden census matches EXACTLY:
  m4096 has all three lines; defconfig(2048) has NONE. Matrix:
  4096 boots gain 3 lines, 256/512/2048 boots unchanged (the
  swiotlb_init gate returns silently; pci_iommu_init takes the
  swiotlb_exit() no-op branch — honest silent).
- `area num 4.`: num_possible_cpus() at paging_init = 4 (fixture
  smp=4; possible mask already populated by ACPI mptable era —
  MUST source from our F.16d-3/SMP-capable num_possible state,
  value proven 4 by the golden).

## 3. Value-comparison contract (the [mem ...] line)

Start/end are memblock-placement-derived (top-down allocation
order of the WHOLE prior boot). Byte-exact match against the
golden requires our memblock consumption history to match C's —
NOT claimed. CONTRACT: derive the printed range from OUR live
memblock allocation (honest live value), differential-assert the
INVARIANTS: 64MB size (byte-exact "(64MB)"), end-start = 64MB,
end ≤ 4GiB (alloc_low), PAGE_SIZE alignment, containment in an
e820 RAM range, and the slots/areas pointers ordered
consistently. Classified as a permitted-drift value line (like
TSC/Memory: lines) pending full allocation-order parity; record
in maps + inventory explicitly.

## 4. Unmodeled legs — RESOLVED by config + source + golden census

- `CONFIG_GART_IOMMU is not set` (reference .config) ⇒
  gart_iommu_hole_init is the asm/gart.h inline no-op — ZERO legs.
- `amd_iommu_detect` (drivers/iommu/amd/init.c:3749-3770):
  no_iommu=0, iommu_detected=0, sme_check passes/fails silent,
  `iommu_go_to_state(IOMMU_IVRS_DETECTED)` fails (no IVRS ACPI
  table) ⇒ `disable_snp:` leg, cc_platform HOST_SEV_SNP false ⇒
  SILENT.
- `detect_intel_iommu` (drivers/iommu/intel/dmar.c:980-1020):
  `dmar_table_detect()` fails (no DMAR table) ⇒ `goto out` —
  SILENT (the DMAR_REMAP_OPT_OUT prints are fw-table-gated).
- Golden census: `grep -cE "AMD-Vi|IVRS|DMAR|GART"` over the
  m4096 golden = **0** — the silence is witness-verified.
- xen_pv_domain false (F.16d-2 hyper state NATIVE); cc_platform
  both attrs false (no cc era; derive honestly from const-false
  + a fail-loud if a cc fixture ever appears).
- `swiotlb=` / `iommu=` early_params parsed over the REAL
  cmdline (tokens absent on the fixture boot — the echoed
  cmdline proves it).

## 5. Golden placement (FIXED — initcall-level order)

- vmlinux.lds.h:951-962 INIT_CALLS: levels 0..5, **rootfs**, 6, 7
  — rootfs_initcall sits between fs(5) and devices(6) in 7.3.9.
  That is why golden L290-291 (pci_iommu_init, rootfs) come
  AFTER the PCI enumeration tail (pci_bus 0000:00 resource
  lines + `PCI: CLS 0 bytes, default 64`, subsys/arch L283-289,
  ALREADY modeled) and BEFORE the device-level probes (loop
  L313, ahci L315+) and rootfs-level populate_rootfs
  (`Unpacking initramfs...` L292 — same rootfs level, later by
  link order — ALREADY modeled).
- Payload call-site for the F.20b print pair: between the
  `PCI: CLS` producer and the `Unpacking initramfs...` producer.
- F.20a (pci_iommu_alloc + `area num 4.`): paging_init
  (init_64.c:1340) — the golden L103 slot, i.e. between the
  current producers of golden L102 and L104 (rcu-window anchor
  region; pin exactly at implementation, the window checkers
  arbitrate).

## 6. Verification plan (draft)

- Matrix: the 4096 boots gain the three lines (window checks +
  anchors for L103 in check_meminfo/zonemap region and L290 in
  its checker window — assess WHICH checkers span them; defconfig
  boots must stay byte-identical); 2048/512/256 unchanged proves
  the gate.
- Endstate gates in-payload: pool nslabs=32768, areas[0..n-1]
  init, slot free-list sample points, memblock allocations
  visible in the memblock list (region reserved — the golden's
  Memory: line excludes it? value-drift; document).
- Sentinel policy: any swiotlb= force/noforce param leg, the
  halving loop, SWIOTLB_ANY/remap (Xen) legs — fail-loud.
