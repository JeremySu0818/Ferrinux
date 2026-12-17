# M-B.11c-c buddy ALLOCATION-path C-oracle

Differential experiment for the Ferrinux buddy-allocator allocation
chain (design `docs/design/x86-memory-slice.md` §3.10, M-B.11c): the
baseline **allocation path** (`get_page_from_freelist` → `rmqueue` →
the pcp/buddy workers → `__rmqueue` dispatch → smallest/claim/steal →
`expand`/`page_del_and_expand`/the block-move family → the watermark
family) executed over the hand-derived scenario corpus, with the Rust
side (`rust/buddy/tests/buddy_alloc_oracle_dump.rs`) required to
produce a byte-identical dump. This is the AUTHORITY for the M-B.11c-b
allocation core (the M-B.9c/B4-B8/M-B.11b precedent).

## Run

```sh
./run.sh            # generate → compile → run → Rust mirror → diff
```

Environment: `FERRINUX_REF_LINUX` (frozen tree root, default
`/home/jeremy/ferrinux-ref/linux`). Outputs land in `out/`:
`oracle_generated.c` + `provenance.json` (fragment extraction record),
`oracle-dump.txt`, `rust-dump.txt`, `diff.txt`.

## What is frozen vs harness

- **Frozen fragments** (89 functions — 54 free-chain (the buddy-free
  generator's list, reused via import — the layout-back family runs the
  boot free path first) + 35 alloc-chain — extracted verbatim by
  `generate_oracle.py` — anchor + brace-balance; every fragment's
  source line range + sha256 recorded in `out/provenance.json`): the
  mmzone.h zone-geometry/watermark inlines (`zone_end_pfn`/
  `wmark_pages`/`high_wmark_pages`/`zone_spans_pfn`), the
  page_alloc.h inlines (`free_area_empty`/`gfp_migratetype`), the gfp.h
  `gfp_zone`, and the page_alloc.c allocation chain (`order_to_pindex`/
  `pcp_allowed_order`, `move_to_free_list`/`del_page_from_free_list`/
  `get_page_from_free_area`, `expand`/`page_del_and_expand`,
  `__rmqueue_smallest`, `__move_freepages_block`/
  `prep_move_freepages_block`/`move_freepages_block`,
  `boost_watermark`, `should_try_claim_block`/`find_suitable_fallback`/
  `try_to_claim_block`/`__rmqueue_claim`/`__rmqueue_steal`/
  `__rmqueue`/`rmqueue_bulk`, `rmqueue_buddy`/`nr_pcp_alloc`/
  `__rmqueue_pcplist`/`rmqueue_pcplist`/`rmqueue`, the watermark family
  (`__zone_watermark_unusable_free`/`__zone_watermark_ok`/
  `zone_watermark_ok`/`zone_watermark_fast`). The IS_ENABLED uses are
  pinned against the reference `.config` (the alloc additions
  CONFIG_CMA/CONFIG_TRANSPARENT_HUGEPAGE — both unset).
- **Harness copies/stubs** (citations inline in `oracle_main.c`): the
  buddy-free harness environment carries over verbatim (its header
  enumerates each) + the ALLOC EXTENSION set (the gfp/GFP/ALLOC
  constants, the fallbacks/rmqueue_mode/zone_watermarks/zone_flags
  enums, `per_cpu_pages` + the D19 boot pageset, the bitops, the
  vmstat read, the cold-path stubs). `get_page_from_freelist`
  (:3829-4015) is NOT extracted — the harness copy implements the
  RECORDED boot reduction (design §3.10 :1484-1499): the zonelist walk
  over the populated zones DESCENDING (the build_zonerefs_node
  :5839-5855 order), `zone_idx <= highest_zoneidx`, the watermark gate
  IMPLEMENTED (the frozen watermark fragments run against the harness
  zone: watermarks 0 + lowmem_reserve 0 + nr_free_highatomic 0 —
  postcore init_per_zone_wmark_min :6855), rmqueue, the FIRST non-NULL.
  The observational equivalence with the reduction is recorded in the
  copy's citation (watermark-fail ⇒ no block of the requested order
  exists ⇒ rmqueue fails; the converse does not hold — fragmentation —
  both reduce to "advance to the next zone").

## Corpus + dump format

`scenarios.txt` grammar (the buddy-free grammar extended): `S <name>
alloc` / `R <base> <size>` / `B <addr> <size>` / `L <max_low_pfn>` /
`I <zone> <order> <mt> <pfn>...` (the synthetic-list family's initial
lists — head-first; the harness inserts list_add_tail so the given
order IS the list order) / `X <pfn>...` (the LRU-allocated marks —
M-B.11d-c: SetPageLRU via apply_x_marks; STREAM ORDER — the run
attaches to the NEXT Q, applied immediately before it; a trailing run
applies after the Q loop — the checks still run; loud checks: within
the modeled space, not Reserved, not PageBuddy (the LRU-page-not-free
invariant), not already PageLRU (the VM_BUG_ON_FOLIO(folio_test_lru)
analogue); no dump records — the effect is the Q outcomes) /
`Q <order> <gfp> <flags>` (the allocation requests). A scenario
carries EITHER I records (synthetic — D22 family 2) OR none
(layout-back — the boot free path runs, D22 family 1).

Dump records: `A` scenario / `Z` populated-zone spans / `F` the
non-empty free lists (list order head-first — the INITIAL state once,
then after EVERY allocation) / `Q` the request + the decoded
migratetype/highest_zoneidx / `R` the result (the satisfying zone +
pfn, or `- -` for NULL) / `T` the pre-alloc total pages. The
conservation invariants (Σ listed + Σ allocated == the pre-alloc
total; Σ vmstat == Σ listed) are checked after EVERY allocation inside
the oracle (loud abort on violation — design §3.10 D22 :1482-1483).

Every scenario is hand-derived FIRST (derivations pinned in the corpus
comments; the oracle cross-check is the authority).

## The page-state discipline (M-B.11c-c movable_pages=0 → M-B.11d-c lifted)

The M-B.11c-c corpus created NO LRU pages (the harness `PageLRU` stub
was false — the Rust mirror's prep_move assumption; the partial-claim
threshold scenarios counted `free_pages` only). **M-B.11d-c lifts this**
(the page-state table — design §3.10 M-B.11d refinement point 3): the
harness `PageLRU` is now the REAL flag read (`flags.f & BIT(PG_lru)` —
the PAGEFLAG pattern page-flags.h:552) and the `X` records set it (the
frozen prep_move :2048 counts them — `page_has_movable_ops` remains
FALSE: ALWAYS false in the slice — page-flags.h:1122-1126; ZSMALLOC/
MEMORY_HOTPLUG unset + the setters zsmalloc/balloon only). The A11-A15
family is the partial-claim threshold with a nonzero movable count —
the hardest fidelity point (design §3.10 :1529-1531): the A11/A12 and
A14/A15 PAIRS are single-variable differentials (identical list states
+ requests; the ONLY difference the LRU marks → the claim-vs-steal
divergence in the post-state's mt field), and A13 is the consumer-flow
shape (Q1 allocates → the X marks attach the just-allocated page +
fiat marks → Q2's claim threshold reads them). The pre-M-B.11d-c
scenarios (no X records) are behavior-neutral under the real PageLRU
read (fresh pages: flags.f = 0 — the memmap walk init). Within a
pageblock, the free pages live on a SINGLE mt's lists (the kernel's
free-path mt discipline — the corpus respects it; the alloc path's
move_to_free_list VM_WARN_ONCE is a harness no-op).

The harness/model check asymmetry (recorded in apply_x_marks): the
harness sees the memmap (Reserved) + the per-pfn flags (double-mark —
the VM_BUG_ON analogue); the model sees the lists (free coverage —
pfn_in_free_block) + the per-pageblock counter (capacity/pigeonhole —
a below-maximum duplicate is NOT detectable counter-only; the
differential is the backstop). A clean corpus passes both.

## Status

TEST-ONLY tooling (AGENTS.md implementation constraints — nothing here
enters the kernel build). The differential evidence class for the
buddy unit is recorded in design §3.10 D17 (no direct golden print;
oracle-level differential + the consumer units' boot DIFF-PASSes).

**M-B.11d-c state**: 17 scenarios (12 M-B.11c-c + 5 X-record) —
DIFF-PASS 176 dump lines identical (the frozen prep_move's PageLRU
count == the model's per-pageblock counter; the X stream semantics
identical both sides). Two first-pass hand-derivation slips were
caught by the mirror pins + corrected against the frozen source (the
M-B.9c/B4-B8 precedent — the recorded instances): (1) the mt encoding
(MIGRATE_UNMOVABLE=0 / MIGRATE_MOVABLE=1 / MIGRATE_RECLAIMABLE=2 —
the I records + the pins' F-record mt fields), (2) the expand form
(the frozen `page[size]` offset form :1737-1757 — page is the FIXED
block head; each iteration adds page[size] at the decremented order —
o2@100 → o1@102 + o0@101, NOT the advancing-pointer form).
