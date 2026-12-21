# `bitmap_parse` hex form (lib-bitmap-parse)

Unit id `lib-bitmap-parse`. Image `d108a054…`
(`dist/build-record-lib-bitmap-parse.json`).

## What landed

`bitmap_parse()` in `lib/bitmap`
(lib/bitmap-str.c:454): right-to-left 32-bit
hex chunks, comma/whitespace separators,
empty regions skipped, `'\n'` termination,
`buflen` bound; chunk overflow → `-EOVERFLOW`,
illegal character → `-EINVAL`, excess chunks
or bits above `nbits` → `-EOVERFLOW`.

## Verification

- Host cells (`lib/bitmap/tests/word_ops.rs`, 6/6;
  crate total 17/17).
- Matrix: `lib-bitmap-parse pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`bitmap_parse_user` wrapper, `%*pb` / `%*pbl`
formatters (`bitmap_print_*_to_buf`).
