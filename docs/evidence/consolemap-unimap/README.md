# consolemap unimap core + default font load

Unit id `consolemap-unimap`. Image `23d1a59f…`
(`dist/build-record-consolemap-unimap.json`).

## What landed

`drivers/tty/consolemap.rs` + generated
`drivers/tty/defmap.rs` (pinned `conmakehash` output
from `cp437.uni`: 256 `dfont_unicount` + 303
`dfont_unitable` entries):

- `con_insert_unipair` (row 0xff init, sum accumulation)
- `con_release_unimap` / `con_do_clear_unimap`
  (refcount gate)
- `con_unify_unimap` (sum + deep-equality dedup)
- `con_set_default_unimap` (303-pair load + all-map
  inverse build)

## Verification

- Host cells (`drivers/tty/tests/consolemap_tests.rs`,
  6/6): insert/clear legs, default load spot checks,
  unify hit/miss.
- Matrix: `consolemap-unimap pass=20 fail=0 (of 20)`;
  workspace tests green; `drivers-tty` clippy-clean.

## Recorded absences

`con_unshare_unimap`, `con_copy_unimap`,
`con_allocate_new`, `load_font` / `set_font` /
`set_glyph` (PIO_FONTSET glyph-bitmap legs), the
`dflt` sharing fast path.
