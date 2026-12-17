# M-B.20e evidence — the va-wrapper C-oracle differential (2026-12-17)

The vmap_area wrapper family (M-B.20e.1) verified against the frozen
baseline (v7.3.9 `d88db0afbbce`) by C-oracle differential:
`tools/oracle/va-wrapper/` (design `docs/design/rbtree-slice.md` §6;
harness/corpus discipline in the tool's README.md).

## Result

**DIFF-PASS: 670 dump lines identical** (run log: oracle-run.log —
gcc 16.2.1, cargo 1.99.1, ref d88db0afbbce). The C oracle (68 frozen
fragments — the rbtree core/augmented layer + the list.h inlines + the
vmalloc.c wrapper family + the MAX instantiation; provenance:
oracle-provenance.json, sha256 per fragment) and the Rust side (the
vmalloc crate's wrapper family; test `va_oracle_dump`) produce
byte-identical dumps over the 11-scenario corpus (9 hand-derived + 2
LCG; scenarios.txt committed at tools/oracle/va-wrapper/).

## Artifacts

- `oracle-dump.txt` / `rust-dump.txt` — the byte-compared dumps.
- `oracle-provenance.json` — the 68 fragment records (source + line
  range + anchor + sha256; the occurrence selections recorded).
- `oracle_generated.c` — the generated fragment file (as compiled).
- `oracle-run.log` — the full run.sh log (toolchain + generate +
  compile + run + diff).

## Notes

- The hand-family derivations (merge-backward/forward-only/both-sides,
  overlap-warn, unlink-flow, free-space-single/gaps/dirty,
  merge-chain — the id-lifecycle walk) are recorded in the tool
  README + the commit; the C oracle matched every derivation.
- The LCG family (A + I pairs — the predictable bump ids) exercises
  the overlap WARN path ×N in the randomized family (the W counters
  cumulative per scenario).
- The id spaces are identical by construction (the C pool bump + LIFO
  free stack ≡ the Rust VmapAreaState) — the dump's id columns compare
  directly.
- Harness-side bring-up bugs (rebuild_linked's rb_first start; the
  fragment dependency order; the harness-state-before-include; the
  ULONG_MAX declaration) — recorded in the tool README; the ALGORITHM
  transcriptions (M-B.20e.1) needed no change: the differential passed
  on the first full run.
- No payload impact (the payload integration + the boot matrix ×8 are
  M-B.20f — the layering residual trigger recorded).