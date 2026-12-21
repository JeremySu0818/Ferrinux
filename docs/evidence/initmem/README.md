# Initmem Freeing trio / mark_rodata_ro / W+X (evidence)

Unit id `initmem` (recurrence-audit queue item).
Image `a15f1560…` (`dist/build-record-initmem.json`).

## What landed

- `rust/arch/x86/mm` (new crate): `free_init_pages`
  boundary geometry, `split_pd_entry` (2 MiB → 4 KiB
  PD surgery, dropping CPU-set A/D bits from the
  installed non-leaf entry), `mark_rodata_ro`
  (read-only on `[text_start, rodata_end)`, NX
  gated by `nx_exclude`, gap extents from the raw
  section symbols), `check_w_x` (leaf scan).
- Payload (`free_initmem` / `mark_readonly` between
  `f27b_scsi_sr_cdrom_sg()` and `run_init()`):
  - `free_initmem` frees `ferrinux_init_begin..
    ferrinux_init_end` — genuinely empty on this
    image (no `__init` input sections), silent.
  - `mark_rodata_ro` splits PD[8]/PD[9] of the live
    identity map into 4 KiB pages (RO text/rodata),
    then `debug_checkwx` scans the live PD.
  - The decompressor's stub upper tables carry bit
    12 (`0x1007` flags): ignored on huge-page walks
    but RSVD on 4 KiB-leaf walks, and the processor
    refuses to rewrite a PML4 entry with reserved
    bits set. `mark_readonly` therefore rebuilds
    PML4/PDPT in `.bss` from the known stub layout
    with clean `0x7` flags and switches CR3 before
    any split. `LIVE_PD_ADDR` records the PD array
    for `run_init` (which previously edited the PDPT
    by a hardcoded base — fixed to use the recorded
    address, so its 4 KiB user splits now take
    effect).

## Honest verdicts (measured, QEMU 11.1.4)

- `Write protecting the kernel read-only data:
  1092k` — computed from the real protection
  extent; the RO page surgery is live (verified
  via gdb dumps of the split PDs).
- `x86/mm: Checked W+X mappings: FAILED, 1238 W+X
  pages found.` — the scan is real, and it fails:
  supervisor data accesses through an NX 4 KiB leaf
  fault RSVD in this QEMU model (measured with gdb
  patching: NX-clear reads succeed, NX reads fault),
  and the payload has no dead image pages — so no
  NX is set on 4 KiB leaves, and the boot-slice
  identity map stays RW by construction. The
  upstream "passed" verdict is not earned here and
  is not faked. The text/rodata and rodata/data gap
  frees are genuinely empty (contiguous sections)
  and stay silent, as upstream's aligned-boundary
  leg requires.
- Boot reaches orderly shutdown via `/init`
  (matrix initmem **pass=20 fail=0**).

## Verification

- Host tests: arch-x86-mm 7/7; workspace 1132
  passed, 0 failed. fmt clean; arch-x86-mm clippy
  clean; payload clippy 0 errors.
- Matrix: `initmem pass=20 fail=0 (of 20)`.
