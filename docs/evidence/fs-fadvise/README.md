# `generic_fadvise` (fs-fadvise)

Unit id `fs-fadvise`. Image `03b64e24…`
(`dist/build-record-fs-fadvise.json`).

## What landed

`fs-core::fadvise::generic_fadvise`
(mm/fadvise.c:30): FIFO → `-ESPIPE`,
negative offset/len → `-EINVAL`, unknown
advice → `-EINVAL`; `NORMAL`/`SEQUENTIAL`
reset `f_mode` and set `ra_pages` (×2 for
sequential), `RANDOM`/`NOREUSE` set their
`FMODE_*` bits; DAX/noop-bdi accepts and
ignores known advice.

## Verification

- Host cells (`fs/core/tests/fadvise.rs`, 2/2).
- Matrix: `fs-fadvise pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`POSIX_FADV_WILLNEED` / `DONTNEED`
page-cache legs (`force_page_cache_readahead`
/ `invalidate_mapping_pages`), `f_op->fadvise`
dispatch, `ksys_fadvise64_64` fd lookup.
