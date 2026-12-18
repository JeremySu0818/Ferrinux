# F.7 — interrupt subsystem: functional decomposition (from the pinned v7.3.9 source)

Status: RESEARCH NOTES (pre-landing; F.4d must land first — payload
tree ordering). Source: /home/jeremy/ferrinux-ref/linux @ v7.3.9.
Golden contract window: tests/golden/reference-m4096-boot.log
lines ~118-132 (NR_IRQS … APIC: Switch … ..TIMER … tsc-early),
reg/flag × 256/512/2048/4096 (the boot matrix).

## The observable windows (current classification, docs/inventory/07)

| Golden line | C producer | Current model |
|---|---|---|
| `NR_IRQS: 4352, nr_irqs: 456, preallocated irqs: 16` | kernel/irq/irqdesc.c:561 (prealloc_descs) | ANNOUNCE (formula derived, main.rs mb24 :3599-3673) |
| `APIC: Switch to symmetric I/O mode setup` | arch/x86/kernel/apic/apic.c:1381 (enable_IR_x2apic) | ANNOUNCE (M-B.29 window) |
| `..TIMER: vector=0x30 apic1=0 pin1=2 apic2=-1 pin2=-1` | arch/x86/kernel/apic/io_apic.c:2085 (check_timer) | ANNOUNCE |
| the 16 `Interrupt: 16 → PCI interrupt link … configured for IRQ` | acpi/pci_link | PARTIAL (live AML eval — M-B.38-F, KEEP) |

## Functional obligations derived from the source (dependency order)

1. **IDT programming** (arch/x86/include/asm/idt.h + entry_64.S +
   apic.c alloc_intr_gate): real gate descriptors (16B each) in the
   IDT; vectors 0x20-0xec reserved window; the APIC spurious vector
   (0xff) entry; entry stubs must actually RET and EOI for the
   vectors we enable. Minimal viable: hand-written stubs (ASM
   exception-adjacent, justified exception per AGENTS.md) OR a
   handler-table dispatch stub; the ISR must ack the LAPIC/IOAPIC
   (EOI) or the line stays in-service.
2. **Local APIC enable** (setup_local_APIC apic.c): MMIO via the
   fixmap→direct identity (the payload stub identity map covers
   [0,4GiB), the LAPIC base is read from MSR 0x1B — the payload
   ALREADY reads APIC_BASE at the MADT/LAPIC window; verify). SVR
   (0xF0) = ENABLE|spurious_vec; LVT0 (0x370) = MASKED|EXTINT
   (check_timer does this itself :2078); LVT1, timer LVT (0x380)
   masked until the clockevent era (F.6c).
3. **Vector allocator** (arch/x86/kernel/apic/vector.c +
   **lib/irq_matrix.c** — 7.3.9 uses the IRQ-MATRIX allocator, NOT
   the legacy per-CPU vector_irq tables; design-note correction
   from source 2026-12-19): `assign_vector_locked` (vector.c:240)
   → `irq_matrix_alloc[_managed]` over the per-CPU matrices; the
   golden `vector=0x30` for IRQ 0 is a MATRIX first-allocation-order
   fact (matrix alloc_pos / bits allocated from
   matrix->first_system_vector upward) — derive `vector=0x30`
   EMPIRICALLY-AGAINST-SOURCE (matrix init + first alloc path),
   never hardcode. cfg per irq (vector, prev_vector,
   prev_cpu); vector_lock per matrix.
4. **sparse IRQ + irq_desc** (kernel/irq/irqdesc.c): the NR_IRQS
   formula already derived must become REAL descriptor objects
   (irq_desc array + irq_data + per-irq chip_data);
   `nr_irqs = nr_cpu_ids * 8 + …` (the mb24 derivation stands —
   re-earned by the real allocation).
5. **IOAPIC domain** (io_apic.c + irq_domain): probe each MADT
   IOAPIC (MMIO VER — version/ redirection entries), RTE array
   per-apic; `find_isa_irq_pin(0, mp_INT)` from the parsed MADT
   source overrides (pin1=2 is a LIVE fact, not a literal);
   activate: RTE write = vector | dest_mode|edge|deassert|unmasked,
   then masked=false via the unmask path (check_timer :2100-2110 —
   the level-trigger unmask leg).
6. **enable_IR_x2apic** (apic.c:1360-1395): probe x2apic (CPUID
   + LAPIC base X2APIC_ENABLE bit — QEMU pc q35 TCG: absent →
   pr_info line + no-remap path); print the symmetric-line FROM
   the real probe outcome; irq_remap off (no IOMMU) — the
   print-then-noSMP variant line apic.c:1384 is CONFIG-less: only
   the primary line is in the golden.
7. **check_timer + timer_irq_works** (io_apic.c:2044-2135,
   :1519): the REAL receipt proof — local_irq_enable + delay
   (delay_with_tsc — the F.6b delay infra is reusable) + jiffies
   must advance ≥5. jiffies ticks require the LAPIC timer
   interrupt (vector 0xec, period from the APIC timer calibration
   or the lapic clockevent boot path setup_APIC_timer) with REAL
   IDT entry → ack → __tick_periodic → jiffies++. THIS IS THE GATE
   that unblocks F.6c (clockevents/tick) — the LAPIC-timer
   tick handler is exactly the tick era's foundation. Fallback
   legs (8259A ExtINT, ..MP-BIOS bug lines) are OUT OF MODEL
   unless the golden environment needs them (it does not —
   pin1=2 direct).
8. **IRQ 0 semantics**: irq 0 gets the mp_chip_data (apic/pin),
   chip = ioapic_chip (mask/unmask/eoi via RTE) — the object model
   that the M-B.38-F pci_link lines will later attach to (F.8/F.9
   routing).

## Sequencing (my engineering decision)

F.7a: IDT + vectors + LAPIC enable + SVR + the spurious vector
      (state machines, MMIO/MSR writes verified by readback + the
      matrix boots remain halt-at-end-of-window).
F.7b: IOAPIC probe + vector allocator + MADT pin decode + RTE
      programming + the NR_IRQS/IRQ-activation legs + enable_IR
      + ..TIMER from REAL state + the fail-louds.
F.7c: the live-interrupt leg: sti window + IDT stubs + LAPIC
      timer vector + jiffies advance + timer_irq_works +
      cli/restore — the first code that turns interrupts ON on
      the VM. The F.6c clocksource watchdog/tick era re-anchors
      on this.

Each sub-unit: functional implementation + logging + VM-matrix
gate (boot logs must stay byte-identical for the existing
windows — interrupts ON changes timing-sensitive lines: the
golden tsc/kvmclock stamp columns; the check_meminfo/
check_cmdline_logbuf/check_rcu_window/check_zonemap sentinels +
the new check [TIMER line] checker if needed).

## Risks / open facts to verify at landing

- IDT currently loaded: **RESOLVED + LANDED (F.7a, 2026-12-19)** —
  setup.S loaded a NULL IDTR (pm.c:67-70 `lidtl idt_desc_null`,
  setup.S :447-450) and the payload never loaded a real one; F.7a
  now installs the 256-gate table at the top of `rust_main` (gates
  + SIDT state-gated) and `halt_forever` still hangs on `cli`.
- MSR primitives: `rdmsr_leg` (main.rs:4894) exists (EFER/KVM-clock
  era); a runtime `wrmsr` wrapper must be added next to it — the
  boot-CPU xAPIC path needs NO APICBASE MSR leg (upstream touches
  0x1B only in `apic_force_enable`/resume/secondary paths — never
  on the golden clean boot; recorded).
- The MADT walk already decodes interrupt source overrides
  (main.rs :9468-9509 — dstapic/dstirq) — pin1=2 decode infra is
  REUSABLE for find_isa_irq_pin.
- **F.7b vector=0x30 DERIVED FROM SOURCE (2026-12-19; the harness
  PROOF landed with F.7b-PARTIAL + the `boot_replay_geometry` cell —
  the boot-prefix corpus replay is oracle-DIFF-PASS and the payload's
  live boot gates pin the same figures)**: `ISA_IRQ_VECTOR(irq) = ((0x20+16)
  &~15) + irq = 0x30 + irq` (irq_vectors.h:44 — NOT 0x20+irq!). The
  timer's vector is the DIRECT legacy assignment of
  `vector_configure_legacy()` (vector.c:521-539):
  `apicd->vector = ISA_IRQ_VECTOR(virq); apicd->cpu = 0;` run for
  the 16 legacy descs at x86_vector_alloc_irqs — IRQ0 → **0x30**,
  no alloc-cursor involved. Consistency with the allocator is
  established by `lapic_assign_system_vectors()` (vector.c:773-799,
  arch_early_irq_init leg — irqinit.c:107): (a) every
  `system_vectors` bit via `irq_matrix_assign_system` (:779;
  includes X86_TRAP_VC=0x2d INSIDE the alloc window →
  systembits_inalloc++); (b) cascade
  `lapic_assign_legacy_vector(PIC_CASCADE_IR)` :782 → 0x32 marked
  SYSTEM; (c) `irq_matrix_online` (:785); (d)
  `irq_matrix_assign(vector_matrix, ISA_IRQ_VECTOR(i))` for i !=
  cascade (:788-796) — **15 concrete matrix allocations at
  0x30,0x31,0x33..0x3f**, so dynamic (device/MSI) allocations take
  the lowest free from **0x20** (system-cursor fact: 0x2d skipped
  via system_map) while the legacy range stays secured for the
  direct-configured cfg vectors — the observed golden geometry
  (timer 0x30; devices 0x20+) falls out with no constants.
  Matrix geometry: `irq_alloc_matrix(NR_VECTORS, 0x20,
  FIRST_SYSTEM_VECTOR=POSTED_MSI=0xeb)` (vector.c:816 +
  irq_vectors.h:105/111). check_timer prints `cfg->vector` BEFORE
  its deactivate/re-activate pair (io_apic.c:2068-2070 +
  :2095-2097); the re-activation of the LEGACY-configured IRQ0
  keeps ISA_IRQ_VECTOR(0) via the same path (the payload's mb29
  comment already cites vector.c:526 + irqinit.c:80-88).
- **F.7b VERIFICATION PLAN**: (1) a C DIFFERENTIAL HARNESS compiling
  the REAL kernel/irq/matrix.c (buddy-oracle pattern) replaying the
  source-derived sequence (assign_system system_vectors + cascade +
  online + 15 assigns + the timer alloc + subsequent era allocs) →
  dump; (2) an optional CONFIRMATION leg on the real reference
  kernel: /home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z
  (bzImage + vmlinux present, CONFIG_FTRACE=y) booted with
  `trace_event=irq_matrix` + a dedicated ftrace-dump initramfs
  fixture (a NEW fixture — the shared golden fixture stays
  untouched), dumping /sys/kernel/debug/tracing/trace (the events
  carry call-stacks) — the trace must show the same call order and
  vector 0x30; (3) the Rust `irq-matrix` port (rust/kernel/irq/
  matrix/) reproduces the harness dump byte-exactly, and the
  ..TIMER line is re-earned from the LIVE matrix allocation (the
  F.4d-style consumer flip: the announce-era vector constant and
  the hardcoded apic1/pin1 pair retire).
  **STATUS (F.7b-LIVE, 2026-12-19): the flip EXECUTED.** Legs (1) and
  (3) are live: the payload's boot replay consumes the idt-crate
  table data (single source for the 32 system vectors), its state
  gates compare against the values the boot_replay_geometry cell pins
  from the oracle corpus (systembits_inalloc 2, allocated 15,
  available 186, AMAP word 0xFFFB000000000000), and the ..TIMER
  line's vector/pin/apic fields all derive from LIVE matrix/mp_irqs/
  LAPIC state — announce constants retired. The runtime MADT decode
  also pinned a FACT the earlier design pass had wrong: QEMU q35
  emits the INT_SRC_OVR subtables in the LEGACY 10-byte layout
  (struct acpi_madt_interrupt_override: bus @+2, source_irq @+3,
  global_irq u32 @+4, inti_flags u16 @+8 — actbl2.h:1336-1342; the
  live bytes `02 0a 00 05 05 00 00 00 0d 00` = 5→5 high level);
  reading source_irq at @+2 decodes the BUS byte, not the ISA IRQ —
  caught by the probe's golden verification pass (ovr-golden i=1)
  before any log line could mask it. The optional stage-(2) ftrace
  confirmation leg was NOT run (the DIFF-PASS corpus is the carried
  evidence).
- **system_vectors corpus provenance (for the harness generator)**:
  the bitmap is `DECLARE_BITMAP(system_vectors, NR_VECTORS)`
  (traps.c:84), bits set ONLY by `idt_setup_from_table(...,
  sys=true)` (idt.c:197-210) from `def_idts` (idt.c:237, via
  idt_setup_traps — trap vectors incl. X86_TRAP_VC=0x2d which is
  INSIDE the alloc window and bumps systembits_inalloc) and
  `apic_idts` (idt.c:299, via idt_setup_apic_and_irq_gates —
  RESCHED 0xfd/CALL_FUNC 0xfc/CFS 0xfb/REBOOT 0xf8/THERMAL
  0xfa/THRESHOLD 0xf9/DEFERRED 0xf4 (AMD)/LOCAL_TIMER 0xec/
  X86_PLATFORM_IPI 0xf7/POSTED_INTR trio 0xf2-0xf0 (KVM)/
  PERF_GUEST_MEDIATED_PMI 0xf5 (GUEST_PERF_EVENTS)/IRQ_WORK
  0xf6/SPURIOUS 0xff/ERROR 0xfe/POSTED_MSI 0xeb) — membership
  CONFIG-driven: the harness generator MUST parse the REFERENCE
  .config (buddy-alloc parse_ref_config precedent) for
  CONFIG_SMP/X86_THERMAL_VECTOR/X86_MCE_THRESHOLD/X86_MCE_AMD/
  KVM/GUEST_PERF_EVENTS/IRQ_WORK/X86_POSTED_MSI. ORDER:
  trap_init-idt_setup_traps precedes init_IRQ →
  lapic_assign_system_vectors (irqinit.c:107); idt_setup_apic-
  and_irq-gates runs inside apic_intr_mode_init BEFORE
  apic_bsp_setup — both tables' bits are in system_vectors at
  lapic_assign time. Matrix boot-path legs read for the port:
  irq_alloc_matrix/online/offline/assign_system/assign/reserve/
  remove_reserved/reserve_managed/remove_managed/alloc/
  alloc_managed/free (debug_show EXCLUDED — seq_file);
  cpumask/percpu/tracepoints shimmed in the harness (spinlock
  oracle precedent: scenarios.txt corpus + both sides interpret +
  byte-diff).
- **check_timer leg facts (io_apic.c:2049-2135, line-verified)**:
  entry gate `if (!global_clock_event) return` (the L119
  clocksource install); `local_irq_disable(); legacy_pic->mask(0);
  apic_write(APIC_LVT0, APIC_LVT_MASKED | APIC_DM_EXTINT);
  legacy_pic->init(1)` BEFORE the print; find_isa_irq_pin(0,
  mp_INT)/find_isa_irq_apic + ioapic_i8259 {pin,apic}; the
  deactivate/activate pair precedes `timer_irq_works()` (the
  receipt: jiffies t1+4 proof via local_irq_enable + delay —
  F.7c); `setup_IO_APIC` order (io_apic.c:2277-2295):
  mp_irqdomain_create × N → setup_ioapic_ids → sync_Arb_IDs →
  setup_IO_APIC_irqs → init_IO_APIC_traps → check_timer.
- The matrix boots halt at the model endpoint; enabling
  interrupts mid-window means the PIT/TICK interrupts fire DURING
  the remaining boot — the record() timestamps shift (kvmclock
  is TSC-based — unaffected by interrupt load; the golden
  PIT-flake class already documents convergence variance).
- APIC MMIO needs the identity map — stub covers [0,4GiB), IOAPIC
  base 0xFEC00000 + LAPIC base (q35: 0xFEE00000) are inside ✓.
- MSR access (APIC_BASE LVT reads) — rdmsr/wrmsr primitives may
  already exist (TSC/KVM-clock era) — reuse.
- check_timer reads `irq_get_irq_data(0)->chip_data` — the
  mp_chip_data for IRQ 0 is created by the mp_register_ioapic /
  mpidapic irq-domain path (`mp_irq_domain` in 7.3.9) — confirm
  the exact 7.3.9 domain names (io_apic_instantiation moved to
  `mp_apic`/`mp_irq_domain` in 6.13+; line numbers above are
  from the pinned tree and MUST be re-verified per-symbol when
  F.7 starts).
