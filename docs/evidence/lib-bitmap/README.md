# Bitmap word ops + `bitmap_parselist` (lib-bitmap)

Unit id `lib-bitmap`. Image `869d52cd…`
(`dist/build-record-lib-bitmap.json`).

## What landed

In `lib/bitmap`:

- `bitmap_and` / `bitmap_xor` (partial-last-
  word masking exactly as upstream),
  `bitmap_zero` / `bitmap_fill` / `bitmap_clear`,
  `bitmap_weight` / `bitmap_empty` / `bitmap_full`.
- `bitmap_from_arr32` / `bitmap_to_arr32`
  (the `BITS_PER_LONG == 64` variants, with
  tail-bit clearing).
- `bitmap_parselist` (lib/bitmap-str.c):
  ranges, `range:off/group`, `all`, `N`;
  `-EINVAL` / `-ERANGE` / `-EOVERFLOW` gates.

## Verification

- Host cells (`lib/bitmap/tests/word_ops.rs`, 5/5;
  crate total 16/16).
- Matrix: `lib-bitmap pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`bitmap_parse` (hex form), `bitmap_parselist`
user-buffer wrapper, `bitmap_print_*_to_buf`
formatters, `__bitmap_replace` / `bitmap_shift_*`.
