# do_shrink_slab

Unit id `do-shrink`. Image `d16728b7…`
(`dist/build-record-do-shrink.json`).

## What landed

`mm/shrinker::do_shrink` (mm/shrinker.c:378-465):
deferred-counter exchange, seeks delta math, batch
scan loop with SHRINK_STOP, deferred re-arm cap.

## Verification

- Host cells (`mm/shrinker/tests/do_shrink_tests.rs`,
  4/4): empty/zero early return, batch + re-arm,
  SHRINK_STOP, seeks delta.
- Matrix: `do-shrink pass=20 fail=0 (of 20)`; workspace
  tests green. (Pre-existing doc-lint warnings in
  dependency crates e820/slub are untouched.)
