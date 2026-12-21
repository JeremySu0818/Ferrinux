# `bitmap_replace` / `intersects` / `subset` (lib-bitmap-replace)

Unit id `lib-bitmap-replace`. Image `1f4b5d2c…`
(`dist/build-record-lib-bitmap-replace.json`).

## What landed

In `lib/bitmap`:

- `bitmap_replace` (`(old & ~mask) | (new & mask)`),
- `bitmap_intersects` / `bitmap_subset` with
  partial-last-word masking.

## Verification

- Host cells (`lib/bitmap/tests/word_ops.rs`, 9/9;
  crate total 20/20).
- Matrix: `lib-bitmap-replace pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

None for these three entry points.
