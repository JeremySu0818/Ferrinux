# `MAP_32BIT` allocation (mm-map32bit)

Unit id `mm-map32bit`. Image `93760e97…`
(`dist/build-record-mm-map32bit.json`).

## What landed

`get_unmapped_area_32bit()` in the `mm/mmap`
crate (arch/x86/kernel/sys_x86_64.c
`find_start_end` / `__get_unmapped_area`):
bottom-up first-fit in `[0x40000000,
0x80000000)`, wired into `do_mmap` for
non-`MAP_FIXED` `MAP_32BIT` requests
(exhausted window → `-ENOMEM`).

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 17/17).
- Matrix: `mm-map32bit pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`PF_RANDOMIZE` randomization of the 32-bit
base (±0x02000000), `MAP_ABOVE4G` low-limit
handling, `mmap_address_hint_valid` check,
32-bit syscall path (`in_32bit_syscall`).
