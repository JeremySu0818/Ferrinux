# M-B.5a e820 oracle differential — 2026-12-17

Evidence for the e820 processing crate (`rust/e820/`, M-B.5a): the
**C-oracle differential** leg of the dual-oracle verification strategy
(design note `docs/design/x86-memory-slice.md` §4/§5).

## What this directory is

`run.sh` orchestrates the differential:

1. **Generate** — `generate_oracle.py` extracts the baseline fragments
   from the FROZEN reference tree
   (`/home/jeremy/ferrinux-ref/linux`, v7.3.9 `d88db0afbbce`, read-only)
   by unique-anchor + brace-balanced matching:
   `__e820__range_add` (e820.c:165-183), `e820__range_add` (:185-188),
   `cpcompare` (:309-324), `e820_type_mergeable` (:329-342),
   `e820__update_table` (:344-442), `append_e820_table` (:449-473),
   `e820__memory_setup_default` (:1234-1265), plus the `change_member`
   struct + `__initdata` statics block (:297-307). Every fragment is
   recorded in `out/provenance.json` (source line range + sha256 of the
   extracted text). The tree is never modified; extraction reads only.
2. **Compile** — the UNMODIFIED frozen `lib/sort.c` + the generated
   fragments + `oracle_main.c` (scenario runner) against minimal stub
   headers (`stub/linux/{types,export,sort,sched}.h`; the sort-callback
   typedefs are verbatim from the frozen `include/linux/types.h:273-277`,
   the sort.h declarations mirror the real `include/linux/sort.h:17-40`).
   `-Wno-format` is harness-only: the kernel's `%llx`-with-u64 is
   LP64-equivalent on host but glibc's format checker complains; the
   extracted code is unmodified.
3. **Run both sides over the SAME corpus** — `scenarios.txt` (37
   scenarios) is shared: the oracle (real baseline C + real lib/sort.c)
   and the Rust tests (`rust/e820/tests/e820_tests.rs`, via
   `FERRINUX_E820_DUMP`) each emit a canonical dump.
4. **Diff** — `out/oracle-dump.txt` vs `out/rust-dump.txt`.

## Verdict of the recorded run

**DIFF-PASS: 842 dump lines identical** (all 37 scenarios): append
(ok/ENOENT/EINVAL classes + captured pr_err table-full messages), update
(done/skipped + sanitized tables), setup (who labels BIOS-e820/BIOS-88/
BIOS-e801 + full pipeline), rangeadd (table-full drops + message
formatting). Scenario coverage: QEMU real map (identity sanitize),
unsorted maps, overlaps (all type pairs, three-way max-wins, full
coverage), adjacent merges + PRAM/SOFT_RESERVED no-merge, zero-size
entries, 64-bit overflow (append -EINVAL partial / update skip),
same-address change-point ties (cpcompare end>start ordering),
bounds-break truncation (320-entry staircase), table-full message
widths (1..16 digits), fallback comparison combinations, nr overrides.

## Finding recorded during this unit: glibc-vs-kernel printf divergence

The FIRST differential run caught a real divergence — on the oracle
side, not the Rust side:

- For **value zero**, glibc printf (used by the oracle's pr_err stub)
  omits the `0x` prefix under `%#`; the KERNEL printf emits it:
  `lib/vsprintf.c number()` — `need_pfx = (SPECIAL && base != 10)`
  (:466), base-16 prefix output is UNCONDITIONAL (:535-543; `is_zero`
  only suppresses the OCTAL prefix), field_width -= 2 for the prefix
  (:490-495) regardless of value.
- The kernel is the specification. The Rust formatter
  (`rust/e820/src/append.rs format_table_full`) mirrors the KERNEL
  (`0x00000000` for zero); the Rust-only literal test
  (`table_full_message_literals`) pins the behavior, hand-computed from
  vsprintf.c.
- Resolution: the scenario corpus avoids the zero-value edge (0x2
  exercises the same 8-digit padding path); all NON-zero values agreed
  byte-identically between glibc and the kernel in the first run
  (messages 2-7 of rangeadd-msg-widths). The divergence is documented
  in `scenarios.txt` (not normalized away).
- General lesson recorded: glibc printf is a PROXY for the kernel
  printf; edge-case agreement must be verified per-conversion, and the
  kernel's vsprintf is the authority when they diverge.

## Not covered here (tracked elsewhere)

- The QEMU-map golden differential's BOOT-side leg: the payload
  integration + golden capture comparison (M-B.3 protocol regression
  gate) — see `docs/evidence/` for the M-B.5a boot evidence.
- Multi-config memory-map variation (`-m` runs) — design note §5.3;
  scheduled with the M-B.5 series evidence.
- The sanitize_boot_params differential (M-B.5b, real
  `bootparam_utils.h` as oracle) — next sub-unit.