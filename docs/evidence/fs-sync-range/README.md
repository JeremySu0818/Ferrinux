# `sync_file_range` (fs-sync-range)

Unit id `fs-sync-range`. Image `702e95f9…`
(`dist/build-record-fs-sync-range.json`).

## What landed

`fs-core::sync_range` (fs/sync.c:222):

- Flag mask (`VALID_FLAGS`), offset/endbyte
  validity (wrapping sum, negative and backwards
  ranges `-EINVAL`), `nbytes == 0` → `LLONG_MAX`
  else inclusive `endbyte - 1`, type gate
  (reg/blk/dir only, else `-ESPIPE`).
- Sequencing: `WAIT_BEFORE`, then `WRITE` choosing
  `filemap_fdatawrite_range` for the full
  `WRITE_AND_WAIT` combination else
  `filemap_flush_range`, then `WAIT_AFTER`;
  first error stops the sequence.

## Verification

- Host cells (`fs/core/tests/sync_range.rs`, 2/2):
  validation, sequencing order + inclusive ranges,
  EOF range, error stop.
- Matrix: `fs-sync-range pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Writeback legs (`file_fdatawait_range`,
`filemap_fdatawrite_range`, `filemap_flush_range`)
are caller seams; the 32-bit `pgoff_t` clamping
block is arch-absent (pinned baseline x86-64).
