# Design note: x86_64 boot slice (first Rust kernel milestone)

Status: DRAFT — grounded in baseline source analysis (v7.3.9) + harness
experiments. Refine before implementation starts.

## Goal

Produce a Ferrinux kernel image that is **loadable and bootable by the same
loaders under the same conditions as the baseline** (QEMU `-kernel`, and by
extension GRUB/BIOS/EFI paths), consuming the loader ABI identically, and
demonstrating early-boot observable behavior (console output, memory map,
command line) comparable to the reference under the fixed harness.

## Baseline evidence (all paths relative to reference tree @ d88db0afbbce)

### Loader ABI (must be reproduced byte-for-byte where observable)

- Boot protocol version advertised by baseline: **0x020f (2.15)** —
  `arch/x86/boot/header.S:257` (`.word 0x020f`).
- Setup header ("HdrS") at offset **0x1f1** inside `struct boot_params`
  (zeropage); magic `0x53726448` at 0x202; field table in
  `Documentation/arch/x86/boot.rst` ("The Real-Mode Kernel Header").
- `struct setup_header` packed layout: `arch/x86/include/uapi/asm/bootparam.h:38`.
- `struct boot_params` (zeropage) with documented offsets: screen_info 0x000,
  apm_bios_info 0x040, acpi_rsdp_addr 0x070, ext_ramdisk_image 0x0c0,
  efi_info 0x1c0, e820_entries 0x1e8, sentinel 0x1ef (0xff), hdr 0x1f1,
  e820_table 0x2d0 (128 entries max, `E820_MAX_ENTRIES_ZEROPAGE`),
  eddbuf 0xd00; total 0xeec+pad. (`bootparam.h:116-163`)
- `loadflags` / `xloadflags` bit definitions: `bootparam.h:12-27`
  (LOADED_HIGH, KASLR_FLAG, QUIET_FLAG, KEEP_SEGMENTS, CAN_USE_HEAP;
  XLF_KERNEL_64, XLF_CAN_BE_LOADED_ABOVE_4G, XLF_EFI_HANDOVER_32/64,
  XLF_EFI_KEXEC, XLF_5LEVEL, XLF_MEM_ENCRYPTION).
- kernel_info mechanism (protocol ≥2.15 primary feature-communication path):
  `arch/x86/boot/compressed/kernel_info.S`.
- Hardware subarch enum: `bootparam.h:204` (PC/LGUEST/XEN/INTEL_MID/CE4100).

### Entry flow (baseline)

1. `arch/x86/boot/header.S` — real-mode boot sector; loader checks at 0x1f1.
2. `arch/x86/boot/main.c` — protected-mode setup (cmdline fixups, A20, etc.).
3. `arch/x86/boot/compressed/head_64.S` — `startup_32` → long mode →
   decompress payload (`misc.c`; defconfig: `CONFIG_KERNEL_GZIP=y`) →
   jump to vmlinux `startup_64`.
4. `arch/x86/kernel/head_64.S` — `startup_64` → GDT/IDT → page tables →
   `common_startup_64` → `arch/x86/kernel/head64.c` `x86_64_start_kernel` →
   `start_kernel` (`init/main.c`).
5. defconfig also enables `CONFIG_EFI_STUB=y`, `CONFIG_RANDOMIZE_BASE=y`
   (KASLR) — recorded as in-scope-for-later milestones, not first slice.

### Harness experiment (2026-12-17)

- `qemu-system-x86_64 -kernel <bare ET_EXEC ELF>` → **"Error loading
  uncompressed kernel without PVH ELF Note"** (QEMU 11.1.4).
- ⇒ The Rust kernel image **must** carry a valid boot-protocol setup header
  (bzImage form) — or a PVH ELF note — to be loadable via `-kernel`.
  Full bzImage protocol is therefore the required first-slice target.

## Proposed milestones (dependency-ordered)

- **M-B.1 — boot sector + setup header (bzImage skeleton)**: Rust/asm hybrid
  producing an image QEMU loads: real-mode header (0x1f1 fields, 0x020f),
  setup code handing off to a 64-bit payload. Decision needed: real-mode
  code language (see open questions). Observable: image loads, passes loader
  sanity checks, reaches 64-bit payload.
- **M-B.2 — zeropage consumption**: parse `boot_params` exactly as baseline
  (sentinel handling, hdr fields, cmd_line_ptr/cmdline_size, e820_table,
  ramdisk fields); reproduce baseline-observable early behaviors:
  command line acceptance, e820 map recognition (print map like baseline's
  early memory reporting where observable).
- **M-B.3 — early console**: 16550 serial console at the same defaults the
  baseline uses under the harness (`console=ttyS0`); baseline's
  `early_serial_console`/`earlyprintk` semantics studied from
  `arch/x86/boot/compressed/early_serial_console.c` and
  `Documentation/arch/x86/earlyprintk.rst`.
- **M-B.4 — payload compression**: baseline defconfig uses gzip payload
  (`CONFIG_KERNEL_GZIP`). Options: implement decompressor in Rust (no
  external deps preferred) vs. store uncompressed payload for the first
  slice (protocol allows; `syssize` reflects actual size). Decision: first
  slice may use an uncompressed-but-protocol-valid payload ONLY if it does
  not change loader-observable behavior; recorded as a tracked deviation
  until resolved. (Loading behavior of GRUB/QEMU must be verified equal.)
- **M-B.5 — handoff to core kernel services**: page tables, GDT/IDT, early
  allocator — bridge into the memory-management slice (PLAN Phase 3.1).

## Open questions (resolve before/within implementation)

1. **Real-mode code language**: boot sector/setup is real-mode logic. Rust
   real-mode support exists (e.g. `rust-boot` style) but is unusual; baseline
   uses asm + 16-bit C. Mission allows assembly only as an *inventoried,
   justified exception* — kernel logic must be Rust. Options:
   (a) hand-written Rust real-mode (16-bit flat code generator, custom
   linker), (b) minimal asm trampoline justified in `docs/exceptions.md`
   with the logic in Rust. Decision required; prefer (a), fall back to (b)
   only with explicit justification + review note.
2. **KASLR / EFI stub / SEV-ES / TDX / PVH**: in baseline scope; deferred
   milestones (tracked in status-map), first slice targets BIOS/QEMU path.
   Deferral must be explicit, never silent.
3. **Version string policy**: replacement must preserve observable behavior
   including `uname` fields. Decision (recorded): advertise the baseline's
   version identity (7.3.9) unless mission guidance changes; "Ferrinux" is
   the project name, not a userspace-observable rename. Revisit if
   contradictory evidence appears.
4. **Decompressor dependency policy**: pure-Rust from scratch vs. minimal
   vendored crate (license compatibility check required per AGENTS.md).

## Verification plan for this slice

- Same fixed QEMU conditions as `tools/qemu/run_kernel.sh` (q35/qemu64/2G/4smp).
- Golden comparison points (reference vs replacement, same initramfs/append):
  loader acceptance, serial banner protocol, e820-derived memory reporting,
  cmdline echo behaviors that are observable early.
- Every mismatch → reproducible case + raw logs (`tests/logs/`, gitignored;
  curated goldens under `tests/golden/`).