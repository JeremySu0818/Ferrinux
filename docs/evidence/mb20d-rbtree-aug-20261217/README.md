# M-B.20d evidence — the rbtree-aug C-oracle differential (2026-12-17)

The rbtree slice's core + augmented layer (M-B.20b/c) verified against
the frozen baseline (v7.3.9 `d88db0afbbce`) by C-oracle differential:
`tools/oracle/rbtree-aug/` (design `docs/design/rbtree-slice.md` §6;
harness/corpus discipline in the tool's README.md).

## Result

**DIFF-PASS: 2136 dump lines identical** (run log: oracle-run.log —
gcc 16.2.1, cargo 1.99.1, ref tree d88db0afbbce). The C oracle (45
frozen fragments — provenance: oracle-provenance.json, sha256 per
fragment) and the Rust side (the rbtree crate primitives + the vmalloc
consumer-contract mirror; test `rbtree_oracle_dump`) produce
byte-identical dumps over the 9-scenario corpus (7 hand-derived + 2
LCG; scenarios.txt committed at tools/oracle/rbtree-aug/).

## Artifacts

- `oracle-dump.txt` / `rust-dump.txt` — the byte-compared dumps.
- `oracle-provenance.json` — the 45 fragment records (source + line
  range + anchor + sha256; the two occurrence selections recorded).
- `oracle_generated.c` — the generated fragment file (as compiled).
- `oracle-run.log` — the full run.sh log (toolchain + generate +
  compile + run + diff).

## Notes

- The hand-family derivations (worked-example a/b/c — vmalloc.c:1374-
  1400; case1-partial; case23-straight — the Case 2-skip tmp site
  :139; erase-splice; iteration-replace; erase-cases; empty-boundary)
  are recorded in tools/oracle/rbtree-aug/README.md; the C oracle
  matched every derivation.
- The LCG family mirrors the AT6c stream exactly (gen_corpus.py; seed
  0xA1D7_0001).
- Harness-side build-time defects (the WRITE_ONCE typeof-cast shape,
  the fragment dependency order, the struct order, the glibc
  __always_inline collision) — recorded in the tool README; the
  ALGORITHM transcriptions (M-B.20b/c, post the M-B.20c core fix)
  needed no change: the differential passed on the first full run.
- No payload impact (the rbtree crate is not yet linked into the
  kernel — the M-B.20f integration + the boot matrix ×8 gate the
  payload layering).