# F.7b-LIVE — IOAPIC probe + live vector-matrix replay + ..TIMER re-earn (2026-12-19)

Mission unit: **F.7b-LIVE** (interrupt subsystem track, docs/inventory/08
F.7 bullet). Predecessors: F.7a `fa57ae2`, F.7b-PARTIAL `0826906`.

## What landed

Functional replacement of the last announce-only legs of the M-B.29
ACPI/HPET/APIC window:

1. **IOAPIC probe over the RUNTIME MADT** (upstream acpi_boot_init,
   setup.c:1241): subtable walk over the live ACPI MADT (checksum +
   length gates), `mp_register_ioapic` (io_apic.c:2672) doing a REAL
   MMIO VER read through the index/data window (0xFEC00000 +0x00/+0x10),
   `mp_register_irq` for the five golden INT_SRC_OVRs with
   mp_save_irq-style dedup, NMI entries decoded-and-ignored
   (boot.c:571-585 no-op), golden-shape verification pass (1 IOAPIC
   id 0, VER 0x20 / 24 entries, gsi_top 24, five overrides
   0→2/5→5/9→9/10→10/11→11) — drift is `panic_model_irq_substrate`,
   never a silently adjusted value.
   * FACT pinned live: QEMU emits the override subtables in the LEGACY
     10-byte layout — bus @+2, source_irq @+3, global_irq u32 @+4,
     inti_flags u16 @+8 (actbl2.h:1336-1342). The first-live-boot gate
     `ovr-golden i=1` caught a source_irq read at @+2 (the BUS byte)
     and the decode was fixed against the pinned struct before any
     verification was claimed.
2. **LIVE gsi_top** into the mb24 nr_irqs derivation (the fixed-VM
   constant of boundary B-24-4 retired; the probe gate pins 24).
3. **init_IRQ-era vector-matrix boot replay** on the payload's
   `F7B_MATRIX` (IrqMatrix<4,4>::new(256, 0x20, 0xeb)): the 32 system
   vectors iterate from `idt::system_vector_bits()` (SINGLE source: the
   DEF_IDTS/IA32_IDT/APIC_IDTS table data, cross-checked by idt-crate
   cells against the oracle provenance), the ISA_IRQ_VECTOR(2) cascade,
   `online(0)`, then the 15 legacy assigns at ISA_IRQ_VECTOR(0..15)\{2}.
   State gates: systembits_inalloc 2, allocated(0) 15, available 186,
   cpu-0 AMAP word 0 `0xFFFB000000000000` — the same numbers the
   irq-matrix `boot_replay_geometry` cell pins from the DIFF-PASS
   oracle corpus (tools/oracle/irq-matrix/out/boot_scenarios.txt).
4. **setup_IO_APIC-era ISA-pin reservations**: 15 real
   `irq_matrix_reserve()` transitions (pin 2 / cascade `-EINVAL`
   skipped per io_apic.c:971-978), pins resolved through the LIVE
   mp_irqs override decode (identity otherwise). Recorded: the full
   mp_irqdomain_create/setup_ioapic_ids/sync_Arb_IDs/
   setup_IO_APIC_irqs/init_IO_APIC_traps domain machinery is the
   F.7b-live-2 leg; the gate re-anchors when the domain legs land.
5. **enable_IO_APIC** (io_apic.c:1272): ExtINT RTE scan over REAL
   RTE reads, the I8259Discovery arms are explicit out-of-model
   panics, `ioapic_i8259 = {-1,-1}` state gate (io_apic.c:1270),
   `clear_IO_APIC` mask-all sweep + `clear_IO_APIC_pin` legs
   (SMI skip, force-mask re-read, version-dependent remote-IRR
   handling: ver >= 0x20 direct EOI-register write vs
   mask/edge/restore, IrrStuck detection), then the 24-pin read-back
   gate (every RTE masked, vector 0, hi 0).
6. **end_local_APIC_setup** (apic.c:1650 → lapic_setup_esr): ESR
   read-zero / clear / re-read-zero + LVTERR ERROR_APIC_VECTOR
   read-back over the live LAPIC page.
7. **check_timer prologue LIVE** (io_apic.c:2049-2085):
   `legacy_pic->mask(0)` (real PIC port program),
   `apic_write(APIC_LVT0, MASKED|EXTINT)` with read-back,
   `legacy_pic->init(1)` = init_8259A(auto_eoi) full ICW re-program
   (real 0x21/0xA1 port sequence, IMR 0xff read-back gate), the
   PIT-channel-0 LSB-decrement `udelay(100)`, then pin1/apic1 from the
   live `find_isa_irq_pin/find_isa_irq_apic`, apic2/pin2 from the LIVE
   `ioapic_i8259` pair (raw, printed pre-fixup per :2083), vector =
   ISA_IRQ_VECTOR(0) cross-gated against the LIVE matrix alloc map
   (word 0 bit 48). The `..TIMER: vector=0x30 apic1=0 pin1=2
   apic2=-1 pin2=-1` line is now produced ENTIRELY from live state —
   the announce-era tuple is retired (grep `0i64, 2i64, -1i64` finds
   no producer anymore).

New/changed code: `rust/arch/x86/kernel/apic/src/ioapic.rs` (module,
+12 host cells), `rust/arch/x86/kernel/i8259/` (NEW crate: mask_8259A_irq
+ init_8259A + the byte-view cached masks, +4 cells), `rust/arch/x86/
kernel/idt` (system-vector table data + system_vector_bits/
for_each_system_vector, +3 cells), `rust/kernel/irq/matrix/tests/
boot_replay_geometry.rs` (+1 cell parsing the oracle corpus), payload
main.rs wiring (F7B_TABLES/F7B_MATRIX/F7B_PIC statics, F7bIoApic,
F7bPicPorts, f7b_ioapic_probe/f7b_matrix_boot_assign/
f7b_matrix_isa_reserves/f7b_enable_io_apic/f7b_end_local_apic_setup/
f7b_check_timer, mb24 GSI_TOP const → live, mb29 announce tuple → live).

## Verification record (this directory)

- Host: workspace `cargo test --workspace` = **681 passed / 0 failed**
  (661 baseline + 20 new cells).
- Clippy: apic/idt/i8259/irq-matrix `--all-targets` **0 warnings**;
  the payload binary holds EXACTLY the 8 pre-existing warning sites
  (zero new).
- Formatting: all owned new files rustfmt-clean (main.rs follows the
  historical hand-format convention; no >100-col lines in the hunks).
- Image: `dist/build-record-f7b-live.json` (milestone F.7b-LIVE);
  image sha256 52a49c9c7ec5d0cd7d8356ef5ce3ad27e4250ed6d3641957eba657c6e3688e4e.
- Smoke (f7blive-smoke3, m2048 flag boot): 240 lines, `..TIMER` line
  present from the LIVE producer, zero sentinels, orderly shutdown.
- Boot matrix: matrix-f7-b/ (run_matrix.sh label f7b-live, 20/20) — see
  matrix-f7-b/summary.txt + attempts.txt (bounded PIT-flake retries
  per the documented F.6d policy; every other sentinel = hard fail).
- GOLDEN-DRIFT DETECTOR PROVEN LIVE: `golden-drift-panic-ovr-golden.log`
  is the FIRST live-boot of the probe with the (then-wrong)
  source_irq@+2 decode: the verification pass caught the mismatch as
  `FERRINUX-PANIC-MODEL: irq substrate ovr-golden out of model 0x1`
  (fail-loud, NOT a silently adjusted line). The temporary dump that
  pinned the true legacy-layout bytes is preserved as
  `madt-override-raw-dump.log` (five `DBG ovr raw:` lines; the dump
  code was removed before the recorded image was built).

## Honest scope

Functional: the units above are live state transitions with
read-back/state gates and cross-consumption (probe → nr_irqs; probe →
check_timer pins; matrix → timer vector). Log parity re-earned, no new
lines. NOT implemented here (tracked, 08 F.7): the check_timer
POST-print legs (find_irq_entry/irq_is_level RTE unmask, irq_domain
deactivate/activate, `timer_irq_works()` receipt — F.7c), the
irq_domain object machinery (F.7b-live-2), enable/unmask/mask_and_ack
8259A + full legacy_pic ops (F.7c+), x2apic, the 0x1B-MSR lapic legs,
GENERIC_IRQ_DEBUGFS matrix reporter.
