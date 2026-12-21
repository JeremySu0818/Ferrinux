# `brk()` / `do_brk_flags` (mm-brk)

Unit id `mm-brk`. Image `78d6f9b7…`
(`dist/build-record-mm-brk.json`).

## What landed

`do_brk()` in the `mm/mmap` crate
(mm/mmap.c `brk()` + mm/vma.c `do_brk_flags`):

- Shrink: requires a VMA containing
  `PAGE_ALIGN(brk)`; unmaps `[newbrk, oldbrk)`
  via `do_munmap`, records the raw `brk`.
- Grow: next-VMA `stack_guard_gap` (256 pages)
  check, `map_count` limit, extend the VMA
  ending at the old brk or create a new
  anonymous data VMA (`VM_READ|VM_WRITE|MAY*`,
  `pgoff = base >> PAGE_SHIFT`).
- Failures return the previous brk unchanged.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 12/12).
- Matrix: `mm-brk pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`check_brk_limits` (`RLIMIT_DATA` / address
space limits), `may_expand_vm` accounting,
`mm_populate` on growth, `def_vma_flags` /
`VMA_ACCOUNT` / `VMA_LOCKED` bookkeeping,
`start_brk` / `brk` setup at `setup_arg_pages`.
