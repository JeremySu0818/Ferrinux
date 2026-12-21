# `bitmap_shift_left` / `bitmap_shift_right` (lib-bitmap-shift)

Unit id `lib-bitmap-shift`. Image `b65af673…`
(`dist/build-record-lib-bitmap-shift.json`).

## What landed

`bitmap_shift_right` / `bitmap_shift_left` in
`lib/bitmap` (lib/bitmap.c:93 / :138): word
offset + remainder carry, top-word masking
on the right shift, zeroing of vacated words,
shifts at or beyond `nbits` zero the result.

## Verification

- Host cells (`lib/bitmap/tests/word_ops.rs`, 8/8;
  crate total 19/19).
- Matrix: `lib-bitmap-shift pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`__bitmap_replace`, `bitmap_shift_*` aliasing
(`dst == src` is unsupported upstream too).
