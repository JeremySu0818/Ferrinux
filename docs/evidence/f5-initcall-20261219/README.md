# F.5 — initcall engine + linker-section table (2026-12-19)

Scope (docs/inventory/08 F.5, design docs/design/f5-initcall-notes.md):
the REAL `do_one_initcall`/`do_initcall_level`/`do_initcalls`/
`do_pre_smp_initcalls` engine (new crate `rust/kernel/init`,
`init/main.c` initcall subset) over a REAL linker-section PREL32
table (`link.ld` INIT_CALLS mirror of `vmlinux.lds.h:945-963`); the
first payload-registered initcall is the genuine
`clocksource_done_booting` **fs_initcall** (`kernel/time/clocksource.c:1200`,
fs == level 5 per `include/linux/init.h:303` — corrected the design
note's initial `.initcall6.init` slip; the reference-vmlinux
`...done_booting5` table entry confirms level 5). Its L258 window
body — the F.6a framework `done_booting` transition, the F.6c
`change_clocksource` rebase bracket, and the "Switched to clocksource
tsc-early" print (print-after-`timekeeping_notify`, clocksource.c:1156)
— became `f5_clocksource_done_booting()`, registered via a `global_asm!`
`.long f5_clocksource_done_booting - .` cell in `.initcall5.init`, and
the boot-stream position now runs `f5_run_initcalls()`
(`do_pre_smp_initcalls` early walk + `do_initcalls` levels pure..late).

## Artifacts

- Engine: `rust/kernel/init/src/lib.rs` (no_std, no deps) — PREL32
  `initcall_from_entry` == `offset_to_ptr` (compiler.h:261-264) incl.
  the signed wrapping-add; `do_one_initcall` with the live blacklist
  `-EPERM` / preempt / IF-imbalance legs + WARN-condition report;
  `Blacklist` (fixed-list substitute for the memblock list) +
  `parse_blacklist_entries` (strsep semantics: empty tokens kept);
  level walks (parse_args hook BEFORE the walk per :1430-1438);
  `do_pre_smp_initcalls` = EARLY section (init/main.c:1476-1483,
  NOT level 0).
- Table: `rust/arch/x86/kernel/kernel-x86-64/link.ld` `.initcall`
  block (all nine spans + KEEP patterns, rootfs inside the level-5
  span, ALIGN(8) cell alignment); payload `extern "C"` bounds.
- Payload gates (live, every boot): cell WORD re-derived via
  `initcall_to_entry` and compared to the emitted word BEFORE the
  call (`cell-encoding`), table cell count == 1, early section empty,
  `calls + blacklisted == 1`, `failed == 0`, no imbalance — a
  mismatch prints `FERRINUX-PANIC-MODEL: initcall ...` (loud).
- Blacklist: `f5_blacklist_from_cmdline` word-boundary scan + engine
  comma split; golden cmdlines contain no `initcall_blacklist=` so the
  engine takes the `list_empty` fast path (:1267-1268) — verified by
  the host cell pinning zero `name_of` consults.

## Verification

- Host: `cargo test -p init` **10/10**
  (`rust/kernel/init/tests/initcall_tests.rs`): PREL32 round-trip
  (signed offsets, injective words), level-order + LEVEL_NAMES pin,
  parse-before-walk order, early-only walk, blacklist -EPERM (callee
  not entered) + fast-path no-symbolization, IF-imbalance leg (live
  restore), preempt+irq `msgbuf` byte order
  "preemption imbalance disabled interrupts ", silent nonzero ret,
  comma-split (empty tokens kept) + capacity count.
- Workspace: **777/0** (767 baseline + 10 init cells); `init` clippy
  0 (host + as payload dep); payload clippy EXACTLY the 8 pre-existing
  main.rs sites; fmt-clean.
- Linked-table proof (nm + raw bytes): `__initcall_start ==
  __initcall5_start == 0x1067e50`, one 4-byte cell,
  `__initcall6_start == ... == __initcall_end == 0x1067e54`; the cell
  word decodes `0x1067e50 + (-123152) == 0x1049d40 ==
  f5_clocksource_done_booting`.
- Image sha256: `cb0bff388c94a7c587e803c9e7040ae4e80a134875bd44cca7513cb537836a07`.
- Spot boots: 256 M `ferrinux.meminfo` — L258 line present exactly
  once, zero `FERRINUX-PANIC` sentinels, 239-line stream (same shape
  as the F.6c-era log).
- Boot matrix `f5-initcall`: **20 pass / 0 fail** —
  `matrix-f5-initcall/` (raw per-boot logs, attempts ledger,
  compare/checker outputs; flag-256 took 2 attempts — pit-fail class
  only, the frozen documented flake policy; other boots 1-attempt).

## Recorded deviations (module docs carry the full list)

tracepoints; `add_latent_entropy`; kallsyms symbolization (payload
`name_of` substitute covering its registered fns); memblock blacklist
storage (fixed static list; capacity is a loud sentinel); the C
per-level cmdline `kzalloc`/`strcpy` scratch; blacklist parse timing
(engine-entry vs start_kernel :1042 — unobservable here);
`do_pre_smp_initcalls` placed adjacent to `do_initcalls` in the stream
(silent while the early section is empty — gate-proven); registration
asm omits the C stub-alias/label (same emitted word); `.balign 4`
explicit (assembler's implicit alignment made explicit); payload
param-table empty for levels 0..7 (hook still fires per level);
no-preemption-model `preempt_count` ≡ 0 (leg host-tested, live).
