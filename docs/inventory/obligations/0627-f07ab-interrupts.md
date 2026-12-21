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
