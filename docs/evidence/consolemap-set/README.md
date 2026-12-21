# con_set_unimap / unshare / copy

Unit id `consolemap-set`. Image `b2f68df4…`
(`dist/build-record-consolemap-set.json`).

## What landed

`drivers/tty/consolemap.rs`:
`con_unshare_unimap` (running-uni copy over empty
dirs/rows), `con_set_unimap` (insert + inverse
rebuild), `con_copy_unimap` (refcount sharing).

## Verification

- Host cells (`drivers/tty/tests/consolemap_tests.rs`,
  9/9): unshare entry preservation, set inserts,
  copy refcount + no-source refusal.
- Matrix: `consolemap-set pass=20 fail=0 (of 20)`;
  workspace tests green; `drivers-tty` clippy-clean.

## Recorded absences

`con_allocate_new` (allocation seam), the `dflt`
sharing fast path, `con_set_unimap`'s unify step
(callers use `con_unify_unimap`).
