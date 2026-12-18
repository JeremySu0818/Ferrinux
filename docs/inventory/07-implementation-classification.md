# Implementation Classification Inventory (07)

Status taxonomy per AGENTS.md "Execution discipline" (added 2026-12-18):
every component is explicitly classified as one of —

- **FUNCTIONAL** — real Rust implementation of the baseline logic,
  operating for real (reads real inputs, mutates real state, real
  error paths), verified by C-oracle differential and/or hardware
  probe. Logging emitted by it reflects genuine subsystem state.
- **PARTIAL MODEL** — faithful computation of a *subset* of baseline
  behavior (usually early-boot math over the payload's own region
  tables) whose outputs feed emission, but the baseline data
  structures / lifecycle it shadows are not themselves live in the
  kernel's sense.
- **ANNOUNCE MODEL** — code whose purpose is to emit baseline
  observable output (boot-log lines) from derived inputs while the
  corresponding subsystem (its initialization, operation, and
  failure paths) is NOT implemented. Byte-exact DIFF-PASS against
  the golden proves the *derivation*, not the subsystem.
- **INTEGRATED** — a FUNCTIONAL component wired into the boot flow
  such that later components consume its real state (not a copy).

Anything beyond PARTIAL MODEL counts toward subsystem completion only
when INTEGRATED. ANNOUNCE MODEL units never count as subsystem
implementation in `status-map.json`; they are recorded as
`output_derivation` evidence.

## Component classification (2026-12-18 review)

### Boot protocol / image (arch/x86 boot)
| Component | Baseline | Class | Notes |
|---|---|---|---|
| startup_64/head + zeropage consumption + early print protocol (M-B.1/2/3) | arch/x86/kernel/head_64.S, head64.c, early serial | FUNCTIONAL+INTEGRATED | real CR3/identmap bring-up subset, real UART out, real zeropage fields |
| Compressed-boot stub + piggy + gzip DEFLATE (M-B.4/6b/6c) | lib/decompress_inflate.c (via decompress), compressed/head.S | FUNCTIONAL+INTEGRATED | payload image genuinely decompressed+relocated at boot; 45,580,128-byte golden-payload byte-exact differential |
| boot protocol banner/RAM-map/e820 echo (M-B.3) | setup.c printf paths | FUNCTIONAL+INTEGRATED | emitted from the live zeropage/e820 the payload actually received |
| sanitize_boot_params (M-B.5b) | arch/x86/kernel/setup.c | FUNCTIONAL+INTEGRATED | real mutation of the live boot_params |

### Memory management
| Component | Baseline | Class | Notes |
|---|---|---|---|
| rust/arch/x86/kernel/e820 e820__* processing (M-B.5a) | arch/x86/kernel/e820.c | FUNCTIONAL+INTEGRATED | C-oracle 842-line differential; payload operates on the real map |
| rust/mm/memblock incl. allocation primitives + relocate_initrd branch (M-B.5c/7) | mm/memblock.c | FUNCTIONAL (subset) | RegionList manages the payload's real regions; hard relocate path oracle-only |
| setup.c reservation flows brk/data/bios/snb (M-B.8) | arch/x86/kernel/setup.c | FUNCTIONAL+INTEGRATED | probe-verified QEMU facts + oracle 20 scenarios |
| zone/memmap totals + zone info echo (M-B.9) | mm/mm_init.c | PARTIAL MODEL | real memblock-derived numbers, no live struct-page/zone objects (buddy table is PFN-side, not shadowing struct pages) |
| zonelist build echo (M-B.10) | mm/mm_init.c build_zonelists | PARTIAL MODEL | real order of nodes/zones from payload state; no live allocator consuming them at that point |
| buddy allocator boot free path + runtime free (M-B.11/12) | mm/page_alloc.c | FUNCTIONAL+INTEGRATED (boot path) | real PFNs freed into the Rust free lists during payload boot; C-oracle DIFF-PASS incl. W/P semantics |
| SLUB core (M-B.13b) | mm/slub.c | FUNCTIONAL (library), NOT integrated | oracle-verified alloc/free/new_slab/chew; nothing allocates through it yet |
| xarray (M-B.21) | lib/xarray.c | FUNCTIONAL (library), NOT integrated | oracle differential |
| vmap_area allocator (M-B.22) | mm/vmalloc.c (vmap_area core) | FUNCTIONAL (library), NOT integrated | oracle DIFF-PASS; no live vmalloc consumers |

### Boot-log window units (early subsystem announcement windows)
These units achieve byte-exact golden DIFF-PASS for line *windows* by
deriving fields from genuine firmware/hardware inputs (cpuid, MSRs,
zeropage, SMBIOS, ACPI tables, e820, config-port probes) — but the
shadowed subsystems (IDT/CPU feature activation, SMP bringup, timer
calibration, RTC, audit, MTRR, kprobes, hugetlb, PCI device model)
are **not implemented**. Class: **ANNOUNCE MODEL** (with FUNCTIONAL
sub-parts where noted). Integration obligations below are binding.

| Unit (payload fn) | Window | Class | FUNCTIONAL sub-parts | Integration obligation |
|---|---|---|---|---|
| M-B.14 mb14_vfs_caches_early | dentry/inode/etc hash sizes | ANNOUNCE MODEL | size math mirrors mm_init early counts over real page totals | must be produced by real kmem_cache creation once SLUB integrates |
| M-B.16b/16c, 19b.3, 20f (pgtable-head/vmalloc-init windows) | post-Memory: vmalloc stats | PARTIAL MODEL | figures derived from the payload's LIVE vmap_area/vmap states (FUNCTIONAL libraries, see above) | become real once a real vmalloc/pagetable path maps real pages |
| M-B.18f (percpu section check, vbq init) | percpu announce cluster | PARTIAL MODEL | percpu link-time section facts are real | real setup_per_cpu_areas |
| M-B.24 start_kernel mid-window | scheduler/rcu/IRQ announces | ANNOUNCE MODEL | — | real sched_init/rcu_init/init_IRQ |
| M-B.25 console announce pair | console [ttyS0] lines | ANNOUNCE MODEL (early-serial output itself is FUNCTIONAL since M-B.3) | real 16550 driver path | real console/register_console lifecycle |
| M-B.25/26 srcu + pid/security/vfs windows | L131-L142 | ANNOUNCE MODEL | — | real pid/vfs/security init lifecycle |
| M-B.27 mb27_cmdline_logbuf | Kernel command line echo + logbuf stats | cmdline echo FUNCTIONAL (live command line); logbuf stats ANNOUNCE MODEL | live zeropage cmdline | real printk ringbuffer must produce the stats |
| M-B.28 setup_percpu announce | L93 | ANNOUNCE MODEL | — | real percpu stats |
| M-B.29 ACPI/HPET/APIC window | L118-121 | ANNOUNCE MODEL; MADT walk + table checksums FUNCTIONAL | MADT enumeration | real LAPIC enable + IOAPIC programming |
| M-B.30 TLB entries pair | L124-125 | ANNOUNCE MODEL; cpuid 0x18 walker FUNCTIONAL | cpuid leaf walker | real cpu cacheinfo/tlb init |
| M-B.31 smpboot CPU0 announce | L138 | ANNOUNCE MODEL | — | real boot_cpu_data lifecycle |
| M-B.32 mitigations+FPU window | L126-130 | ANNOUNCE MODEL; cpuid feature-word + XGETBV probe FUNCTIONAL | feature-word computation | real fpu init + mitigations selection |
| M-B.33 smpbringup window | L143-150 | ANNOUNCE MODEL; MADT LAPIC enumeration FUNCTIONAL | MADT enumeration | real secondary CPU bringup (paging/IDT/TSS) |
| M-B.34 post-Memory initcalls window | L153-161 | ANNOUNCE MODEL; SMBIOS F-segment scanner + DMI-year FUNCTIONAL; RTC CMOS read real | SMBIOS scanner | real initcall engine + rtc/audit subsystems |
| M-B.35 mb35_device_probe_window | L162-164/L170-175 | ANNOUNCE MODEL; MCFG/ECAM walk + pci_check_type1 conf1 probe + DMI year FUNCTIONAL | ECAM resource math (pci_x86.h:193), CF8 probe | real PCI enumeration (M-B.37-F) produces device lines from actual config reads; mmconfig line reflects a live mapping |
| M-B.36-F mb36f_acpi_window | L176, L178-L184, L188-L195 | PARTIAL MODEL — every emitted value FUNCTIONALLY derived at runtime from live firmware through the acpi-parse crate (RSDP/root walk, FADT conversion, DSDT/SSDT AML namespace parse, _CRS ResourceTemplate decode, MADT IOAPIC count, \_GPE method scan, DMI-year + phys_bits crs/quirks legs) + exact baseline algorithm mirrors (0x310 filter, cf8 drop, validate legs, coalesce, %pR widths); the interpreter legs (L177, L185-L187, L196 `_OSC`) are NOT emitted (B-36-2) | rust/drivers/acpi/acpi-parse: table checksums, pkglen widths, 279-entry namespace (per-kind totals), per-size _CRS descriptor tables, sleep/GPE/FADT derivations — 12 differential tests vs 4 live-VM DSDT/FADT fixtures; boot matrix ×8 20/20 | a real AML interpreter must execute `_OSC` (the deferred lines) and make the L178 interpreter-enable + L179 sleep-state announcements reflect live evaluation; a real pci_host_bridge/pci_bus creation (M-B.37-F) must produce L184-L195 from actual bus creation, replacing the print-path mirror |
| M-B.37-F mb37f_pci_enumeration_window | L197-L216 | PARTIAL MODEL — every line derived from REAL conf1 config-space traffic (the direct.c CF8/CFC port sequence incl. the baseline's BAR-sizing writes): scan/presence (probe.c:2575/next_fn), device lines (setup_device:2094 + the PCI_FIND_NEXT_CAP walk for the type string), __pci_read_base/pci_size BAR&ROM prints, pci_configure_extended_tags (incl. the DevCtl WRITE), pci_fixup_video + quirk_ich7_lpc (incl. the quirk_io_region claim-parent check) | conf1 port ops + full baseline algorithm mirrors per frozen tree; boot matrix ×8 20/20 with new checker [6] (20 lines byte-identical on 4 VMs); first-draft CF8 encoding bug caught by the fail-loud re-probe in smoke | the real pci_dev/pci_bus lifecycle, resource-tree insertion + the assignment pass, pci_init_capabilities legs and vgaarb remain the binding integration obligations; the vga_default_device()==NULL leg documents the vgaarb gap |

| M-B.38-F mb38f_interrupt_link_window | L217-L232 | PARTIAL MODEL — the 16 "Interrupt link … configured for IRQ" lines derive from LIVE firmware: a pinned AML-evaluation subset executes the DSDT's `_STA`/`_CRS`/`_DIS` programs (IQCR/IQST calls, PRQx NamedField reads, the `_DIS` BitOr(0x80) PIRQRC WRITE) with field access resolved through the ACPICA scope-chain name search + acpi_ev_pci_config_region_setup `_ADR`/root-`_BBN` addressing → the SAME conf1 port sequence as M-B.37-F; GSI links decode from static `_CRS` ExtIRQ descriptors; `first_link_irq` mirrors acpi_walk_resources+check_current (record-first/validate-whole); `acpi_bus_get_status` _STA-default, bid trim and the unconditional-print/_DIS order mirror pci_link.c | acpi-parse: retained Method bodies/Region/Field geometry + 4 differential tests (bodies verbatim, PIRQ geometry, GSI first-IRQ ×4 fixtures, walk semantics incl. fail-loud legs); boot matrix ×8 20/20 with new checker [7] (16 lines byte-identical on 4 VMs); two evaluator bugs (MultiName count-byte misalignment, cross-frame Buffer index) caught pre-landing by the host evaluator replica eval38.rs | a real AML interpreter + ACPI scan/bus lifecycle + pci_link irq-creation (acpi_pci_link_check_current users, acpi_penalize_smi_irq routing, _SRS usage) remain the binding obligations; full descriptor decode stays window-scoped |

| M-B.39-F mb39f_l4_initcall_window | L233-L250 | PARTIAL MODEL — the 18-line window emits in the reference build's OWN level-4 initcall order (decoded from vmlinux.unstripped's relative-encoded __initcall4 table: iommu_subsys_init/init_scsi/usb_init/pps_init/ptp_init/alsa_sound_init/netlbl_init/pci_subsys_init); FUNCTIONAL: the per-VM e820 RAM-buffer lines (live MB5A_KERNEL_TABLE walk + e820__reserve_resources_late/ram_alignment mirrors — all four VMs byte-exact incl. the 4096 aligned-end skip leg) and the ACPI/PCI gating facts (live MB36F + conf1); CONFIG-DERIVED: the two iommu lines (reference .config inputs); ANNOUNCE: SCSI/USB-bus/pps/ptp/ALSA/NetLabel strings | boot matrix ×8 20/20 with new checker [8] (18/18 byte-identical ×4 VMs, [7] tail re-cut); pinned-out legs sentinel B-39-1 (iommu cmdline tokens) + shadows (pcibios_allocate_* claims, reserve_region_with_split, ioapic_insert_resources) | real SCSI/usbcore/pps/ptp/ALSA/NetLabel subsystems and the iommu default-domain machinery must produce these lines from actual init lifecycle; the resource-tree insertion leg must become real when the iomem tree lands |

| M-B.40-F mb40f_vgaarb_window | L251-L254 | PARTIAL MODEL (device lines fully FUNCTIONAL) — the 4-line vgaarb cluster from vga_arb_device_init (subsys_initcall_sync in this v7.3.9 = the __initcall4s SYNC run gathered before __initcall5_start — section wording corrected in M-B.41-F; emitted order unaffected): the boot VGA device found by a FRESH conf1 bus-0 re-walk (pci_is_vga class test = cfg_l(0x08)>>16), the owns=io+mem string derived from a LIVE PCI_COMMAND read, the LEGACY-leg boot-device decision + empty-list bridge-control line + vga_iostate_to_str mirrors pinned to drivers/pci/vgaarb.c:63-825 | boot matrix ×8 20/20 with new checker [9] (4/4 byte-identical ×4 VMs, [8] tail re-cut); sentinel B-40-1 pins out multi-VGA arbitration + non-legacy boot-device legs; first-draft class-shift bug caught by smoke (only "loaded" printed) | the /dev/vga_arbiter misc device, the PCI bus notifier, the arbitration state machine + lock counts and pci devmem lifecycle remain binding obligations |
| M-B.41-F mb41f_hpet_cluster_window | L255-L258 + L66 (gap) | PARTIAL MODEL (content fully LIVE) — the HPET cluster from hpet_late_init5 + clocksource_done_booting5 (fs_initcall → level-5 BASE in this build's initcall table, System.map-decoded): comparator count / MMIO base / MHz / 64-bitness / IRQ routes derived from a LIVE ACPI HPET-table walk (acpi_find_table) + LIVE 64-bit capability + per-channel Tn_CFG MMIO reads (+ LIVE conditional global-enable write), the tsc-early switch decided by the pinned ratings table (299 max of the four registered), the L66 ACPI: HPET id line gap closed by the same table walk | boot matrix ×8 20/20 with new checkers [10]/[11] (4/4 ×4 VMs, [9] tail re-cut); sentinel B-41-1 (cmdline clocksource=/tsc=/hpet=, ARAT cpuid, GAS/space, period range, FSB-capable candidates); root-caused a latent boot-infrastructure bug: decompress-boot 4 KiB stub_boot_stack overflowed into the boot PD page destroying [3.65,4) GiB identity mappings — fixed to BOOT_STACK_SIZE 16 KiB (asm/boot.h:36) | the HPET irq domain, clockevent channels, /dev/hpet, the clocksource framework machinery and the neighboring L65 "ACPI: Using ACPI (MADT)"/L67+ "CPU topo:" lines remain OPEN obligations |
| M-B.42-F mb42f_pnp_resource_window | L259-L264 | PARTIAL MODEL — the 6-line pnp resource window: four fs_initcall legs (level-5 BASE): acpi_reserve_motherboard_resources (claim line from the LIVE DRAC._CRS over a LIVE-busy iomem model = PCI0._CRS windows ∪ IOAPIC+HPET regions; e820 non-BUSY per e820.c:1137-1146 — FUNCTIONAL), pnpacpi_init (251-entry drivers/acpi/acpi_pnp.c table vs LIVE _HID/_CID with acpi_ex_eisa_id_to_string + matching_id wildcard semantics — FUNCTIONAL; the single "ACPI: IRQ 4 override" line from acpi_dev_get_irqresource resource.c:763-798 over an mp table SYNTHESIZED from the LIVE MADT + LIVE IOAPIC pin reads + Zen-gate cpuid — FUNCTIONAL), init_acpi_pm_clocksource (LIVE inl(FADT pmtmr) monotonicity reads + clocksource-crate registration math — FUNCTIONAL + crate implemented), inet_init PF_INET — **ANNOUNCEMENT MODEL** (socket layer OPEN); sentinel B-42-1: 9 cmdline tokens, OVR src≥16/reserved-flag-2, gsi coverage/gsi_base/IOAPIC-count, sci≥16, Method/undecodable _HID/_CID/_STA/_CRS, Pkg _CID, ExtSysSpace/unknown descriptors, IO≥0x100/IRQ legs on claim devices, reduced FADT, pmtmr 0/>0xffff, PM-timer inconsistency | boot matrix ×8 20/20 with new checker [12] (6-line window byte-identical ×4 VMs, byte-diff ×4 BYTE-EXACT, [1]-[11] unaffected); clocksource crate golden-pin test; workspace 74 suites/544 green, clippy 8-warning baseline | the AF_INET/socket subsystem, the pnp device/driver model (quirks, suspend, /dev files), pnpacpi IRQ registration into the irq domain and the L265+ IP-inet window remain OPEN obligations |
| M-B.43-F mb43f_net_hashes_window | L265-L272 | PARTIAL MODEL — the 8-line net-hashes window (FIRST memory-size-variable window: the four goldens differ, each boot compared against its OWN golden): the tail of inet_init + the af_unix slot. Six alloc_large_system_hash lines (mm_init.c:2307-2407 print :2396-2398) sized by a FUNCTIONAL model (mb43f_hash_sizing/mb43f_hash_common: MB round-up, gated adapt-scale, per-2^scale-bytes, the one-PAGE floor — proven by the m256 listen 128→256 leg —, roundup_pow_of_two, low/high clamps — proven by the m256 UDP low-256 leg —, ilog2/size, linear-branch gate get_order≤10 + hashdist-false) over the mb14 nr_kernel_pages snapshot with pinned struct sizes (idents 8, listen 16, perturb 4, ehash 8, bind 2×16=32, UDP slot 16+32+16=64); "Hash tables configured" from ehash/bhash entries — the inet/udp TABLES themselves and the whole AF_INET/AF_UNIX subsystem remain OPEN; "NET: Registered PF_UNIX/PF_LOCAL" (af_unix.c:3983→socket.c:3352) = ANNOUNCEMENT MODEL | boot matrix ×8 20/20 with new checker [13] (8-line window byte-identical ×4 each vs its own golden; window-diff BYTE-EXACT ×4; [1]-[12] unaffected); clippy 8-baseline with zero new lints; workspace 74 suites/544 green; first boot 2048 byte-exact | sentinel B-43-1: thash_entries=/uhash_entries=/hashdist= tokens, vmalloc branch (order>10), non-pow2 bucketsize | the socket-layer subsystems (inet_hashinfo/udp_table/ehash-locks/unix sockets), the L273+ sunrpc run and the L65/L67 gaps remain OPEN obligations |
| M-B.44-F mb44f_rpc_pci_run | L273-L284 | PARTIAL MODEL — the 12-line sunrpc/PCI-resources run (level-5 BASE tail + the 5s SYNC entry; resource-7 line memory-size-variable -> per-config golden): 5 RPC transport announcements (init_sunrpc sunrpc_syms.c:92 -> init_socket_xprt xprtsock.c:3724-3736 -> xprt_register_transport xprt.c:116, pinned names :3677-3713) = **ANNOUNCEMENT MODEL** (whole sunrpc subsystem OPEN); 6 bus-0 window dumps (pcibios_assign_resources i386.c:358-376 -> pci_bus_dump_resources setup-bus.c:2245/:1727-1739 at index base 4 = PCI_BRIDGE_RESOURCE_NUM pci.h:136 over the LIVE _CRS-order list minus bus-desc minus conf1 (acpi.c:495-513) minus coalesced — the SAME list mb37f printed, re-derived LIVE per boot: the m256 0x10000000-0xafffffff leg proves it) + the CLS line (pci_apply_final_quirks quirks.c:257-296 fs_initcall_sync; fresh conf1 walk of the complete bus-0 set incl. empty type-1 secondary ranges, CLS-byte 0x0C fold, cls<<2 / default 16<<2=64) = FUNCTIONAL | boot matrix x8 (image 8bac561c) 20/20 with new checker [14] (12-line run byte-identical x4 each vs its own golden; window-diff BYTE-EXACT x4; [1]-[13] unaffected); clippy 8-baseline zero new lints; workspace 74 suites/544 green; first boot 2048 byte-exact | sentinel B-44-1: pci= / nocrs tokens, any CLS mismatch, populated secondary buses, nested bridges, QNC/vendor kinds, >16 windows | the sunrpc/RPC/XPTRE subsystem, NFS client/server and the L285+ initramfs run remain OPEN obligations |


## Permanent rule (per AGENTS.md 2026-12-18)
New units are implemented FUNCTIONAL-FIRST with their logging. An
ANNOUNCE MODEL window may only be added when its subsystem is a
strictly later dependency, must be labeled here at creation, and must
be REPLACED (its derivation deleted) when the functional subsystem
lands — with the byte-exact golden DIFF-PASS re-earned from the
functional path before removal is committed.
