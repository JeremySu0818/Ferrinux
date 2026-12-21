# `%*pb` / `%*pbl` formatters (lib-bitmap-fmt)

Unit id `lib-bitmap-fmt`. Image `3c38f8bf…`
(`dist/build-record-lib-bitmap-fmt.json`).

## What landed

`bitmap_to_hex` / `bitmap_to_list` in
`lib/bitmap` (lib/vsprintf.c `bitmap_string`
/ `bitmap_list_string`): 32-bit hex chunks
from the top, zero-padded per chunk, and
comma-separated set ranges; truncation at
the buffer end, vsprintf style.

## Verification

- Host cells (`lib/bitmap/tests/word_ops.rs`, 7/7;
  crate total 18/18).
- Matrix: `lib-bitmap-fmt pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`bitmap_print_*_to_buf` offset/count window
handling, `number()` width/precision flags.
