# M-B.11c-c evidence — buddy allocation path (C oracle + Rust mirror)

Unit: **M-B.11c-c** (the allocation differential AUTHORITY for the
M-B.11c-b allocation core — design §3.10 D21/D22). Commit: M-B.11c-c
(c-1)+(c-2). Date: 2026-12-17.

No image/boot captures: the payload does NOT run allocation in M-B.11c
(design §3.10 D21 — "The PAYLOAD does NOT run allocation in M-B.11c";
the consumer units are M-B.11d: slab/vfs-caches). The evidence class is
the oracle-level differential + the workspace suite (the D17 pattern).

## Evidence table

| # | file | comparison | verdict |
|---|------|-----------|---------|
| 1 | `oracle-run.log` + `oracle-dump.txt` + `rust-dump.txt` + `diff.txt` (empty) + `provenance.json` | `tools/oracle/buddy-alloc/run.sh` — 89 frozen fragments (54 free-chain reused from the buddy-free generator + 35 alloc-chain — page_alloc.c/page_alloc.h/gfp.h/mmzone.h + the IS_ENABLED assertion pinned vs the reference .config) + the harness (the buddy-free copy + the ALLOC EXTENSION + the get_page_from_freelist boot-reduced walk copy); the C oracle vs the Rust mirror over the shared 12-scenario corpus (A/Z/F/Q/R/T records) | **DIFF-PASS — 136 dump lines identical, 12/12 scenarios**; the oracle's internal conservation invariants (Σ listed + Σ allocated == the pre-alloc total; Σ vmstat == Σ listed) pass after EVERY allocation (loud abort otherwise) |
| 2 | (workspace suite) | `cargo test -p buddy` — 84 tests: `buddy_alloc_tests` (74 hand-derived pins — the M-B.11c-b allocation core) + `buddy_alloc_oracle_dump` (the corpus dump mirror + the derivation pins) + `buddy_free_oracle_dump` (1 — the M-B.11b corpus mirror, UNCHANGED output after the lint-level loop fix) + `buddy_free_tests` (8) + the lib test (1); `no_std` (x86_64-unknown-none) compiles; clippy + `check --all-targets` warning-free for the buddy package | **PASS** |

## The 12 scenarios (hand-derived FIRST — derivations pinned in
scenarios.txt)

| scenario | family | exercises |
|---|---|---|
| alloc-syn-smallest-expand (A1) | synthetic | smallest-fit + the expand HEAD-insert order + the partial-claim threshold (U-onto-M 512 ≥ 256) |
| alloc-syn-steal (A2) | synthetic | the CLAIM NOCLAIM gate (should_try_claim_block(0, M) false) → the STEAL (no block move) |
| alloc-syn-claim-full (A3) | synthetic | the FULL claim branch (current_order 9 ≥ pageblock_order — the del uses block_type, the expand start_type) |
| alloc-syn-claim-partial (A4) | synthetic | the PARTIAL claim WITH the block move (__move_freepages_block 32 pages M→U + the post-move smallest) |
| alloc-syn-claim-threshold-fail (A5) | synthetic | the claim threshold FAIL (free 16 + alike 0 < 256 — M start) → the STEAL |
| alloc-syn-multizone (A6) | synthetic | the multi-zone zonelist (DMA32 first — __GFP_DMA32 highest DMA32; the DMA block stays) |
| alloc-syn-straddle-steal (A7) | synthetic | the zone-straddle guard (the DMA32 end 0x1387 — prep_move NULL → the claim NULL → the STEAL) |
| alloc-syn-null (A8) | synthetic | the watermark-fail path (the order-9 request with one o0 page → NULL; the reduced-walk equivalence) |
| alloc-syn-nofragment (A9) | synthetic | the ALLOC_NOFRAGMENT gate (the claim min_order 9 + the steal skip) → NULL |
| alloc-lay-b4-o9 (B-1) | layout-back | the boot free path's two o10 M blocks → the FULL claim (the o9 U half 0x1200 → list[9][U]) |
| alloc-lay-b4-expand (B-2) | layout-back | the smallest-fit + the order-10 expand cascade (the 10 lower-order M lists) |
| alloc-lay-b4-multi (B-3) | layout-back | the multi-Q state accumulation (the expand cascade + the o1 smallest-hit + the FULL claim with the mixed-mt o8/o9 lists) |

Both D22 corpus families covered: the synthetic-list family (A1-A9 —
the fragmentation patterns the boot free path does not produce) + the
layout-back family (B-1..B-3 — the buddy-free B4 layout: the REAL boot
free-list shapes).

## Key observations

- **The first-pass derivations held**: all 12 scenario dumps matched
  the hand derivations on the first oracle run (no derivation
  corrections needed — the M-B.11b first-pass slips (B4 T-arithmetic,
  B8 buddy-XOR) were caught the same way; the discipline works in BOTH
  directions).
- **The mobility gate shaped the corpus**: the 4MB layouts (A1) trip
  `page_group_by_mobility_disabled` (vm_total < 2048) — the movable
  requests decode to UNMOVABLE there; the steal/claim-mt scenarios use
  the 8MB layouts (vm_total 2048 ≥ 2048 → grouping on). Recorded in
  the corpus derivations.
- **The watermark-fail path (A8) is observationally equivalent to the
  reduced walk**: the harness walk copy IMPLEMENTS the frozen
  watermark fragments (zone_watermark_fast/__zone_watermark_ok/
  __zone_watermark_unusable_free against the harness zone: watermarks
  0 + lowmem_reserve 0 + nr_free_highatomic 0); the Rust model's
  reduced walk (rmqueue directly) produces the same outcome (the
  equivalence argument recorded in the harness citation: watermark-
  fail ⇒ no block of the requested order exists ⇒ rmqueue fails).
- **The harness lessons** (recorded in oracle_main.c): glibc
  sys/cdefs.h predefines `__always_inline` (the `#ifndef` guard's
  branch never taken — the fallthrough define moved outside); the
  scenario array is static (the I-record capacity × 64 scenarios
  overflows the 8MB stack).
- **The clippy correction**: the earlier per-piece "clippy zero
  warnings" verifications were a grep artifact (the clippy path line
  FOLLOWS the warning line — the grep looked for warnings AFTER the
  path). The real state: pre-existing buddy warnings (the doc
  continuations + the missing Default impls + the mirror loop
  indexing) — fixed here (the lib + both mirror files; the dump bytes
  unchanged — re-verified DIFF-PASS after the fixes).

## Reproduction

```sh
cd rust && cargo test -p buddy          # the unit pins + the dump mirrors
cd ..
bash tools/oracle/buddy-alloc/run.sh    # the differential (12 scenarios)
```

## Model design (design §3.10 D21/D22 — the recorded representation)

- The allocation representation: the per-(zone, order, mt) BLOCK LISTS
  (the D21 decision — __rmqueue_smallest removes a SPECIFIC head block
  + expand() splits it; the counts-only D16 free representation does
  not carry allocation). The Rust mirror uses the block lists
  (ALLOC_LIST_CAP=64 fixed capacity — the corpus discipline); the C
  oracle uses the per-page frozen structures (the D16 constraint —
  oracle-side freedom).
- The corpus: the synthetic allocation sequences (D22) — the request
  (order, gfp→migratetype, alloc_flags) → the result (the pfn or NULL)
  + the zone + the post-alloc free state; the conservation invariant
  extends: Σ listed + Σ allocated == the pre-alloc total (fail-loud).
- The D19 pcp pass-through: the boot pageset (high 0 < base_batch 1 →
  nr_pcp_alloc returns 1) — the C oracle runs the FROZEN pcp path
  (the real lists/count — transient per call: the refill pops the
  single page); the Rust model uses the transient buffer — the
  equivalence is the oracle cross-check's subject (the dump observes
  the free lists only — the pcp state nets zero per call).
