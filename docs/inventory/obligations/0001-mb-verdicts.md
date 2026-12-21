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
