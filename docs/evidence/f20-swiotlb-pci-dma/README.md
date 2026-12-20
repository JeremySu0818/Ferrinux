# F.20 — SWIOTLB / PCI-DMA era (evidence)

Unit id `f20-swiotlb-pci-dma` (maps/upstream-map.toml unit 77).
Design: `docs/design/f20-swiotlb.md` (FINAL) + analysis archive
`docs/design/f20-swiotlb-notes.md`.

## What landed (one unit, two payload eras)

- **Era A `f20a_arch_mm_preinit`** — the 7.3.9 `arch_mm_preinit`
  weak-hook slot (`arch/x86/mm/init_64.c:1338-1341` ->
  `pci_iommu_alloc`, invoked at `mm/mm_init.c:2643` inside
  `mm_core_init`, before `build_all_zonelists`): the faithful
  `iommu=` (`pci-dma.c:109-168`) and `swiotlb=`
  (`kernel/dma/swiotlb.c:252-295`) early_param walkers over the
  REAL zero-page command line; the memory-CONDITIONAL
  `pci_swiotlb_detect` gate (`!no_iommu && max_pfn(==
  max_possible_pfn, setup.c:1053) > MAX_DMA32_PFN`); the gart
  CONFIG-off no-op, the AMD/Intel detection legs with IVRS/DMAR
  presence sentinels over the LIVE F.15a table census, and the
  xen-pv NATIVE assert; then `swiotlb_init_remap`
  (`swiotlb.c:472-544`) performing the REAL operations — the
  64 MiB pool via the crate's top-down ARCH_LOW-bounded memblock
  search (with C's per-attempt pr_warn + halving loop), the
  `slots` (24B x 32768 = 0xC0000) and `areas` (4 x 16B) ANYWHERE
  allocations, `swiotlb_init_io_tlb_pool` (:387-414) executed
  against LIVE memory (free-list `min(128-i&127, nslabs-i)` u16,
  `INVALID_PHYS_ADDR` orig_addr, zeroed alloc_size/pad_slots,
  area used/index/lock zeroed, 0x4000000 memset), `add_mem_pool`
  (:424-429), and the `area num 4.` print produced by
  `swiotlb_adjust_nareas(num_possible_cpus())` from the LIVE F16D3
  `cpu_possible` mask (golden m4096 **L103**, byte-exact).
  SWIOTLB_VERBOSE (x86 passes flags=0) => no early print (the
  golden's mapped line is Era B — 0.084/0.906 timestamp witness).
- **Era B `f20b_pci_iommu_init`** — `pci_iommu_init`
  (`pci-dma.c:170-187`, `rootfs_initcall`, lds level between
  fs(5) and devices(6)): payload call site between
  `mb44f_rpc_pci_run` (`PCI: CLS`) and
  `mb45f_initramfs_keyring_workingset` (`Unpacking initramfs...`),
  exactly the golden L290-L291 slot. The enable branch prints the
  pair from LIVE pool state (golden **L290-L291**: `PCI-DMA: Using
  software bounce buffering for IO (SWIOTLB)` + `software IO TLB:
  mapped [mem %pa-%pa] (64MB)` — `%pa` = the hash018llx
  minimum-16-hex idiom; `(64MB)` byte-exact; the address pair is
  the PERMITTED-DRIFT placement class — our memblock top-down
  placement (0x77c00000-0x7bc00000) vs the golden's
  0x7bfcf000-0x7ffcf000 — with end==start+64MiB and the
  alignment/containment/reservation invariants asserted in the
  in-payload endstate gate). The disable branch mirrors
  `swiotlb_exit`'s silent legs (:662-666); the real teardown
  belongs to the IOMMU-detected era (fail-loud).
- **Fail-loud sentinels** (`panic_model_f20`): xen-pv swiotlb
  era; AMD IVRS presence; Intel DMAR presence; `iommu=pt/nopt`
  default-domain legs; `swiotlb=track_hiwater` (CONFIG_DEBUG_FS=y
  in the reference config — arms unimplemented debugfs
  accounting); bare `swiotlb` token (C dereferences the
  unguarded NULL); `num_possible==0` era-order guard; the
  pool-but-disabled teardown; and the endstate-gate arms.
- **In-payload functional endstate gate** (silent on success):
  reads the LIVE slot free-list heads (slot0 list==128,
  slot127==1, slot[nslabs-1]==1, orig_addr/alloc_size/pad_slots),
  the LIVE area headers, the LIVE pool memset first/last byte,
  the pool span/alignment/ARCH_LOW+current_limit bounds, the
  THREE memblock reservations on the live reserved list, the
  force_bounce gate-leg state, and the token-absence/config-
  mirror defaults re-derived INDEPENDENTLY of the walkers
  (`iommu_merge==no_iommu==force_iommu==panic_on_overflow==0`,
  `x86_swiotlb_enable == (max_pfn > MAX_DMA32_PFN)`,
  `default_nslabs==32768` = the CONFIG_SWIOTLB_DEFAULT_SIZE_MB=64
  config mirror).

## Verification (image sha256 3ae10cba08dbdbb6b7a5bc2907ac49864e58c5acdfecfd5405bbbf9b45533c88, dist/f20)

- `f20-flag4096.log` / `f20-reg4096.log`: zero
  `FERRINUX-PANIC-MODEL` lines, `FERRINUX-MB5A: done` reached-
  model, the trio present; raw line count 308 = the F.19
  baseline's 305 + EXACTLY the three F.20 lines.
- Identity diffs (timestamp-normalized) vs the F.19 matrix
  baselines: `f20-reg4096-identity.diff` (+ trio, permitted
  drift: build stamp, TSC freq + derived
  max_cycles/max_idle_ns/lpj/BogoMIPS, `Memory:` live line
  kernel-code 807K->822K / rodata 56K->58K + the era's own
  reserved delta 75388K->141712K = 64MiB pool + 768KiB slots +
  areas/merge placement effects — all live-state lines);
  `f20-reg2048-identity.diff` / `f20-reg512-identity.diff` /
  `f20-reg256-identity.diff`: NO new lines — the drift classes
  above minus the reserved delta except the image-size growth
  (2048: +16K; 512/256: +16K) = the larger kernel image, the
  era itself allocating NOTHING on these memory models (the
  gate returns before any print/allocation — the
  memory-conditionality proof, matching the defconfig-family
  goldens' zero swiotlb census).
- `f20-cmp-reg4096.txt` (m4096 golden) / `f20-cmp-reg2048.txt`
  (defconfig golden): compare_boot **DIFF-PASS**.
- Eight window-checker runs (check_meminfo / check_zonemap /
  check_rcu_window / check_cmdline_logbuf x flag4096/flag2048):
  all rc=0. NO checker change: no modeled window spans golden
  L103 or L290-L291 (the rcu window still counts 44, the new
  line enters BELOW the SLUB anchor; the PCI-DMA pair sits
  outside every window).
- `cargo fmt --check -p kernel-x86-64` clean; clippy exactly the
  8 baseline sites (one transient `doc quote line without >`
  from a `>>`-indented doc line fixed in-unit); workspace
  `cargo test --workspace` 1032/0.
- Matrix `f20a` (8 boots x {reg,flag} x {256,512,2048,4096}, 20
  comparisons): **`MATRIX f20a pass=20 fail=0 (of 20)`** — all boots
  reached-model; 20 comparisons all PASS. Attempts
  (PIT-flake policy): reg256=3 flag256=1 reg512=1 flag512=1
  reg2048=1 flag2048=1 reg4096=1 flag4096=1 (see `f20a/`
  dir: matrix.out, cmp-*.txt, attempts.txt, logs/).
