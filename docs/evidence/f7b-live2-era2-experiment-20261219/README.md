# F.7b-live-2 era-2 EXPERIMENT — instrumented reference observation (2026-12-19)

Purpose: the pinned-source read of the `setup_IO_APIC` vector-matrix
era (F.7b-live-2 design) had an unresolvable contradiction: the
`init_IO_APIC_traps` → `make_8259A_irq` →
`lapic_assign_legacy_vector(irq, replace=1)` leg would `BUG_ON` in
`kernel/irq/matrix.c` (frozen-copy line 189
`BUG_ON(!test_and_clear_bit(bit, cm->alloc_map))`) if the
`vector_configure_legacy` ELSE leg had already freed that vector — yet
the golden boots. Per AGENTS.md ("resolve conflicts through
investigation and differential experiments"), the reference kernel was
instrumented and booted instead of guessing.

Method: rsync copy of the pinned tree (`d88db0af`, pinned tree itself
untouched) + the `fexpr-instrumentation.py` prints (matrix.c op
entries, vector.c legacy-alloc/free/reserve legs, io_apic.c pin
loop/trap loop + per-irq snapshots, i8259.c `make_8259A_irq`); defconfig
build identical to the recorded reference build; boot under the fixed
QEMU harness conditions → `RAN-TO-END`. `fexpr-era2-boot-full.log` is
the raw serial log; `fexpr-era2-boot-extract.log` the FEXPR/window
extract. Experiment bzImage sha256 in `experiment-build-record.txt`.

Findings (all directly printed; timestamps in the log):

1. **Platform fact corrected**: the SeaBIOS MP table on this VM
   family carries SIXTEEN mp_INT entries — idx0 = isa0→gsi2
   (override), then identity isa5/9/10/11/1/3/4/6/7/8 (idx 1..10)
   and isa11/12/13/14/15 — NOT the five entries assumed in the
   pre-experiment model. `find_irq_entry(pin2)` returns the isa0
   entry first; the cascade (isa2) is never allocated
   (`traploop irq=2 ioai=0 cfgvec=-1 chip=XT-PIC`). This SUPERSEDES
   the "5 MP_INT entries" paragraph in
   `docs/design/f7b-live2-ioapic-irqdomain-notes.md`.
   *Correction 2026-12-19*: "SIXTEEN" above is a prose typo — the
   table holds FIFTEEN mp_INT entries (idx 0..14, as this very
   paragraph's enumeration lists: 1 override + 10 + 4 = 15, and the
   raw `sioai` scan tops out at `pin=15 idx=14`). The five-MADT-
   override + ten-identity `mp_config_acpi_legacy_irqs` derivation
   (boot.c:1113-1178) also yields 15; the payload probe gate and the
   `golden_probe_builds_the_fifteen_entry_mp_irqs` crate cell pin
   the count at 15.
2. **era-1 verified**: `lapic_assign_system_vectors` leaves
   `total=15 cpu0 alloc=15 avail=186 gresv=0 sysbits=2
   amap=0xfffb000000000000` — exactly the F.7b boot-replay era-1
   model.
3. **era-2 (setup_IO_APIC_irqs)**: 15 pins map (14 identity + the
   isa0 override → virq0, which prints `vconf virq=0 vec=30 act=1`
   = the PINNED leg, zero matrix ops). Each of the 14 inactive
   identity virqs frees its pre-assigned legacy vector
   (`mfree bit=3x cpu=0`) and takes one global reservation
   (`mresv`). Fold after the pin loop (`post_sioai`): `gresv=14
   sysbits=2 total=1 cpu0 alloc=1 avail=200 amap=0x0001000000000000`.
4. **init_IO_APIC_traps is a TRUE NO-OP**: every legacy cfg reads
   `cfgvec=239` (0xEF = `MANAGED_IRQ_SHUTDOWN_VECTOR`,
   irq_vectors.h:93) because `reserve_irq_vector_locked` ends in
   `vector_assign_managed_shutdown` → `chip_data_update`
   (vector.c:188/:135) which sets `hw_irq_cfg.vector = 0xEF` with
   ZERO matrix ops. The gate `IO_APIC_IRQ(irq) && cfg &&
   !cfg->vector` is therefore false for irqs 0–15; zero
   `TRAPFIRE`, zero `make_8259A_irq`, zero
   `lapic_assign_legacy_vector` beyond the era-1 cascade.
   `post_traps == post_sioai` byte-identical.
5. **The failed alloc after `..TIMER`**: `malloc resv=0` →
   `assign_vector_locked(irq0) ret=-22 (-EINVAL, empty cpumask)`
   lands AFTER the `..TIMER: vector=0x30` line (0.211641 vs
   0.211446) and mutates nothing — it belongs to check_timer's
   post-print legs, outside the boot-family dump point.
6. **Known fidelity note (era-1 SYSMAP)**: the live kernel's
   `system_map` word0 carries three bits the corpus's idt.c-derived
   assign_system list lacks (live `0x00040000002fffff` vs corpus
   `0x00040000002fbff7`; deltas = vectors 3, 14, 20 — all below
   `alloc_start=0x20`, so every compared fold (systembits_inalloc,
   AMAP, allocated/available/reserved) is unaffected; recorded in
   docs/inventory/08 as a corpus-derivation follow-up, NOT a port
   bug (the Rust port is byte-identical to the frozen C over the
   whole corpus).

Ground truth for the boot gates at the `..TIMER` era:
`allocated(0)=1 available(0)=200 reserved=14 systembits_inalloc=2
amap[0]=0x0001000000000000` — reproduced by the frozen-C oracle via
the re-anchored corpus (`tools/oracle/irq-matrix/out/oracle-dump.txt`
EV-83 dump, DIFF-PASS) and by the re-anchored cells
`rust/kernel/irq/matrix/tests/{boot_replay_geometry,semantics}.rs`.
