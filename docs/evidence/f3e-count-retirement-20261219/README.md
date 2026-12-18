# F.3e — count free-path retirement: the object path is the sole boot free

**Date:** 2026-12-19 · **Unit:** F.3e (docs/inventory/08-functional-obligations.md)
**Tree:** pinned v7.3.9 `d88db0afbbce` (pinned ref unchanged) · **Image:** `sha256 7d8527b4d4f871ee3fb44b9eb7718b2f2e40406a1a6d7024232087bbc01efdf1` (builds are not byte-reproducible — every log here is from THIS build; the earlier `9b62468e…` build is superseded by the gate fix below — matrix-f3e-a logs are from IT)
**Toolchain:** rustc 1.99.1 (58cf8f9c3 2026-10-13) · QEMU q35 (unchanged harness)

## What landed

The M-B.11b COUNT free-path model was the last witness kept after
F.3d made the OBJECT path the producer of the boot free state. F.3e
deletes it: `BuddyFreeModel` (+ its impl: memmap mt walk, free walk,
pageblock fold, mobility field), the `ListSink`/`NoopSink` replay
layering, `BuddyFreeInput/Result/Error`, `boot_free_path_check`,
`RangeBlock`/`ffs64`/`RANGE_INDEX_CAP`, the
`panic_model_buddy_free_fail` sentinel and the `MB11_BUDDY_MODEL`
static (~37 KiB .bss) — in the crate AND the payload. What `free.rs`
keeps is what every path shares: the frozen constants, `ZoneSpans` +
`zone_spans`, `FreeRangeWalk` (the object path walks it where C's
`__free_memory_core` does) and `migratetype_is_mergeable`.

Gate re-anchors (all fail-loud, all at mb11):

1. **Mobility fold re-homed.** The `build_all_zonelists` gate
   (page_alloc.c:6196-6199) moved verbatim into the NEW shared
   `buddy::mobility_disabled_from_present(zone_present)` — mb11
   computes it from the mb9 zone geometry at the C position (after
   memmap_init, before memblock_free_all) and hands it to the object
   model AND the alloc model (previously it was the count run's
   output field).
2. **Object gates**: the per-(zone, order, mt) intrusive-walk lengths
   vs the LIVE `free_area.nr_free` cells; Σ-listed vs the live
   NR_FREE_PAGES; totalram vs freed; Σ per-zone managed == totalram
   (was: vs `result.counts` / `result.total_freed` /
   `result.managed` — the witness).
3. **D21 handoff gates**: the alloc-model mirror's cell lengths vs
   the OBJECT model's live cells (same re-anchor).
4. **usemap-vs-count gate DELETED** — the usemap IS C's single
   pageblock map (its state is gated by the object conservation
   walks that consume it; F.3d landed the usemap seeding).

## Gate-fix trigger (matrix-f3e-a kept as the record)

The first re-anchor compared the PER-(zone, order, mt) walk lengths
against `free_area[o].nr_free`. Matrix **f3e-a** (image 9b62468e…)
HALTED all four flag boots at `FERRINUX-PANIC-MODEL: buddy-object
gate cell (0,0,1) observed 0 expected 1` — 12/20 — the gate working
exactly as designed. The frozen-tree re-derivation
(`__add_to_free_list` :822 `area->nr_free++` where
`area = &zone->free_area[order]` — ONLY the `free_list[migratetype]`
subscript takes the mt; `__del_page_from_free_list` :873 the mirror)
pins nr_free as the PER-(ZONE,ORDER) Σ-mt counter (the host-side
migrated `object_free_corpus` test already asserted Σ-mt — the
payload gate was the outlier). Both cell gates fixed to Σ_MT (the
sentinels print mt == MIGRATE_TYPES as the aggregate marker) BEFORE
any commit; the reg boots were unaffected (the gate is post-Zonemap
in the silent region).

## Test + tooling contract migrations (no weakening)

- `buddy_free_tests.rs` (8 hand-derived count pins) +
  `buddy_free_oracle_dump.rs` (count dump leg) deleted WITH the
  model. Their byte-exactness contract is carried by the obj↔C
  triangle, which RE-EARNED the free corpus this unit
  (`oracle-buddy-free/`: DIFF-PASS oracle == object, **558 dump
  lines** — the same 558-line corpus the count era pinned).
  `tools/oracle/buddy-free/run.sh` is now the TWO-WAY diff.
- `differential_count_vs_object_corpus` migrated 1:1 (same 7 corpus
  shapes) to `object_free_corpus`: the OBJECT's own state coherence
  (per-cell walk lengths == `nr_free`, no in-list repeats, listed ==
  nr_free == totalram == freed, Σ managed == freed). The historical
  count-vs-object ordering evidence stays in git + the F.3b/F.3c
  bundles.
- `buddy_alloc_oracle_dump.rs` layout-back seeding re-anchored from
  the count ListSink replay to the OBJECT model over its own
  independent sparse fixture (deliberate leg duplication) —
  RE-EARNED byte-exact (`oracle-buddy-alloc/`: DIFF-PASS, **260
  dump lines**): the object-seeded lists reproduce the C oracle's
  boot-free list order for every allocation scenario.
- Stale doc-comment references migrated across alloc.rs,
  buddy_alloc_tests.rs, main.rs (F.3e wording notes preserved).

## Verification

- buddy lib clippy **0**; payload clippy exactly the **8**-baseline;
  e820 11 / bootparam 1 / decompress-gz 7 baselines untouched.
- Workspace **572/0** (−9 from 581 = exactly the two retired
  count-model files: 8 pins + 1 dump; the corpus test migrated 1:1).
- Oracle legs: buddy-free DIFF-PASS 558 lines; buddy-alloc DIFF-PASS
  260 lines (both `run.sh` outputs + `provenance.json` preserved in
  `oracle-buddy-free/` / `oracle-buddy-alloc/`).
- Boot matrix `matrix-f3e-b/`: **20/20** on image 7d8527b4…; reg
  boots byte-identical to f3d-b modulo the build stamp; the ONLY
  flag-boot delta is the meminfo Memory: line ×4 — bss 3186K→3148K
  (−38K: the retired ~37 KiB model static), kernel code 328K→323K
  (−5K: the deleted transcription), reserved −44K / available +44K
  EXACTLY on every geometry (11 pages of the image reservation —
  44K with the round-up — freed into the buddy: the §3.4
  image-specific class; the busy-managed delta vs total stays the
  21-page/84K F.3d contract).
