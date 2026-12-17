# M-B.20e va-wrapper oracle differential — 2026-12-17

Evidence for the vmap_area wrapper family (M-B.20e.1, `rust/vmalloc/
src/lib.rs` — find_va_links/__link_va/__unlink_va/__merge_or_add/
insert_vmap_area_augment/vmap_init_free_space + the list model): the
**C-oracle differential** leg (design `docs/design/rbtree-slice.md`
§6; the rbtree-aug pattern extended — the extraction set grows to
list.h + vmalloc.c).

## What this directory is

`run.sh` orchestrates the differential:

1. **Generate** — `generate_oracle.py` extracts 68 fragments from the
   FROZEN tree (`/home/jeremy/ferrinux-ref/linux`, v7.3.9
   `d88db0afbbce`): the rbtree core/augmented layer (the rbtree-aug
   set) + the list.h inlines (INIT_LIST_HEAD :51-55 / __list_add
   :165-176 / list_add :189-193 / __list_del :239-243 /
   __list_del_entry :259-265 / list_del_init :331-335 / list_entry
   :647-648) + the vmalloc.c wrapper family (find_va_links :1198-1243
   / get_va_next_sibling :1245-1261 / __link_va :1263-1301 / link_va
   :1303-1309 / link_va_augment :1311-1317 / __unlink_va :1319-1333 /
   unlink_va{,_augment} :1335-1345 / insert_vmap_area :1416-1426 /
   augment_tree_propagate_from :1401-1414 / insert_vmap_area_augment
   :1428-1445 / __merge_or_add_vmap_area :1458-1540 /
   merge_or_add_vmap_area{,_augment} :1542-1558 / vmap_init_free_space
   :5407-5447) + the MAX instantiation (vmalloc.c:1086-1087 — the
   generator's CALL mode — the wrapper fragments reference
   free_vmap_area_rb_augment_cb_*). Provenance: out/provenance.json
   (sha256 per fragment; the occurrence selections recorded —
   rb_insert_augmented/rb_erase_augmented/link_va/
   merge_or_add_vmap_area substring hits). The tree is never modified.
2. **Compile** — `oracle_main.c` (harness: env stubs + the vmap_area/
   vm_struct/list_head mirrors + the corpus state + the runner) + the
   generated fragments, unmodified bodies.
3. **Run** — the oracle processes the shared corpus (`scenarios.txt`,
   11 scenarios: 9 hand + 2 LCG) → `out/oracle-dump.txt` (the
   invariants guard every op — violation = exit 2).
4. **Rust side** — `cargo test -p vmalloc --test va_oracle_dump` runs
   the SAME corpus through the vmalloc crate's wrapper family →
   `out/rust-dump.txt` (via `FERRINUX_VA_DUMP`, absolute path).
5. **Diff** — byte-compare. Any mismatch = FAIL (exit 1).

This is a differential EXPERIMENT using the original as oracle
(AGENTS.md); the oracle is test-only tooling and never enters the
kernel build (the payload integration is M-B.20f).

## Harness design (oracle_main.c)

- **Environment stubs**: the rbtree-aug set (__always_inline guarded —
  glibc collision; the WRITE_ONCE/READ_ONCE typeof-cast shape;
  container_of) + the vmalloc.c environment: DEBUG_AUGMENT_PROPAGATE_
  CHECK = 0 (vmalloc.c:890 — design §3); the three WARN shapes (each
  records its own counter — WARN overlap :1234 / WARN_ON unlink-empty
  :1322 / WARN_ON_ONCE zalloc :5423/:5438); __init empty;
  kmem_cache_zalloc/free = the pool model (the free stack LIFO — the
  Rust VmapAreaState's identical logic).
- **Harness copies** (citations inline): list_head (list.h:24-27),
  rb_node/rb_root (rbtree_types.h:5-18), rb_augment_callbacks
  (rbtree_augmented.h:27-31), vmap_area (vmalloc.h:71-89 — the FULL
  list field this time; the busy-tree union member + flags out of the
  slice), vm_struct (vmalloc.h:52-59 subset — next/addr/size — the
  vmlist chain), the list validity trivial variants (list.h:144-153 —
  CONFIG_LIST_HARDENED unset, design §3).
- **The id spaces are identical by construction**: the C pool bump +
  LIFO free stack ≡ the Rust VmapAreaState's alloc_va/free_va — the
  dump's id columns compare directly.
- **The corpus state lives BEFORE the generated include** (the
  wrapper fragments reference kmem_cache_*/vmlist/the globals); the
  MAX instantiation is a generated fragment (the wrappers reference
  the callbacks). The fragment dependency order is load-bearing (the
  generator's FRAGMENTS list).
- **-Wno-unused-function** (documented): insert_vmap_area (the
  non-augmented variant) — extracted for completeness; the corpus
  exercises the augmented path only. Corpus-shape artifact; the
  frozen code is unmodified.
- **The invariants** (after EVERY op, both sides): the red-black suite
  + subtree_max consistency + the LIST ≡ TREE IN-ORDER (the
  address-sort consistency — derived: the merge extends a sibling in
  place, the unlink removes from both — both orders preserved).
- **Harness-side bug found + fixed during bring-up**: rebuild_linked
  started at the root instead of rb_first (the left subtree skipped —
  the U precondition false-fired); fixed pre-diff. Recorded (the
  differential method: the harness bugs surface as loud failures,
  never silent).

## Corpus discipline (scenarios.txt)

Grammar: `S <name> <family>` (the state RESETS on S — both sides);
`A <start> <end>` alloc (the free stack first, then the bump);
`I <id>` insert (the target must be unlinked — fail-loud);
`M <id>` merge_or_add_vmap_area_augment (unlinked); `U <id>`
unlink_va_augment (linked); `B <addr> <size>` the vmlist input;
`F` vmap_init_free_space; `D` dump (D/F/L/P/W/V lines — the format
documented in the file header).

**Hand family (9 — every expected structure HAND-DERIVED from the
frozen C first; the derivations recorded in the commit message + the
PROGRESS entry):** merge-backward ([20,25] → [10,25] via the
next==head forward-skip + the backward path) / merge-forward-only
(the VM4 shape) / merge-both-sides (the VM6 shape — the unlink + the
self-link + the rb-clear) / overlap-warn (the WARN + the NULL + the
id NOT freed) / unlink-flow (the red-leaf erase rebalance-NONE + the
root erase) / free-space-single (the payload path — [1, ULONG_MAX)) /
free-space-gaps (the gap mechanism — [1, 0x1000) + [0x3000, MAX)) /
free-space-dirty (the F on a dirty tree — the overlap WARN ×2) /
merge-chain (the id-lifecycle: the free-stack pops make the merge
targets id 1 repeatedly — the derivation walked every step).

**LCG family (2 — gen_corpus.py, the AT6c recurrence + seed):**
A + I pairs ONLY (the predictable bump ids — no free-stack pops: a
merge would free ids and make the A id unpredictable to the
generator; the merge/unlink dynamics are the hand family's
derivations — recorded). The sparse grid (1000 + draw%40 × 512) makes
overlaps possible and VALID (the WARN path — the W line captures the
counter; the tree skips the insert — the differential covers the
overlap path ×N in the randomized family).

The C oracle output matched every hand derivation. The Rust side then
had to match byte-for-byte — and DID on the first full run (670 dump
lines; the harness bring-up bugs recorded above; the ALGORITHM
transcriptions (M-B.20e.1) needed no change).

## Design boundary (recorded)

- **The F op's zalloc-failure branch**: the harness's zalloc never
  fails (fail-loud overflow exit) ≡ the Rust fail-loud panic — the
  W zalloc counter matches by construction (0). The corpus never
  exhausts the pool (the design §5 recorded fact).
- **The vmlist modeling**: the corpus's B input → the busy_pool array
  → the chain rebuild at F (the C global the fragment walks); the V
  dump line emits the input order directly (the idx:size format).
- **The unobservable divergences** (recorded): the fresh-slot rb_node
  zero state (the C's pc == 0 vs the Rust clear_node's pc == addr(id)
  "empty") — never read in the corpus (the unlink guard targets
  linked nodes; the insert overwrites).

## How to run

```sh
./run.sh                 # default out dir; FERRINUX_REF_LINUX override
./run.sh /tmp/some-out   # custom out dir
```

Dependencies: python3, gcc (host), cargo (workspace `rust/`).

## Evidence

- `out/oracle-dump.txt` / `out/rust-dump.txt` / `out/diff.txt` /
  `out/provenance.json` / `out/oracle_generated.c` — raw artifacts.
- Formalized copies + run log:
  `docs/evidence/mb20e-va-wrapper-20261217/`.