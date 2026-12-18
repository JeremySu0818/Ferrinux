# M-B.29 evidence — the ACPI/HPET/APIC window (2026-12-18)

The golden lines **L118-L121** (byte-identical across all four
goldens, verified by hash):

* L118 `ACPI: Core revision 20260408` — `acpi_early_init`
  (drivers/acpi/bus.c:1266-1272, pr_fmt :8), `%08x` of
  `ACPI_CA_VERSION = 0x20260408` (include/acpi/acpixf.h:15).
* L119 `clocksource: hpet: mask: 0xffffffff max_cycles: 0xffffffff,
  max_idle_ns: 19112604467 ns` — `hpet_enable`
  (arch/x86/kernel/hpet.c:1015-1021, :1085) → the
  `__clocksource_update_freq_scale` freq!=0 leg
  (kernel/time/clocksource.c:1226-1281), mirrored by the
  `clocksource` crate extension (`clocks_calc_mult_shift` :61-90 +
  `register_hpet_clocksource`): PLATFORM PIN QEMU HPET capability
  period 10^7 fs (hw/timer/hpet.c HPET_CLK_PERIOD 10 ns) → 100 MHz →
  sec 42, mult 2684354560, shift 28, maxadj 295279001, max_cycles =
  mask (the ULLONG_MAX/(mult+maxadj) = 6190948415 bound loses the
  min()), `clocks_calc_max_nsecs` (the SAME verified leg as the L115
  jiffies triple) → 19112604467.
* L120 `APIC: Switch to symmetric I/O mode setup` —
  `apic_intr_mode_init` APIC_SYMMETRIC_IO (apic.c:1381, literal
  string, no pr_fmt).
* L121 `..TIMER: vector=0x30 apic1=0 pin1=2 apic2=-1 pin2=-1` —
  `check_timer` (io_apic.c:2085, call :2292 under
  `nr_legacy_irqs()`, gated on the HPET `global_clock_event`):
  `ISA_IRQ_VECTOR(0)` = 0x30 (asm/irq_vectors.h:36,44;
  irqinit.c:80-88, vector.c:526); pin1/apic1 = 2/0 from the QEMU q35
  MADT ISA-IRQ0→GSI 2 override (`find_isa_irq_pin`/
  `find_isa_irq_apic` io_apic.c:635-663); apic2/pin2 = the
  unmodified `ioapic_i8259 = { -1, -1 }` (io_apic.c:1270, set only by
  an mp_ExtINT source — absent from the QEMU MADT).

Emitted by `mb29_apic_hpet_window` (flag-gated, after the mb25
console pair, before the mb26 window — golden order = real init
order). Derivations + boundaries B-29-1..4 (acpi=off/acpi_noirq/
hpet=disable/nohpet/noapic/nolapic cmdline gates; HPET period sane
range; ExtINT-fallback legs): `docs/design/boot-mid-window-slice.md`
§10. Crate: `rust/clocksource` (+2 host tests — the mult/shift
algorithm hand-traced on three legs + the hpet golden pins).

## Checker

`check_rcu_window.py` anchors +4 (between `printk: console [` and
`pid_max: default:`) — the assembled golden sequence grows 23 → 27
lines; the replacement SLUB→Memory window must equal it byte-for-byte.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`0f1cc0055c4f07015eeb3290eda4e4dd5a411005dcce8713ef0415f8d9461f2a`,
record `build-record-mb29.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb29-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 (cmp-reg-*.txt) |
| 5-8 | ferrinux-mb29-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py (27-line sequence)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py [1][2][3] | DIFF-PASS ×4 |

Gates: workspace suites green (0 FAILED), kernel clippy at the
8-warning baseline, x86_64-unknown-none check clean. The
golden-vs-golden rcu_window "self-test" is inherently a FAIL by
design (golden's window carries the 21 unmodeled lines); the checker
is validated by the replacement-side windows above.
