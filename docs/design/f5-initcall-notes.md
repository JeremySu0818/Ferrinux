# F.5 — initcall engine + linker-section table (design derivation)

Pinned reference: `/home/jeremy/ferrinux-ref/linux` v7.3.9 (gcc
build, CONFIG_KALLSYMS=y, CONFIG_HAVE_ARCH_PREL32_RELOCATIONS=y on
x86-64). Scope per docs/inventory/08 F.5: the REAL
`do_initcalls()`/`do_initcall_level()`/`do_one_initcall()` engine +
a REAL linker-section initcall table in the payload; already-real
initcalls get REGISTERED (executed through the table, printing
only on real success); the still-announcement windows are
progressively migrated in later units (F.8/F.9/F.10/F.12).

## 1. The C mechanism (line-verified)

### 1.1 Entry type + registration (include/linux/init.h)

* `CONFIG_HAVE_ARCH_PREL32_RELOCATIONS` (x86-64 = y):
  `typedef int initcall_entry_t` (:113);
  `initcall_from_entry(entry) = offset_to_ptr(entry)`
  (:115-117) — the entry stores a PC-RELATIVE 32-bit offset
  (`.long stub - .`), resolved as `(char *)entry + *entry`.
  The absolute-pointer branch (:120-124) is NOT the pinned form —
  the table entries MUST be i32 prel32.
* Registration (gcc path, :263-277):
  `__define_initcall(fn, id)` →
  `static const initcall_entry_t __used __section(".initcall<id>.init") = initcall_to_entry(&fn)`
  (the asm/`.long fn - .` form :255-261 is the CFI-stub variant;
  the pinned gcc build has no CFI — recorded deviation if the
  Rust side points entries directly at the fn, which is the same
  emitted word layout minus the stub alias label).
* Levels/sections (:284-310): `early`, `0,0s,1,1s,…,7,7s` with the
  `*_sync` suffix levels; **fs = level 5** (`fs_initcall(fn)
  __define_initcall(fn, 5)` :303; subsys 4, device 6, late 7) — the
  payload's done_booting entry belongs in `.initcall5.init` (the
  M-B.41-F reference-vmlinux evidence `...done_booting5` agrees);
  names (:1410-1419) `pure core postcore arch subsys fs device late`.

### 1.2 Section layout (include/asm-generic/vmlinux.lds.h:945-963)

```
__initcall_start = .; KEEP(*(.initcallearly.init))
per level 0,1,2,3,4,5,rootfs,6,7: __initcall<lvl>_start = .;
                KEEP(*(.initcall<lvl>.init)) KEEP(*(.initcall<lvl>s.init))
__initcall_end = .;
```
(`INIT_CALLS_LEVEL(rootfs)` sits BETWEEN levels 5 and 6, so the
rootfs cells fall inside the level-5 span — the C
`initcall_levels[]` table (init/main.c:1395-1406) bounds level 5
at `__initcall6_start`. `rootfs_initcall(fn)` exists at :305.)
(`__con_initcall_start/end` + `.con_initcall.init` :966 serve
`console_init()` — tracked separately.)

### 1.3 Engine (init/main.c)

* `initcall_blacklist` early_param (:1239-1259, **KALLSYMS=y
  VERIFIED 2026-12-19** in the pinned defconfig build
  `/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config:945`
  → the REAL body; memblock-alloc'd comma-split list, reverse walk in
  `initcall_blacklisted` :1261-1286 `strncmp` on
  `__initcall_name` kallsyms lookup) — payload boot cmdline has
  NO `initcall_blacklist=` (the frozen golden cmdlines): the list
  is EMPTY by construction, but the parse+check legs are real.
* `do_one_initcall(fn)` (:1365-1393): blacklist → `-EPERM`;
  tracepoints (recorded: no tracepoint state); `ret = fn()`;
  preempt_count imbalance leg (payload: no preemption model —
  recorded no-op); `irqs_disabled()` → `local_irq_enable()` +
  `WARN "initcall %pS returned with %s"` — modelable LIVE (IF
  check/restore after each call); `add_latent_entropy()`
  (random-era, recorded absent).
* `do_initcall_level(level, cmd_line)` (:1425-1439):
  `parse_args(name, cmd_line, __start___param, …, level, level,
  NULL, ignore_unknown_bootoption)` — the level-scoped boot-param
  pass (the payload's cmdline scan is the adjacent era — see §3);
  then the table walk `for (fn = levels[level]; fn <
  levels[level+1]; fn++) do_one_initcall(initcall_from_entry(fn))`.
* `do_initcalls()` (:1441-1458): `kzalloc(saved_command_line_len
  +1)` copy-per-level ("Parser modifies command_line"), levels
  `0..ARRAY_SIZE-1` = 0..7.
* `do_pre_smp_initcalls()` (:1476-1483) — CORRECTION to the
  common assumption: it runs the **EARLY** section only
  (`__initcall_start..__initcall0_start`), NOT level 0; called at
  kernel_init_freeable :1677 BEFORE `smp_init()`.
* Call order (kernel_init_freeable → `kernel_init` path):
  `do_pre_smp_initcalls(); smp_init(); …` and later
  `do_basic_setup()` (:1470-1475: cpuset_init_smp, ksysfs_init,
  driver_init, init_irq_proc, do_ctors, **do_initcalls**) —
  golden L258 `clocksource_done_booting` (fs_initcall,
  kernel/time/clocksource.c:1187) sits at the fs level of the
  do_initcalls run; the device-level initcalls print L266+
  (NET/PF_INET etc. — currently payload announcement windows,
  F.12 territory).

## 2. Golden-stream anchors

* fs-level: L258 `clocksource: Switched to clocksource
  tsc-early` @0.783 (ALREADY the framework+timekeeping transition
  since F.6a/F.6c — the natural first table-executed initcall).
* device level: L259 `acpi PNP0C01:00: Reserved` @0.787
  (pnpacpi_init), L263 `clocksource: acpi_pm` @0.805
  (acpi_pm_clocksource — VERIFY the exact macro level via
  drivers/acpi/sleep.c/acpi_pm_clocksource's registration site at
  implementation time), L264+ `NET: Registered PF_INET`
  (inet_init = device level, F.12).
* late level: nothing before the golden log tail (L398
  `Run /init as init process` era) EXCEPT the key-type/id_resolver
  lines (late) — all F.10/F.12 windows today.

## 3. Payload mapping (decisions)

* `rust/kernel/init` (package `init`, no_std) — the
  upstream dir `init/` maps 1:1 per the source-architecture rule;
  depends on nothing (the table access is via `extern "C"` linker
  symbols). Engine fns: `initcall_from_entry`,
  `do_one_initcall`, `do_initcall_level`, `do_initcalls`,
  `do_pre_smp_initcalls` (+ the blacklist list state, empty
  input-driven).
* Blacklist timing: the `__setup` handler runs during `start_kernel`'s
  unknown-bootoption `parse_args` (:1042 `unknown_bootoption` →
  `obsolete_checksetup` :202/:550) — LONG before the engine. The
  payload parses the saved cmdline at engine entry (recorded timing
  deviation: no initcall can observe the difference in this build).
* `link.ld` gains the `INIT_CALLS`-mirroring block inside the
  payload's `.init.text`-equivalent region with the exact symbol
  names (`__initcall_start`, `__initcall{0..7}_start`,
  `__initcall_end`), KEEP on each `.initcall{L}[s].init`; the
  payload declares the symbols via `extern "C" { static
  __initcall_start: InitcallEntry; … }` slices
  (`slice::from_raw_parts(&start, (&end as *const _ as usize -
  &start as *const _ as usize) / 4)`).
* Registration macro `ferrinux_initcall!<LEVEL>(func)`:
  `global_asm!` emitting the C section/entry bytes verbatim
  (`.section ".initcall5.init", "a"; .long func - .`) — the
  table entry is a REAL PC-relative word, and the payload build
  ORDER within a section = input-object order (recorded: C
  per-TU order vs the payload's single-object order — only the
  intra-level ORDER of same-level calls is observable; with ≤1
  call per level at first, moot; when >1 lands, emit them in the
  C link order).
* First registration: `clocksource_done_booting` — the payload's
  F.6a/F.6c done_booting window code (framework select +
  timekeeping switch + print) becomes the REAL fs-level initcall
  fn `f5_clocksource_done_booting() -> i32` registered into the
  table; the window site runs `do_initcalls()` at the stream
  position so the L258 print comes out of the engine (the
  byte-identical regression is re-earned).
* parse_args level-pass: the payload has no per-level param
  consumers yet (the golden cmdlines carry only early/core params
  + `console=`/`panic=`/`ferrinux.*` which the early scanner
  handles); `do_initcall_level` runs the pass against the payload
  param table — honestly EMPTY for levels 0..7 at this point
  (recorded until params land), NOT a skipped leg: the walk +
  name plumbing run for real.
* `do_pre_smp_initcalls` runs the EARLY section (empty table) at
  the kernel_init-era position (silent — real table walk, zero
  entries, honest absence of any registered early initcall in the
  payload build so far).
* `con_initcall`/`console_init` + `do_ctors` stay the recorded
  neighbors (console lifecycle = F.11; `.init_array` walk = the
  payload's existing ctor-call site — VERIFY at implementation).
* do_one_initcall legs: IF-restore LIVE; preempt-count +
  add_latent_entropy + tracepoints RECORDED absent (module docs).
* Return-code handling: C ignores do_one_initcall's ret in
  do_initcall_level (a failing initcall is SILENT — WARN via
  pr_err "initcall %pS returned with..." only on the imbalance
  legs); the payload preserves that (no invented error prints),
  but the registered fns' real state gates stay exactly where
  they are TODAY inside the fn bodies.

## 4. Verification

* Host cells (new `tests/initcall_tests.rs`): table-walk over a
  synthesized PREL32 array (offset decode incl. negative
  offsets); level-boundary slicing; blacklist list parse +
  -EPERM leg; do_one_initcall IF-imbalance leg (host:
  eflags-free stand-in = the trait-injected check);
  do_initcalls level-loop order pin (`pure…late` names).
* Payload: the L258 window byte-stream re-earned THROUGH the
  engine; `do_pre_smp_initcalls` silent-walk gate (zero early
  entries asserted live); matrix 20/20 re-earn (initcall engine
  on the live tick era — stream order unchanged).
* Maps: new `[[unit]] crate-kernel-init` entry; the
  `crate-time-clocksource` unit status gains "fs_initcall
  executed via the F.5 table".

## 5. Explicitly OUT of F.5 (tracked elsewhere)

device/late-level object initcalls (F.8/F.9/F.10/F.12 window
migrations), con_initcall/console_init (F.11), kprobe
livepatching of initcall text, CONFIG_TRACING tracepoints,
module initcalls (no modules at boot), `late_initcall_sync`
barriers (initcall_synchronize — `do_initcall_level` runs sync
levels as ordinary levels in this rev — no barrier objects).

## 6. F.5b addendum — hpet_late_init migration (2026-12-19)

`hpet_late_init` (arch/x86/kernel/hpet.c:1119-1156, `fs_initcall`
:1156) is the SECOND payload-registered fs cell. Facts:

* The reference build's table places it BEFORE clocksource_done_booting
  (`...hpet_late_init5 @ ffffffff837035a8 < ...done_booting5 @
  ffffffff837035bc`, M-B.41-F vmlinux inspection) — matching the
  golden stream (L255-L257 before L258). The payload emits its
  `.long f5_hpet_late_init - .` cell in a global_asm block placed
  BEFORE the done_booting block (single-object input order = section
  order) and the boot gate now decodes BOTH cells and pins the
  ORDER (hpet first) — the intra-level-order obligation graduates from
  recorded to LIVE.
* Body legs (all previously live in the mb41f window, now inside the
  initcall): ARAT (CPUID 0x80000007.EDX[9]) sentinel, LIVE ACPI HPET
  table + GAS space_id + base-range validation, LIVE general-cap
  comparators/period bounds, per-channel FSB_CAP candidates (any
  candidate = sentinel, since the golden shape is "of 0"), the three
  prints (hpet_select_clockevents tail / hpet_alloc MMIO+IRQ list /
  comparators+MHz), and the (mcfg & ENABLE)==0 counter-reset/enable
  register leg. Return: C's `if (!hpet_base.nr_clockevents) return 0`
  — the golden path (zero hpet clockevents on this family; the cpuhp
  tail is never reached, stays out of model).
* The acpi_parse_hpet L66 REPLAY in mb41f re-reads the same LIVE table
  (idempotent MMIO-free ACPI reads) since the initcall body no longer
  shares its locals.
* Gates updated: cells == 2, per-cell decode == expected fn IN ORDER,
  `calls + blacklisted == 2`; name_of covers both fns (the blacklist
  and WARN legs reach both names).
