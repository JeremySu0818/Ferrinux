  **F.3d LANDED 2026-12-19**: the CONSUMER REWIRE — the object path
  becomes the PRODUCER and the counters become LIVE:
  (1) the mb11 allocator seeding walks the OBJECT free lists
  (per-cell, in the REAL intrusive-list order the F.3a oracle
  triangle pins) — the count free-model loses its seeding sink
  (Mb11SeedSink retired) and runs ONLY as the temporary equivalence
  witness (the D21 cell/Σ gates now verify the OBJECT-SEEDED
  allocator against result.counts; F.3e retires the witness);
  (2) the alloc-model pageblock seed reads the LIVE USEMAP
  (get_pageblock_migratetype — the C single-map state) gated
  per-pageblock against the count fold (usemap-vs-count);
  (3) the mem_init_print_info Memory: line (mm_init.c:2590-2594)
  now reads the live counters: available = K(nr_free_pages()) = the
  runtime owner's Σ-listed (the pinned account_freepages callers —
  :883/:971-1006/:7903 — pin that C's NR_FREE_PAGES counts the
  BUDDY LISTS ONLY: pcp adds/pops unaccounted, pcp→buddy accounts),
  reserved = K(physpages − totalram_pages()), total = the real
  region count; gates: object boot-fold equality (nr_free ==
  totalram — no bump-leg has run at this site) + nr_free ≤ totalram
  (a first smoke run CAUGHT the naive nr_free==Σ-listed expectation:
  the SLUB-era windows hold 21 pages at mem_init — in C nr_free <
  totalram there is the NORM, golden m4096 delta 1113 pages);
  (4) the F.1 initrd release performs the free_reserved_pages object
  legs (page_alloc.c:6543-6560: set_page_count(0) + ClearPageReserved
  per page — a new ObjError::NotReserved fail-loud + validate-then-
  mutate atomicity — + the adjust_managed_page_count fold: object-
  model managed_pages + totalram_pages += 1 per page, gated to grow
  by EXACTLY the released count; setup_per_zone_lowmem_reserve
  deferred with its first consumer, tracked; the list insert stays
  with the runtime owner per the D21 split, recorded). CHECK
  CONTRACT MIGRATION (AGENTS.md: historical log-only contracts move
  to the functional producers): tools/tests/check_meminfo.py check
  [5] had hard-required the pre-buddy §3.5 complement identity
  available+reserved==total on the replacement side — F.3d's live
  counters break it BY C SEMANTICS (the golden's own delta proves
  it), the matrix f3d-a run recorded the four expected failures;
  the contract migrated (docstring + code) to the buddy-era
  hard invariants (page-quantized figures, nr_free ≤ totalram,
  deltas reported for both sides; historical delta==0 evidence
  preserved in the archived f3*-a matrices). VERIFICATION: new host
  test free_reserved_pages_state_and_folds (state transitions, the
  folds, the NotReserved/misaligned/order-range fail-louds,
  no-partial-mutation atomicity); workspace 581/0; buddy clippy 0;
  payload clippy exactly the 8-baseline; matrix f3d-b 20/20 on
  image 81d7af10bd7132e536f4020399736f35ccd20256f336217cc9cda51d310fb56b
  (docs/evidence/f3d-live-counters-20261219/ — f3d-a kept as the
  check-migration trigger record). OBSERVABLE DELTA: ONLY the
  meminfo Memory: line ×4 geometries (available −92/−96K = the 21
  runtime-held pages + the 2-3 unaligned-edge pages the freed-range
  walk counts differently from the old phys−reserved∩mem formula;
  reserved +8/12K the mirror) — the golden gap NARROWS (our golden
  deltas 4452/5832…K vs our 92/96K — the remaining gap stays the
  tracked reservation-model undercount); reg boots byte-identical
  to f3c-a modulo the build stamp and the +1K text growth.
  **F.3e LANDED 2026-12-19**: the COUNT FREE-PATH RETIREMENT — the
  M-B.11b count model (BuddyFreeModel + the ListSink/NoopSink replay
  layering + boot_free_path_check + the D16 RANGE_INDEX_CAP
  positional index + the ffs64 transcription +
  panic_model_buddy_free_fail + the MB11_BUDDY_MODEL static ~37 KiB)
  is DELETED — the OBJECT PATH is the SOLE boot free (F.3d made it
  the producer; with the F.3c usemap the sole pageblock map there was
  no witness left to replace it). The gate re-anchors: (1) the
  build_all_zonelists mobility fold (page_alloc.c:6196-6199) moved
  verbatim into the NEW shared `buddy::mobility_disabled_from_present`
  (free.rs) — mb11 computes it from the mb9 zone geometry at the C
  position (after memmap_init, before memblock_free_all) and hands it
  to BOTH models (previously the count run's output field); (2) the
  object conservation gates compare the intrusive walks vs the LIVE
  free_area.nr_free counters + Σ-listed vs the live NR_FREE_PAGES +
  Σ per-zone managed == totalram (was: walks vs result.counts, Σ vs
  total_freed, managed vs result.managed — the witness). COUNTER
  SEMANTICS RE-LEARNED THE HARD WAY: the FIRST re-anchor compared
  the PER-(zone,order,mt) walk lengths vs nr_free — matrix f3e-a
  HALTED at `buddy-object gate cell (0,0,1) observed 0 expected 1`
  (the gate working as designed); the frozen tree re-derivation
  (__add_to_free_list :822 `area->nr_free++` with area =
  &zone->free_area[order] — only the free_list subscript takes the
  mt; __del_page_from_free_list :873 the mirror) pins nr_free as the
  PER-(ZONE,ORDER) Σ-mt counter — both cell gates fixed to Σ_MT (the
  sentinel prints mt == MIGRATE_TYPES as the aggregate marker)
  BEFORE any commit; f3e-a (12/20) kept as the trigger record,
  f3e-b the final gate; (3) the
  alloc-model D21 handoff gates compare the mirror's cell lengths vs
  the OBJECT's live cells (same re-anchor); (4) the usemap-vs-count
  pageblock gate DELETED (the usemap IS C's single map — its state is
  gated by the object conservation walks that consume it). TEST
  MIGRATIONS (contract moves, no weakening): buddy_free_tests.rs (8
  count pins) + buddy_free_oracle_dump.rs (the count dump leg)
  deleted WITH the model — their byte-exactness contract was carried
  forward by the F.3a/F.3b obj↔C triangle, which RE-EARNED the free
  corpus THIS UNIT (buddy-free run.sh is now the TWO-WAY oracle ↔
  object diff); the object-vs-count corpus test migrated 1:1 to
  object_free_corpus (same 7 shapes — now asserting the OBJECT's own
  state coherence: per-cell walk lengths == nr_free, no in-list
  repeats, listed == nr_free == totalram == freed, Σ managed ==
  freed); the buddy-alloc oracle dump's layout-back seeding
  re-anchored from the count ListSink replay to the OBJECT model
  (its own independent sparse fixture — the deliberate leg-
  duplication pattern) — RE-EARNED byte-exact against the alloc
  oracle THIS UNIT (the object-seeded lists reproduce the C boot-free
  list order for every alloc scenario, as the F.3d payload seeding
  does). lib.rs exports trimmed (RANGE_INDEX_CAP orphaned, deleted);
  stale ListSink/count-precedent doc comments migrated across
  alloc.rs/obj tests/main.rs. VERIFICATION: buddy lib clippy 0;
  payload clippy exactly the 8-baseline; e820/bootparam baselines
  unchanged; workspace 572/0 (−9 = exactly the two retired count-
  model test files: 8 pins + 1 dump; the corpus test migrated 1:1);
  buddy-free oracle DIFF-PASS (oracle == object, 558 lines);
  buddy-alloc oracle DIFF-PASS (260 lines); matrix f3e-b 20/20 on
  image 7d8527b4d4f871ee3fb44b9eb7718b2f2e40406a1a6d7024232087bbc01efdf1
  (reg boots byte-identical to f3d-b; the ONLY flag delta is the
  Memory: line class: bss −38K = the retired static, code −5K,
  reserved −44K/available +44K exactly ×4 = the released image
  reservation pages — the busy-managed delta stays the 21-page F.3d
  contract; matrix-f3e-a kept as the counter-semantics trigger
  record) — docs/evidence/f3e-count-retirement-20261219/.
