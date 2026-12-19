# F.5b — hpet_late_init joins the initcall table (2026-12-19)

Second payload-registered fs_initcall: `hpet_late_init`
(`arch/x86/kernel/hpet.c:1119-1156`, `fs_initcall` :1156). The
reference vmlinux table places its cell BEFORE
`clocksource_done_booting` (`...hpet_late_init5 @ ffffffff837035a8 <
...done_booting5 @ ffffffff837035bc`, M-B.41-F) — matching the golden
L255-L257-before-L258 order.

## What moved

- The mb41f window's entire HPET body (ARAT sentinel, LIVE ACPI HPET
  table + GAS space_id/base validation, general-cap comparator/period
  bounds, per-channel FSB_CAP candidates, the three prints, the
  HPET_CFG counter-reset/enable register leg) became
  `#[no_mangle] f5_hpet_late_init() -> i32`, returning C's
  `if (!hpet_base.nr_clockevents) return 0` golden tail (zero hpet
  clockevents on this family — the cpuhp tail is never reached).
- A second `global_asm!` cell (`.section ".initcall5.init"; .balign 4;
  .long f5_hpet_late_init - .`) placed BEFORE the done_booting cell in
  the source (single-object input order = section order).
- The acpi_parse_hpet L66 replay re-reads the same LIVE table
  (idempotent ACPI reads; the initcall panicked earlier on any absent
  table).
- Gates: cells == 2; BOTH cells' words re-derived via
  `initcall_to_entry` and compared per position — pinning the
  INTRA-LEVEL ORDER (hpet first) live, not just membership;
  `calls + blacklisted == 2`; `name_of` covers both fns.

## Verification

- Linked table (nm + raw bytes): `__initcall5_start == 0x1067f00`,
  two cells, `__initcall6_start == __initcall_end == 0x1067f08`;
  cell[0] decodes onto `f5_hpet_late_init` (0x1049660), cell[1] onto
  `f5_clocksource_done_booting` (0x1048a30) — ORDER as in the
  reference table.
- Spot boot (256 M `ferrinux.meminfo`): L187-189 hpet lines + L190
  SwitchedTo, zero `FERRINUX-PANIC`, 239-line stream (same shape).
- Workspace 777/0 (payload-only change); payload clippy EXACTLY the
  8 pre-existing main.rs sites (line-for-line identical); fmt-clean.
- Image sha256: `61ab8e9741078b67a5d17442e73e36b96dbf26e4a181a1e5abc5451193dc21f3`.
- Boot matrix `f5b-hpet`: **20 pass / 0 fail** — `matrix-f5b-hpet/`
  (raw per-boot logs, attempts ledger, compare/checker outputs;
  flag-4096 took 2 attempts — pit-fail class only, the frozen
  documented flake policy; other boots 1-attempt).
- Pinned-build corroboration: `CONFIG_KALLSYMS=y`
  (defconfig-20261217T021654Z/.config:945 — the real
  `initcall_blacklist` body is the pinned leg); no golden cmdline
  contains `initcall_blacklist=` (the engine's fast-path era).
