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
3. **Vector allocator** (arch/x86/kernel/irq.c + vector.c):
   `used_vectors` bitmap (3×256), system vectors FIRST_SYSTEM_VECTOR
   (=0x30) up; `assign_vector_locked` for each registered irq;
   cfg per irq (vector, mask). The golden `vector=0x30` is the
   FIRST allocated system vector for IRQ 0 — an ALLOCATION-ORDER
   fidelity requirement, not a constant.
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

- IDT currently loaded: **RESOLVED (2026-12-19 recon)** — the
  payload NEVER loads an IDT (no lidt anywhere in rust/arch; setup.S
  :110/:240 `cli` and interrupts stay disabled for the whole boot
  slice). The CPU still runs on the BIOS-loaded IDT → a proper
  64-bit IDT is a HARD prerequisite before any `sti` (F.7a).
- MSR primitives: `rdmsr_leg` (main.rs:4894) exists (EFER/KVM-clock
  era); a runtime `wrmsr` wrapper must be added next to it.
- The MADT walk already decodes interrupt source overrides
  (main.rs :9468-9509 — dstapic/dstirq) — pin1=2 decode infra is
  REUSABLE for find_isa_irq_pin.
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
