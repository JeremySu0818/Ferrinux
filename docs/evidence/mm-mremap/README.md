# `do_mremap` (mm-mremap)

Unit id `mm-mremap`. Image `66cde2fa…`
(`dist/build-record-mm-mremap.json`).

## What landed

`do_mremap()` in the `mm/mmap` crate
(mm/mremap.c:2022):

- `check_mremap_params` gates: unknown flags,
  unaligned `addr`, zero / over-`TASK_SIZE`
  `new_len`, `MREMAP_FIXED` without
  `MREMAP_MAYMOVE`, `MREMAP_DONTUNMAP` resize,
  no VMA at `addr`, `old_len` past the VMA end.
- Shrink (trim the end), grow in place when the
  next VMA leaves room, `MREMAP_MAYMOVE` without
  a hint falls back to a first-fit move, and
  `MREMAP_FIXED` moves to an explicit address
  (occupied target → `-EINVAL`).
- The source range is unmapped exactly via
  `do_munmap` after a move, unless
  `MREMAP_DONTUNMAP` leaves it intact; `vm_pgoff`
  is offset by the source position.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 8/8).
- Matrix: `mm-mremap pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`vrm_overlaps` target/source overlap rejection
beyond the occupied-target check, split-first
semantics for mid-VMA `addr` (head ranges are
kept merged), `mm_populate` on expand,
userfaultfd notification, page migration.
