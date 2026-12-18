# F.3d — live counters: object-path seeding, the Memory: line, the release folds

**Date:** 2026-12-19 · **Unit:** F.3d (docs/inventory/08-functional-obligations.md)
**Tree:** pinned v7.3.9 `d88db0afbbce` (unchanged) · **Image:** `sha256 81d7af10bd7132e536f4020399736f35ccd20256f336217cc9cda51d310fb56b` (builds are not byte-reproducible — every log here is from THIS build)
**Toolchain:** rustc 1.99.1 (58cf8f9c3 2026-10-13) · QEMU q35 (unchanged harness)

## What landed

1. **Object-path seeding** (mb11): the allocator's runtime lists are
   seeded by walking the OBJECT free lists (per cell, in the REAL
   intrusive-list order pinned by the F.3a oracle triangle). The
   count free-model's `Mb11SeedSink` is retired; the count model runs
   with `NoopSink` as the temporary equivalence witness (the D21
   cell/Σ gates verify the OBJECT-seeded allocator against
   `result.counts` — the witness retires in F.3e).
2. **Usemap pageblock seeding**: the alloc-model pageblock mt seed
   reads the LIVE usemap (`get_pageblock_migratetype` over the
   per-section `pageblock_flags` — C's single shared map), gated
   per-pageblock against the count fold (`usemap-vs-count`).
3. **The Memory: line reads live counters** (mem_init_print_info,
   mm_init.c:2590-2594): available = K(nr_free_pages()) = the
   runtime owner's Σ-listed — the pinned `account_freepages` callers
   (page_alloc.c:883/:971-1006/:7903 vs the unaccounted pcp add/pop
   legs, `free_pcppages_bulk` accounting at buddy insert) pin that
   NR_FREE_PAGES counts the BUDDY LISTS ONLY. reserved = K(physpages
   − totalram_pages()) from the object fold. Gates: object boot-fold
   equality + `nr_free ≤ totalram`. The FIRST SMOKE RUN halted at
   `memline-free-vs-listed 1029417 vs 1029438` — the gate caught the
   wrong expectation: the SLUB-era windows legitimately hold 21
   pages at mem_init (in C `nr_free < totalram` there is the norm —
   golden m4096 delta 1113 pages). The semantics were re-derived
   from the pinned source and the gate fixed BEFORE any commit.
4. **F.1 initrd release — the free_reserved_pages object legs**
   (page_alloc.c:6543-6560): per-page `set_page_count(0)` +
   `ClearPageReserved` on the REAL struct pages (new
   `ObjError::NotReserved` fail-loud; validate-then-mutate so the
   halted boot never sees a partially released extent) + the
   `adjust_managed_page_count` folds (object `managed_pages` +
   `totalram_pages`), gated to grow by EXACTLY the released count.
   The list insert stays with the runtime owner (D21 split,
   recorded); `setup_per_zone_lowmem_reserve` deferred with its
   first consumer (tracked).

## Check contract migration (check_meminfo [5])

`matrix-f3d-a/` (image 81d7af10, OLD check): 16/20 — the four
check_meminfo FAILs `[5] replacement invariant broken: avail+res !=
total` are EXPECTED: the §3.5 pre-buddy model's complement identity
was hard-required on the replacement side, and F.3d's live counters
break it BY C SEMANTICS (the golden's own delta 4452K proves the
identity is golden-false). Per AGENTS.md the historical log-only
contract was MIGRATED, not weakened: [5] now hard-asserts the
buddy-era invariants (page-quantized figures, `nr_free ≤ totalram`)
and reports the busy-managed delta for BOTH sides; the pre-F.3d
delta==0 evidence stays in the archived f3*-a matrices.
`matrix-f3d-b/` (same image, migrated check): **20/20**.

## Verification

- Host tests: `free_reserved_pages_state_and_folds` (buddy_obj_tests,
  10/10 file) — transitions, folds, fail-loud legs, no-partial-
  mutation. Workspace **581/0**; buddy lib clippy 0; payload clippy
  exactly the 8-warning baseline.
- Matrix `matrix-f3d-b/` **20/20**; reg boots byte-identical to
  `matrix-f3c-a` (modulo the build stamp line).
- Meminfo deltas ×4 (vs f3c-a): the Memory: line only — available
  −92/−96/−96/−96 K, reserved +12/+12/+8/+8 K: the 21 held pages
  (84 K, uniform — the same SLUB-era windows) plus 2-3 unaligned
  edge pages the freed-range walk counts differently from the old
  phys−reserved∩mem formula. The golden gap narrows (golden deltas
  4452 K+ vs our 92-96 K).
