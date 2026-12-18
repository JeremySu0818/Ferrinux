# F.4c — buddy ALLOC-path oracle differential, OBJECT-model leg (2026-12-19)

Third leg of the established M-B.11c-c alloc differential
(`tools/oracle/buddy-alloc/`): the C oracle (frozen-fragment harness,
v7.3.9) vs the OBJECT-side alloc/free chain (`rust/mm/page_alloc/src/
objalloc.rs` F.4a + the runtime free `objfree.rs::free_page` F.4b) —
real page objects, real intrusive list walk dump order, real PG_lru
marks, shared `PcpState` machine for the P records.

## Verdict
- `oracle-run.log`: full pipeline (generate → compile → run → 2 Rust
  legs → 2 diffs). Reproducible:
  `bash tools/oracle/buddy-alloc/run.sh <outdir>`.
- **DIFF-PASS: 260 dump lines identical** (C oracle == count-model
  mirror — the historical leg, re-earned unchanged).
- **OBJ-DIFF-PASS: 260 dump lines identical** (C oracle == object
  model — NEW F.4c leg). `diff.txt`/`obj-diff.txt` are the (empty)
  diff artifacts.
- 23 scenarios: smallest-fit + expand insert orders; FULL + PARTIAL
  claims (incl. the block move); claim-threshold fail; multi-zone
  zonelist; zone-straddle guard; watermark-null; ALLOC_NOFRAGMENT
  gate; layout-back boot-path states; the LRU mark claim/steal pairs
  (real PG_lru on objects); the W/P runtime-free records (pcp commit/
  drain, head/tail insert branches, direct-path bypass, free_high).

## Key confirmations
- The F.4a corpus-seed COHERENCE CONVENTION (pageblock map := record
  mt at `oracle_seed_buddy_block`, where the C harness left it MOVABLE
  behind a stubbed VM_WARN guard) is EMPIRICALLY observable-neutral on
  this corpus: every map-read leg (fallback mt pick, free mt pick,
  claim movable walks) byte-matches C including the six scenarios with
  non-MOVABLE I records.
- The object model's list ORDER (intrusive `buddy_list` links,
  head-first walk) matches the C `list_for_each_entry` dump order on
  every alloc transition (del/expand/steal/claim-move re-inserts).
- The P records (count, lens_sum, free_count, flags, alloc_factor)
  match through the B1–B6 W-scenarios (the :3418 alloc-side halving +
  the commit/drain ledger).

## Files
- `provenance.json`: reference tree pin + extraction record
  (generate_oracle.py).
- `oracle-dump.txt` — the C oracle dump (authoritative).
- `rust-dump.txt` — count-model mirror (`buddy_alloc_oracle_dump.rs`).
- `obj-dump.txt` — object-model mirror
  (`buddy_obj_alloc_oracle_dump.rs`, parser deliberately duplicated for
  witness independence).
- `oracle-run.log` — second (archived) full pipeline run.

## Relation
- Gates at landing: buddy 148/148 (incl. the new dump leg + the F.4b
  unit cells), workspace green, clippy budgets held, boot matrix f4-b
  on the F.4a/F.4b/F.4c payload image (see PROGRESS.md F.4 entries).
- Retirement path (F.4d): the payload SLUB supplier/free re-anchor
  onto the object model retires the D21 count-model consumers; the
  count-model legs here remain as the historical triangle witness.
