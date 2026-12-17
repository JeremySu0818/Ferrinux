# Exceptions register — non-Rust components

Per AGENTS.md: *"Assembly, linker scripts, build tooling, firmware blobs and
unavoidable external interfaces may remain in their appropriate formats;
inventory and justify each exception. Do not silently classify kernel logic
as an exception."*

Every component that is not Rust kernel logic must appear here with:
location, format, justification, size/scope, and review notes. This register
is part of the acceptance criteria.

## E-001 — x86_64 real-mode boot interface stubs (approved, minimal)

- **Location**: `rust/boot-x86_64/` (to be created; assembly source + linker
  script). Payload-side 32/64-bit mode-switch stubs: `rust/kernel-x86_64/`
  (inline asm via `global_asm!`).
- **Format**: GNU-as syntax assembly (`.code16`/`.code32`/`.code64` blocks),
  assembled by binutils as invoked by the Rust build tooling (`xtask`).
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

## Inventory placeholders (to be filled as discovered)

- Firmware blobs: baseline `firmware/`-loaded blobs are *loaded by drivers*
  (not in-tree kernel logic); in-tree firmware-adjacent content inventoried
  via `docs/inventory/06-build-artifacts.md`. No Ferrinux exception yet.
- Linker scripts: baseline `.lds`/setup.ld equivalents — Ferrinux will use
  Rust-authored linker scripts (tooling category); registered when created.
- Build tooling: `rust/xtask` (Rust), inventory/test scripts (Python/shell —
  tooling category, not kernel logic).

## Status

| id | component | status |
|---|---|---|
| E-001 | x86_64 real-mode/PM/LME boot stubs | approved (design), implementation pending |