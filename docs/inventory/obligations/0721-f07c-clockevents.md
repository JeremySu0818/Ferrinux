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
