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
