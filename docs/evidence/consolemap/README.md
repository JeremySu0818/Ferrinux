# consolemap translation maps + uni_pagedict

Unit id `consolemap`. Image `a0958713…`
(`dist/build-record-consolemap.json`).

## What landed

`drivers/tty/consolemap.rs` (consolemap.c): the four
default translation tables (extracted verbatim from the
pinned source into `translations.rs`), `UniPagedict`
(32×32×64 with presence masks), `conv_uni_to_pc`,
`set_inverse_transl`, `set_inverse_trans_unicode`,
`inverse_translate`, `set_translate`.

## Verification

- Host cells (`drivers/tty/tests/consolemap_tests.rs`,
  4/4): pinned table spot values, conv legs, USER
  inverse, pagedict collision order.
- Matrix: `consolemap pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` clippy-clean.

## Recorded absences

Font loading (`load_font`/`set_font`, `dfont_unicount`
population), `set_glyph`, `con_get_trans_old`,
`console_map_init`'s `dflt` allocation.
