# VT text selection

Unit id `selection`. Image `d7dadbe3…`
(`dist/build-record-selection.json`).

## What landed

`drivers/tty/selection.rs` (selection.c + vt.c:733-813,
5056-5078): `screen_glyph` / `screen_glyph_unicode`,
`invert_screen` (fallback attr-invert body),
`complement_pos`, `inword`/`sel_loadlut`,
`vc_selection_store_chars`, `vc_do_selection`
(SELCHAR/SELWORD/SELLINE/SELPOINTER, extend/contract
highlight legs).

## Verification

- Host cells (`drivers/tty/tests/selection_tests.rs`,
  6/6): glyph read, char selection + clear, word
  expansion, line rounding, pointer, inword LUT.
- Matrix: `selection pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` clippy-clean.

## Recorded absences

`vc_uni_lines` unicode fast path, `do_update_region` /
`notify_update`, `set_selection_kernel` ioctl entry.
