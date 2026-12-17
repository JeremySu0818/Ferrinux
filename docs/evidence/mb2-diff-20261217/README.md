# M-B.2 differential run — 2026-12-17

First **diff-pass** evidence for the Ferrinux replacement: baseline-observable
early-boot facts compared against the golden capture under verified-equivalent
conditions.

## What was compared

| side | capture | conditions |
|---|---|---|
| golden (baseline v7.3.9 defconfig bzImage) | `tests/golden/reference-defconfig-boot.log` (+ `.meta`) | q35/qemu64/2048M/4smp, `-initrd`, append `console=ttyS0 panic=-1`, QEMU 11.1.4 |
| replacement (M-B.2 image sha256 `0b386bf8c4ed8a681f4731c398c5e8a8f6dacf34625f49f0bba21842838ac98f`, record `rust/dist/build-record-mb2.json`) | `tests/golden/ferrinux-mb2-boot.log` (+ `.meta`) | **identical conditions** (harness defaults + `--append "console=ttyS0 panic=-1"` to match the golden; the golden has no `quiet`) |

Tool: `tools/tests/compare_boot.py` (checks: conditions equivalence from the
`.meta` files; command-line echo; e820 entry count/start/end/type; gap
sequences derived with baseline `e820__print_table` semantics — arch/x86/
kernel/e820.c; type names normalized via the baseline naming table
e820.c:190-203). `--self-test` re-validates the parser against the real
golden block plus three defect injections (truncated 64-bit size, wrong
type, cmdline mismatch) — all caught.

## Verdict

`report.txt` (tool output, verbatim): **DIFF-PASS** — conditions 7/7,
cmdline identical, 9/9 e820 entries (start/end-inclusive/type) identical,
5/5 gap ranges identical.

## Defects found by this differential work and fixed in M-B.2

1. **e820 ABI stride** (`rust/boot-x86_64/setup.S`): M-B.1 collected the
   int-15h e820 map with descriptor width 24 and a 24-byte copy stride.
   Self-consistent for our own reader, but the zeropage `e820_table` is a
   **20-byte packed** uapi array (bootparam.h:159, table region
   0x2d0..0xcd0 = 128×20; e820.c `BUILD_BUG_ON(sizeof != 20)`); the
   baseline's own collector uses `sizeof(struct boot_e820_entry)` = 20
   (arch/x86/boot/memory.c:22, `*desc++ = buf` at :28). A baseline kernel
   consuming the M-B.1 zeropage would have read garbage from entry 1 on.
   Fixed to width/stride 20; the diff run confirms all 9 entries now land
   at ABI-correct positions (entry 8's 0x300000000 size included).
2. **64-bit size truncation in output** (`rust/kernel-x86-64/src/main.rs`):
   the payload's 8-digit hex mask printed the top entry's size
   0x300000000 as 0x00000000 (M-B.1 capture `tests/golden/
   ferrinux-mb1-boot.log` line `e820[8] ... size=0x00000000`). Fixed to
   full 64-bit width; the zeropage data itself was always correct.

Both defects were invisible to single-side testing (the M-B.1 capture
"matched" only because writer and reader shared the same wrong stride) —
exactly the failure class the differential contract exists to catch.

## Scope notes (what this diff-pass does NOT claim)

- Only the compared observables: command-line echo + e820 map recognition.
  The baseline's full boot output (console protocol, memory summary, driver
  probes, init handoff) is not yet comparable — M-B.3 (early console) and
  later milestones.
- The e820 comparison covers the raw firmware map as printed by
  `e820__print_table`; the baseline's sanitize/merge pipeline
  (`e820__update_table`) is identity for this capture (golden gaps/mem
  lines map 1:1 to the raw entries) and full pipeline parity lands with
  the memory slice (M-B.5).
- Single QEMU version/machine configuration; other conditions remain
  unverified (status-map `unverified` discipline applies).