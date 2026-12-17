# M-B.5c trim-primitives C-oracle differential — 2026-12-17

Evidence classes: **diff-pass** (host oracle leg). No kernel/payload code
changed in this unit (host-side tooling + tests only; the image remains
`7837d37b…973b`).

Completes the verification gap recorded at M-B.5c close-out: the e820
trim primitives (`range_update`/`range_remove`/`trim_bios_range`) had
unit tests + boot-derived golden checks (design §5.3 matrix) but no
C-oracle leg. This lands the recorded future work (design note §6):
`tools/oracle/e820/` extended with the real frozen trim fragments.

## What was extended

- **`generate_oracle.py`**: five new fragments — `e820_print_type`
  (e820.c:190-203), `__e820__range_update` (e820.c:475-541; TWO-LINE
  signature → `pre_lines=1` support with a loud declaration-continuation
  guard), `e820__range_update` wrapper (:543-546), `e820__range_remove`
  (:555-608), and `trim_bios_range` (**setup.c:753-774** — a second
  source file; per-item `"source"` provenance replaces the single
  `source_file` key). Preamble now provides `<limits.h>` (ULLONG_MAX for
  the overflow clamps e820.c:484/:560; the real kernel gets it via the
  linux/kernel.h → limits.h chain — bootparam-oracle pattern: the
  includer supplies the environment).
- **`oracle_main.c`**: three new scenario kinds (`updaterange`,
  `removerange`, `trim`); grammar `U`/`D` lines (sscanf extended to 5
  tokens; U requires 4 operands); harness stubs — `printk`/`KERN_DEBUG`
  no-op (the KERN_DEBUG traces at e820.c:488/:563 are not part of the
  observable table state; the pr_err table-full capture is unchanged),
  `max`/`min` macros, and `BIOS_BEGIN`/`BIOS_END` (types.h:96-97) +
  `PAGE_SIZE` (x86 PAGE_SHIFT via CONFIG_PAGE_SHIFT: arch/Kconfig:1393 +
  reference build `.config:872` + `autoconf.h:21` + vdso/page.h:13 →
  4096). Same values as `rust/e820/src/trim.rs`, each side pinned to its
  own citation.
- **`scenarios.txt`**: +16 scenarios (37 → 53): golden page-0 trim;
  page-0-not-RAM identity; BIOS-as-RAM split+remove; BIOS-already-
  RESERVED (filter path inside the composed trim); update branches
  (fully-covered / straddle / partial-head / partial-tail / no-match);
  sequential multi-U; overflow clamp (start+size wrap → ULLONG_MAX−start,
  e820.c:484-485); remove branches (fully-covered zeroing / type filter /
  straddle head+tail / BIOS range); sequential multi-D. Documented
  corpus discipline: the `__e820__range_add` table-full pr_err path is
  NOT exercised by trim kinds (headroom kept; the Rust side discards
  range_add's bool by the same documented invariant in trim.rs — a
  table-full scenario would diverge by construction and the differential
  is the guard).
- **`rust/e820/tests/e820_tests.rs`**: same grammar + execution arms.
  Entry-point equivalence: the C `e820__range_update`/`e820__range_remove`
  wrappers operate on the global `e820_table`; the Rust
  `range_update`/`range_remove` take the caller's table+nr — the same
  observable surface (the harness wires the global to the scenario
  table). `updaterange` R = decimal sum of the returned updated-byte
  counts (both sides). Golden page-0 sanity assertion added to the corpus
  test (page-0 RESERVED + low RAM [0x1000, 0x9fc00) present).

## Verdict of the recorded run

**DIFF-PASS: 928 dump lines identical (53 scenarios)** — the REAL
frozen e820.c trim fragments + the REAL setup.c `trim_bios_range`
composition vs the Rust mirror, byte-exact canonical dumps.

This empirically validates the append-during-iteration equivalence
argument (trim.rs module docs): the C loops iterate with a
re-evaluated `nr_entries` bound while `__e820__range_add` appends split
portions mid-loop; appended portions are re-visited but always skipped
(a `new_type` portion fails the type gate; an appended same-type tail at
`>= end` has no overlap — `final_start >= final_end`). The straddle /
partial / multi-op / wrap scenarios exercise exactly those paths against
the real code.

Artifacts: `oracle-run.log` (full pipeline), `oracle-dump.txt`,
`rust-dump.txt`, `provenance.json` (13 fragments; per-item source file +
line range + anchor + sha256).

## Not covered (tracked)

- Table-full drops DURING trim operations (discipline above; the
  table-full path itself is covered by the M-B.5a `rangeadd` scenarios).
- Boot-side re-verification: none needed — no kernel code changed.
