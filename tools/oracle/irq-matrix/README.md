# F.7b irq_matrix differential oracle

Test-only tooling (AGENTS.md): this harness compiles the FROZEN
`kernel/irq/matrix.c` from the pinned reference tree and replays a
scenario corpus against it, producing a canonical state/event dump. The
Rust port (`rust/kernel/irq/matrix`, crate `irq-matrix`) replays the
SAME corpus and must produce a BYTE-IDENTICAL dump. Nothing here ever
enters the kernel build.

Baseline: `/home/jeremy/ferrinux-ref/linux`, Linux v7.3.9, commit
`d88db0afbbce` (see `out/provenance.json` for the exact frozen byte
span + hash of the extracted file, the config pins and the corpus
hashes).

## Pipeline (`./run.sh [out-dir]`)

1. `generate_oracle.py --ref <tree> --config <.config> --out <out>`
   * cuts `kernel/irq/matrix.c` whole-file minus its `#include` /
     `CREATE_TRACE_POINTS` lines and the trailing
     `#ifdef CONFIG_GENERIC_IRQ_DEBUGFS` block (which contains
     `irq_matrix_debug_show`) → `out/matrix_frozen.c` (478 of 519
     lines; span + sha256 recorded);
   * DERIVES the boot-replay corpus `out/boot_scenarios.txt` from
     `arch/x86/kernel/idt.c` (`def_idts`, `ia32_idt`, `apic_idts` with
     the reference `.config` resolving every `#ifdef`/`#if
     IS_ENABLED(...)` gate) plus `asm/irq_vectors.h` + `asm/trapnr.h`
     for the vector numbers, following the frozen call sequence of
     `arch_early_irq_init()` + `lapic_assign_system_vectors()`
     (vector.c:774-799, irqinit.c:107 — see the next section);
   * records `out/provenance.json`.
2. `gcc -std=gnu11 -O2 -Wall -Wextra` compiles ONE translation unit:
   `oracle_main.c` (host shim + corpus interpreter + dump writer),
   which `#include`s `out/matrix_frozen.c`. Zero warnings is part of
   the contract.
3. `out/corpus.txt` = generated boot replay + the checked-in
   `scenarios.txt` static families (state is CONTINUOUS across them).
4. The C oracle → `out/oracle-dump.txt`; the Rust port (env
   `FERRINUX_IRQ_MATRIX_CORPUS`/`FERRINUX_IRQ_MATRIX_DUMP`) →
   `out/rust-dump.txt`; 8 determinism repeats per side; byte diff.

## Status

**DIFF-PASS (2026-12-19)**: 280 dump lines byte-identical C vs Rust
across x8 determinism repeats each side on the derived corpus
(126 ops / 190 scenario lines); warn multiset gate green
(`expected-warns.txt` = the 4 distinct upstream reject sites).
The bitmap semantics cells additionally caught (and the library
fixed) a `BITMAP_LAST_WORD_MASK` off-by-one the corpus itself could
not reach — unit cells and the whole-file differential are comple-
mentary gates, both required.

## The boot replay (source-derived corpus geometry)

`arch_early_irq_init()` (vector.c:802-822) creates the matrix as
`irq_alloc_matrix(NR_VECTORS = 256, FIRST_EXTERNAL_VECTOR = 0x20,
FIRST_SYSTEM_VECTOR = 0xeb)` — and `FIRST_SYSTEM_VECTOR` resolves to
`POSTED_MSI_NOTIFICATION_VECTOR` (0xeb) exactly because
`CONFIG_X86_LOCAL_APIC` is set (asm/irq_vectors.h:106-113); otherwise
it is `NR_VECTORS` and the whole window moves. Then
`lapic_assign_system_vectors()`:

* `irq_matrix_assign_system(vector, false)` for every bit of the
  `system_vectors` bitmap — that bitmap is populated ONLY by
  `idt_setup_from_table(..., sys = true)` (idt.c:197-208), which runs
  for `def_idts` + `ia32_idt` (`idt_setup_traps`, idt.c:235-241) and
  `apic_idts` (`idt_setup_apic_and_irq_gates`, idt.c:293, i.e. BEFORE
  `lapic_assign_system_vectors()` at irqinit.c:107) plus the
  HYPER-V vectors (`CONFIG_HYPERV` is NOT set here). On the reference
  config this is exactly 32 vectors: `0x00-0x15` (minus the gaps),
  `0x80`, `0xec`, `0xf4`, `0xf6-0xff`. `CONFIG_KVM` is NOT set, so the
  `POSTED_INTR*` trio (0xf0-0xf2) is excluded; `CONFIG_AMD_MEM_ENCRYPT`
  is NOT set, so `X86_TRAP_VC` (0x2d) is not a system vector.
* `lapic_assign_legacy_vector(PIC_CASCADE_IR = 2, replace = false)`
  (vector.c:782) → `assign_system(ISA_IRQ_VECTOR(2) = 0x32)`; the
  cascade is therefore SYSTEM-marked and is skipped by the next loop.
* `irq_matrix_online()` for the boot CPU, then
  `irq_matrix_assign(ISA_IRQ_VECTOR(i))` for `i < nr_legacy_irqs()`,
  `i != 2` → 15 assigns at `0x30..0x3f` except `0x32`.
* The 15 ISA pin mappings of `setup_IO_APIC_irqs()` each go through
  `x86_vector_alloc_irqs()` → one `irq_matrix_reserve()` each (pin 2 /
  the cascade is rejected with `-EINVAL` at io_apic.c:977-978 and
  reserves nothing).
* `ia32_idt` (vector `0x80`) IS installed here because `ia32_enabled()`
  is `__ia32_enabled`, which is `!IS_ENABLED
  (CONFIG_IA32_EMULATION_DEFAULT_DISABLED)` (entry/syscall_32.c:63) —
  `CONFIG_IA32_EMULATION=y`, `..._DEFAULT_DISABLED` unset, and the only
  `ia32_disable()` call site is the AMD-mem-encrypt path
  (mm/mem_encrypt_amd.c:519), which is off. No CPU feature is involved.

Hand-checks of the resulting boot dump (the first `dump` record) that
must hold before any Rust diff is trusted: `systembits_inalloc = 2`
(only `0x32` and `0x80` of the 32 system vectors lie inside
`[0x20, 0xeb)`), `cpu0 avl = alloc_size(203) - managed(0) - 2 - 15
assigns = 186`, `total_allocated = 15`, and `AMAP = fffb000000000000`
(bits 48-63 minus bit 50, nothing yet in `0x20-0x2f`).

## The host shim (`oracle_main.c`)

`matrix.c` uses a small, closed API surface; the shim implements each
item against the FROZEN generic-C counterpart named in the source
comments — none of it is x86 policy, only generic machinery:

| shim | frozen authority |
| --- | --- |
| `bitmap_or` / `bitmap_andnot` / `bitmap_set` | `lib/bitmap.c:246`, `:268`, `:373` (whole words unmasked, `__bitmap_andnot`'s PARTIAL last word masked with `BITMAP_LAST_WORD_MASK`, `dst = src1 & ~src2` per `include/linux/bitmap.h:51`) |
| `find_first_bit` / `find_next_bit` / `find_next_zero_bit` | `include/linux/find.h:58`/`:177` semantics: the `nbits` bound is never exceeded by a returned index |
| `bitmap_find_next_zero_area` | `lib/bitmap.c:431` with `align_mask = 0` (the only form matrix.c uses) |
| `{test,set,clear,test_and_*}_bit` | `asm-generic/bitops` |
| `struct cpumask`, `for_each_cpu`, `cpumask_of`, `cpumask_empty` | ascending iteration bounded by `nr_cpumask_bits = nr_cpu_ids` (`include/linux/cpumask.h:380`) — `cpus N` in the corpus sets that bound |
| `__alloc_percpu` / `per_cpu_ptr` / `this_cpu_ptr` | one percpu object (the flex `struct cpumap`), unit stride = the ALLOCATED unit size (not `sizeof(*ptr)`, which would drop the flex array); `this_cpu` == cpu 0 |
| `kzalloc_flex` / `kfree` / `struct_size` | `include/linux/slab.h:1159`, `struct_size(p, m, n)` |
| `BUG_ON` / `WARN_ON_ONCE` / `pr_warn` | abort / stderr + the condition value (control flow identical; the once-flag affects only the print, never the flow) |
| `trace_irq_matrix_*` | no-ops (ftrace only) |

`WARN_ON_ONCE`/`pr_warn` text goes to stderr only and is NEVER part of
the compared dump; `run.sh` records the oracle's stderr and asserts the
trip set equals `expected-warns.txt`, so an accidental new trip fails
the gate while the deliberately-triggered upstream reject paths (the
last corpus family) stay accounted for.

## Corpus grammar (identical on both sides; decimals; masks = hex bits)

```
cpus N | alloc_matrix bits start end | assign_system V [replace=1]
online | offline | assign V | reserve | remove_reserved
reserve_managed MASK | remove_managed MASK
alloc RESERVED MASK | alloc_managed MASK | alloc_until_enospc RESERVED MASK
free V CPU [MANAGED] | available CPUDOWN | allocated CPUDOWN | reserved
dump
```

## Dump contract (the compared artifact)

```
EV <corpus-line> <op echo>[ -> <value>]
M online_maps=… global_available=… global_reserved=… systembits_inalloc=… total_allocated=…
SYSMAP <4x %016lx>
CPU <n> init=… online=… avl=… allocd=… man=… mana=…
AMAP <4x %016lx>
MMAP <4x %016lx>
```
per `dump` record, for every cpu below the corpus `cpus` bound. The
counters print as UNSIGNED, so the `cpudown` legs legitimately show the
`unsigned int` wrap (e.g. `available cpudown=1 -> 4294967115`) — the
Rust port must wrap (not clamp, not panic) exactly there.

## Recorded limits of this differential (never claimed broader)

* Multi-CPU state is only partly reachable from a host replay:
  `irq_matrix_online/offline/assign` act on `this_cpu_ptr()`, which is
  cpu 0 here, so only cpu 0 is ever onlined. Multi-CPU COVERAGE still
  happens through the mask-driven paths (`reserve_managed`,
  `remove_managed`, `alloc_managed`'s best-cpu selection over offline
  maps). Boot-fidelity: that is exactly the boot geometry the corpus
  replays (secondary CPUs come online after the era this corpus covers).
* The corpus legs assume the boot-geometry state produced by the boot
  replay; the families are ordered so that legs needing free vectors
  run before the exhaustion family, and the upstream reject paths
  (`assign` out-of-range / already marked, `free` out-of-range / not
  allocated, `-ENOSPC` returns, empty-mask `-EINVAL` returns) come last
  and must not move any state.
* The `CONFIG_GENERIC_IRQ_DEBUGFS` `irq_matrix_debug_show()` reporter is
  NOT compiled here (no seq_file); its Ferrinux obligation is tracked in
  `docs/inventory/08-functional-obligations.md`, not dropped.
* `trace_irq_matrix_*` argument evaluation is ftrace-only in upstream
  and has no state effect; not compared.
* `nr_legacy_irqs() == 16` and `CONFIG_X86_IO_APIC` pin the ISA part of
  the boot corpus (asserted by the generator).
