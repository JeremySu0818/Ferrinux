# Exceptions register — non-Rust components

Per AGENTS.md: *"Assembly, linker scripts, build tooling, firmware blobs and
unavoidable external interfaces may remain in their appropriate formats;
inventory and justify each exception. Do not silently classify kernel logic
as an exception."*

Every component that is not Rust kernel logic must appear here with:
location, format, justification, size/scope, and review notes. This register
is part of the acceptance criteria.

## E-001 — x86_64 real-mode boot interface stubs (approved, minimal)

- **Location**: `arch/x86/boot/` (created: `setup.S` + `setup.ld`). Payload-side 32/64-bit mode-switch stubs: `rust/arch/x86/kernel/kernel-x86-64/src/main.rs`
  (`global_asm!`).
- **Format**: GNU-as syntax assembly (`.code16`/`.code32`/`.code64` blocks)
  for the setup block, assembled by binutils as invoked by `xtask`;
  payload mode-switch stubs use rustc `global_asm!` (LLVM integrated
  assembler, AT&T syntax via a leading `.att_syntax` directive — the
  toolchain dialect constraints are probe-verified in
  `tests/asm-syntax/`).
- **Scope (M-B.1)**: entry normalization at block+0x200 (segments/stack per
  loader contract), A20 enable port sequences, int 15h E820 invocation,
  setup_sig integrity check, bss zeroing (`rep stosl`), GDT load + CR0.PE +
  far jump, 32-bit flat landing, PAE/EFER.LME/CR0.PG long-mode switch,
  register handoff (%esi/%rsi = zeropage). Fixed sequences only; no
  open-ended logic. Fixed-sequence fallback cascades (e.g., A20 methods)
  mirror documented baseline behavior and are annotated line-by-line in the
  source.
- **Justification**:
  1. Stable rustc 1.99 has no 16-bit real-mode codegen; real mode is
     mandatory on the BIOS/SeaBIOS-linuxboot path (verified: QEMU `-kernel`
     rejects bare ELF without PVH note; PVH path is Xen-specific).
  2. These sequences are direct CPU/firmware interface code (port I/O, BIOS
     interrupt invocation, mode switches) — the "unavoidable external
     interfaces" category. The baseline itself splits this layer the same way
     (asm: header.S/pmjump.S/bioscall.S; logic: `-m16` C in main.c etc.).
  3. All substantive logic (zeropage finalization, e820 validation/merging,
     cmdline handling, console, MM, scheduling, ...) is Rust at 32/64-bit
     above the mode switch; no baseline object code is linked or transpiled.
- **Review notes**: each stub reviewed against the corresponding baseline
  behavior contract documented in `docs/design/x86-boot-slice.md`; sizes
  tracked per milestone; register updated when milestones land.
  M-B.1 (2026-12-17): stubs proven end-to-end under the fixed QEMU
  conditions (verdict RAN-TO-END; capture
  `tests/golden/ferrinux-mb1-boot.log`); component sizes in
  `dist/build-record-mb1.json`; debug record
  `docs/evidence/mb1-boot-debug-20261217/`.
  M-B.2 (2026-12-17): e820 collection corrected to the 20-byte packed
  uapi stride/width (baseline arch/x86/boot/memory.c:22/28) — the M-B.1
  24-byte form was self-consistent for our own reader but violated the
  ABI a kernel consumes (differential finding; see
  `docs/evidence/mb2-diff-20261217/README.md`). Capture
  `tests/golden/ferrinux-mb2-boot.log`; DIFF-PASS report
  `docs/evidence/mb2-diff-20261217/report.txt`.

## Inventory placeholders (to be filled as discovered)

- Firmware blobs: baseline `firmware/`-loaded blobs are *loaded by drivers*
  (not in-tree kernel logic); in-tree firmware-adjacent content inventoried
  via `docs/inventory/06-build-artifacts.md`. No Ferrinux exception yet.
- Linker scripts: baseline `.lds`/setup.ld equivalents — Ferrinux will use
  Rust-authored linker scripts (tooling category); registered when created.
- Build tooling: `tools/xtask` (Rust), inventory/test scripts (Python/shell —
  tooling category, not kernel logic).

## Status

| id | component | status |
|---|---|---|
| E-001 | x86_64 real-mode/PM/LME boot stubs | implemented; verified in QEMU boot (M-B.1, 2026-12-17) |