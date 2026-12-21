# shrinker_put / try_get / shrinker_free

Unit id `shrinker-free`. Image `ffb4c2cc…`
(`dist/build-record-shrinker-free.json`).

## What landed

`mm/shrinker::free` (mm/shrinker.c:660-686, 774-825):
refcount put/try_get with completion on zero,
`shrinker_free` drain → unlink → clear REGISTERED →
RCU free (WaitBlocked on outstanding refs).

## Verification

- Host cells (`mm/shrinker/tests/free_tests.rs`, 5/5):
  put completion, try_get gate, registered/unregistered
  free, wait-blocked.
- Matrix: `shrinker-free pass=20 fail=0 (of 20)`;
  workspace tests green.
