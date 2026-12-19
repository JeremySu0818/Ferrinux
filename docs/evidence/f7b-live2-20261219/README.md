# F.7b-live-2 — the REAL setup_IO_APIC irq_domain legs over the live IrqMatrix (2026-12-19)

Design: docs/design/f7b-live2-ioapic-irqdomain-notes.md (corrected in
this unit: sync_Arb_IDs DEAD-leg note, FIFTEEN-entry mp_irqs, the
`vector_assign_managed_shutdown` NOT-`chip_data_update` correction,
the XT-PIC chip timeline + flows section).
Ground truth: docs/evidence/f7b-live2-era2-experiment-20261219/
(instrumented-reference FEXPR boot; the README's "SIXTEEN" prose typo
carries a dated correction note — the table holds FIFTEEN mp_INT
entries).
Image: dist/ferrinux-mb1-x86_64.bin sha256
`6193d6dabb32c2a37cfa004254398afce9ec845ae4731bb11e914d5ad4b12249`
build record: build-record-f7b-live2.json (milestone `f7b-live2`),
recorded from the fmt-clean source.

## What went LIVE (state, not logs)

- **Probe (ACPI-MP layer)**: the five MADT INT_SRC_OVRs now ride the
  full `mp_override_legacy_irq` bookkeeping — `isa_irq_to_gsi`
  identity + the 0→2 override INVALIDating identity line 2 (the
  cascade's honest absence) — then `mp_config_acpi_legacy_irqs`
  appends the ten identity entries. End state state-GATED at boot:
  the FIFTEEN-entry `mp_irqs` table entry-by-entry, the
  `isa_irq_to_gsi` array, the pin→entry bijection (pin2→idx0),
  `acpi_ioapic = 1` (the cascade `request_irq(2)` leg +
  `setup_ioapic_ids_from_mpc` provably dead on this family).
- **`f7b_init_irq` (init_IRQ prologue, NEW position before the boot
  matrix replay)**: the 16-slot `vector_irq` prefill
  (irqinit.c:83-88) + `init_ISA_irqs`: `init_bsp_APIC` (empty on
  64-bit), `legacy_pic->init(0)` with IMR read-back, and the XT-PIC
  chip + `handle_level_irq` + IRQ_LEVEL bind over all 16 descs —
  the corrected no_irq→XT-PIC→IO-APIC chip timeline. The cascade
  arm is gate-refused (`acpi_ioapic`). Fresh descs now carry
  DISABLED|MASKED (irqdesc.c:131-134).
- **`setup_default_timer_irq` re-timed against the XT-PIC chip**:
  `irq_startup` takes the no-`.irq_startup` branch →
  `irq_enable` → `unmask_irq` → `enable_8259A_irq(0)` — a REAL PIC
  unmask (state + hardware: `cached_irq_mask` 0xfffe, master IMR
  byte 0xfe, read back at `pic-unmask-irq0`); the
  `check_irq_resend` level-desc -EINVAL leg DISCARDED at chip.c:303.
- **`f7b_setup_io_apic` (the full setup_IO_APIC orchestration)**:
  `io_apic_irqs = ~PIC_IRQS` (~0x4); `mp_irqdomain_create` →
  `ioapic_dynirq_base = 24`; `setup_ioapic_ids` gate (acpi_ioapic —
  dead, live-gated); `sync_Arb_IDs` gate (LIVE `modern_apic()` over
  the CPUID vendor/family decode + the LAPIC LVR VER read —
  TRUE on both arms (AMD 0xf + VER 0x14) ⇒ SkippedModern, zero ICR
  traffic; the crate carries the complete dead-arm ICR body); the
  24-pin `setup_IO_APIC_irqs` loop over the new `apic::vector` legs
  — per-pin `pin_2_irq_legacy` (virq/gsi/attr decode, `is_level`
  TRUE exactly for pins 5/9/10/11), the vector-domain alloc (virq0
  PINNED 0x30 `act=1` ZERO ops; the fourteen identity pins
  `clear_irq_vector` free + `reserve_irq_vector_locked` — fold
  deltas per pin + the `{allocated=1, available=200, reserved=14}`
  end gate + AMAP bit-48-only), the mp_irqdomain_alloc bind chain
  (MpChipData attrs from the live entry, ioapic_chip, handler,
  `legacy_pic->mask(virq)` PIC state), the `vector_irq` end-state
  gates (0x30→desc0 prefill survives, 0x32→desc2 never cleared,
  fourteen slots VECTOR_SHUTDOWN), and `init_IO_APIC_traps` proven
  a TRUE no-op (per-pin `hw_cfg_vector = 0xEF` trapfire gate +
  traploop-state incl. irq2 `cfgvec=-1 chip=XT-PIC`).
- **check_timer-post activate**: `x86_vector_activate_pinned` (the
  FEXPR-observed pair: empty-mask `-EINVAL` attempt with ZERO state
  change + the `assign_vector_locked` early-return, both crate legs)
  replacing the F.7c slot-install model; the era-1 prefill owns
  0x30→desc0. `ioapic_initialized = 1` set after check_timer's
  `out:` leg.
- **RETIREMENTS (no stand-ins survive)**: `f7b_matrix_isa_reserves`
  (corpus-pinned reserve model) and `f7c_bind_timer_chip` (single-
  desc CHIP slice) deleted; `F7C_TIMER_DESC` → `F7B_DESCS[16]` +
  `f7b_desc(i)`; `F7B_APICD[16]` added; `isa_irq` moved out of
  `ApicChipData` (it is the MP domain's chip_data — io_apic.c:947).
- **irq-core era-2 migration**: `IrqChip` callbacks take the DESC
  (upstream `fn(struct irq_data *)` shape — retires the
  constant-chip-data workaround); `has_irq_mask_ack` presence marker
  + `FlowOutOfModel::MaskAckCombined` loud gate (the combined
  `mask_and_ack_8259A` is inexpressible and NEVER silently
  degraded); `handle_level_irq` + `handle_fasteoi_irq` landed (the
  `mp_register_handler` level pins bind fasteoi — io_apic.c:858).
- **i8259 crate**: `unmask_irq` (i8259.c:78-88) — now a LIVE leg.

## Verification

- Host gates: `host-gates.txt` — workspace **743/0** (baseline 727 +
  10 apic `f7b_live2_tests` + 5 irq-core `flow_tests` + 1 i8259
  `pic_tests`), touched-crate clippy 0 (--all-targets, cold cache),
  payload clippy EXACTLY the 8 pre-existing sites
  (`clippy-payload-sites.txt`; line numbers shifted with the edits:
  103/2259/2865/2866/3639/3725/3832/4213).
- The apic `f7b_live2_tests` era-2 cell replays the frozen oracle
  corpus boot prefix then drives the REAL crate functions over the
  setup_IO_APIC_irqs era — per-call free/reserve fold deltas, apicd
  state, vtable SHUTDOWN marks, the 0xEF traps gate — ending at the
  oracle dump-point folds.
- Boot matrix: `matrix-f7b-live2/` — **MATRIX f7b-live2 pass=20 fail=0
  (of 20)**; every comparison DIFF-PASS (`cmp-reg-*.txt` + the four
  flag checkers per geometry), all 8 boots final=`reached-model`.
  `attempts.txt` ledger + `logs/attempts/`: only PIT-flake retries
  (flag256 two `tsc era pit-fail` retries this run; the extra
  `flag512.try1.log` carries an mtime BEFORE this run — it is a
  preserved log of the earlier aborted run's boot, itself also a
  pit-fail, kept raw per the no-delete evidence policy).
- Smoke: `smoke-m2048-flag.log` — the 2048 MB `ferrinux.meminfo`
  boot; its geometry carries all five checks DIFF-PASS (reg-2048
  full-stream + meminfo + zonemap + cmdline_logbuf + rcu_window).

## Remaining tracked (NEVER faked)

`alloc_irq_from_domain`'s dynamic-gsi path + `mp_register_gsi`,
`mp_irqdomain_free/remove`, the vector-move machinery
(prev_vector/move_in_progress/is_managed), `chip_data_update`'s
reallocation `vector_irq` slot write (only real (re)allocations
reach it), affinity/managed-allocation consumers, the ExtINT ladder.
Next dependency-ready: the F.6c tick era (the `tick_periodic`
RECORDED obligations: `do_timer`/`update_wall_time`/
`update_process_times`/`profile_tick` over the now-live tick stream).
