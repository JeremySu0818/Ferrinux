# Phase 3.2 design — the rbtree slice (the vmalloc free-space unlock +
# the kernel data-structure foundation)

> M-B.20a design analysis (the slice rule: a NEW design note per slice —
> the concurrency-slice.md / percpu-slice.md precedent). Baseline:
> v7.3.9 `d88db0afbbce` (frozen). Every citation line-verified against
> the frozen tree at analysis time.

## 1. Trigger + scope

The M-B.19b vmalloc_init continuation stopped at `vmap_init_free_space`
(mm/vmalloc.c:5577) — blocked on the **rbtree primitive** (the design
§3.19 M-B.19 note). The payload's `vmlist ≡ empty` reduces the
free-space init to ONE `kmem_cache_zalloc(vmap_area_cachep,
GFP_NOWAIT)` + a single augmented insertion ([1, ULONG_MAX) — :5407-
5447: the vmlist walk never iterates; the final-gap branch always
fires: `vmap_end - vmap_start = ULONG_MAX - 1 > 0`). The FULL mechanism
(the coalescing insert path) matters for the later vmalloc consumers
(:1908 merge_or_add / :2095 __alloc_vmap_area / :2235 / :4915
show_free_areas / :5108 va_clip) — the slice lands the core + the
augmented layer + the vmalloc wrapper faithfully, not just the
single-insert case (the no-stub rule).

Scope: `lib/rbtree.c` + `include/linux/rbtree{,_types,_augmented}.h`
(the red-black tree core + the augmentation callbacks layer) + the
vmalloc augmented wrapper (`find_va_links` :1199 / `get_va_next_sibling`
:1246 / `__link_va` :~1260-1302 / `link_va{,_augment}` :1305-1318 /
`__unlink_va` :1320-1333 / `unlink_va{,_augment}` :1335-1345 /
`insert_vmap_area_augment` :1429-1444 / `__merge_or_add_vmap_area`
:1459-1530+ / `augment_tree_propagate_from` :1411-1427 / the
`RB_DECLARE_CALLBACKS_MAX` augmentation :1086-1087). OUT: the shrinker
(a separate subsystem unit), the per-cpu vbq/vfree (the per-cpu
runtime — percpu-slice.md), the `rb_node_linked` variant (lib/rbtree.c
:449 — vmalloc uses plain `rb_node`; recorded deferred).

## 2. The landscape (scope gauge, LOC)

- `lib/rbtree.c` 618 — the core: `__rb_rotate_set_parents` :74,
  `__rb_insert` :84 (the rebalance loop, inline rotations),
  `____rb_erase_color` :226, `__rb_erase_color` :410, the dummy
  callbacks :424-428, `rb_insert_color` :434, `rb_erase` :440 (via
  `__rb_erase_augmented` + dummy), `rb_erase_linked` :449,
  `__rb_insert_augmented` :473, `rb_next` :480, `rb_prev` :512,
  `rb_replace_node` :541, `rb_replace_node_rcu` :558,
  `rb_left_deepest_node` :580, `rb_next_postorder` :592,
  `rb_first_postorder` :611.
- `include/linux/rbtree.h` 529 — the inline API: `rb_first` :55,
  `rb_last` :70, the O(1) first :138, `rb_link_node`, `rb_erase`
  decls, the entry macros.
- `include/linux/rbtree_types.h` 50 — `struct rb_node` (the
  `__rb_parent_color` + right + left layout — the M-B.16c vmap_area
  rb_node-24 derivation) + `struct rb_root` + the color constants.
- `include/linux/rbtree_augmented.h` 364 — `rb_augment_callbacks`
  {copy, rotate, propagate} :29-30, `rb_insert_augmented` :50
  (`__rb_insert_augmented(node, root, augment->rotate)`),
  `RB_DECLARE_CALLBACKS` (the `_copy` :113 / `_rotate` :120 / the
  callbacks struct :129-130), `RB_DECLARE_CALLBACKS_MAX` :167 (the
  max variant — `copy_single` :147), the erase-augmented machinery
  (:230-330 — `__rb_erase_augmented` + the propagate/copy calls at
  :294/:320).
- The vmalloc consumer (mm/vmalloc.c): the augmentation declaration
  :1086-1087 (`free_vmap_area_rb_augment_cb` — `subtree_max_size` =
  max `va_size` over the subtree), the wrapper family above, the
  `DEBUG_AUGMENT_PROPAGATE_CHECK` paths (:890 = 0 — compile-time dead;
  :1347/:1411).

## 3. The defconfig reduction (the faithful core)

- Single-threaded BSP early boot (the slice's standing reduction —
  the rbtree core has NO internal locking; the callers' locks are
  outside the slice): `rb_replace_node_rcu` (:558 — the RCU variant)
  deferred (no RCU consumer in the slice).
- `CONFIG_DEBUG_LIST` not set (verified — the list hardening dead).
- `DEBUG_AUGMENT_PROPAGATE_CHECK` = 0 (vmalloc.c:890 — the check
  paths :1347-1360/:1411-1413 compile-dead; recorded).
- KASAN/KFENCE unset (the `kasan_reset_tag` in the vmalloc lookups
  :1101/:1123 — identity).
- The `rb_erase_linked`/`rb_root_linked` family (:449 — the
  intrusive-linked variant): no vmalloc consumer → deferred, recorded.
- The postorder iterators (:580-611): no in-slice consumer yet (the
  purge/shrinker units may) — the core lands them (self-contained,
  ~30 LOC) with pins; recorded.

## 4. Dependency order + the first sub-unit

The rbtree crate is a LEAF (no deps — pure pointer/graph logic over
the model's index space). Order: **M-B.20b the core crate** (types +
insert/erase/rotations/iteration — the hand-derivation-pinnable
foundation) → M-B.20c the augmented layer (the callbacks + the
MAX variant — the vmalloc augmentation shape) → M-B.20d the C-oracle
differential (lib/rbtree.c is SELF-CONTAINED — the ideal oracle
target: frozen fragments + host harness + the shared corpus + the
mirror dump + the byte-diff; the M-B.11/13 pattern) → M-B.20e the
vmalloc wrapper + the free-space flow → M-B.20f the payload
integration (mb20 after mb19b — `vmap_init_free_space` +
`vmap_initialized = true` :5578) + the boot matrix ×8.

## 5. The vmalloc integration trigger

`vmap_init_free_space` (:5407-5447) with `vmlist ≡ empty`: the final
gap [1, ULONG_MAX) → one `kmem_cache_zalloc(vmap_area_cachep,
GFP_NOWAIT)` (the SLUB consumption — the vmap_area cache from mb16c;
GFP_NOWAIT 0x2800 → the NORMAL type decode) → `insert_vmap_area_
augment(free, NULL, &free_vmap_area_root, &free_vmap_area_list)`
(:5427/:5442 — find_va_links on the EMPTY tree → the root link →
`link_va_augment` → `rb_insert_augmented` + `subtree_max_size = 0`
post-set (:1292-1296 — the bottom-up propagate comment) +
`list_add(&va->list, head)` address-sort) → `augment_tree_propagate_
from` (:1424 — the MAX propagate). Then `vmap_initialized = true`
(:5578). The WARN_ON_ONCE(!free) zalloc-failure branch (:5424/:5439 —
the model: the zalloc failure is corpus-unreachable — the vmap_area
cache has supply post-mb16c; fail-loud recorded). The shrinker
(:5580-5583) + the per-cpu vbq loop (:5542-5551) stay DEFERRED
(separate units — triggers recorded).

## 6. Verification strategy (slice-level)

- **Hand-derived unit pins** per piece (the M-B.11b/c + M-B.13
  discipline): the rotation cases (the rebalance loop's uncle/red/
  sibling branches), the erase cases (the double-black/steal/donate),
  the iteration order, the MAX augmentation propagate (the vmalloc
  comment's worked example :1385-1405 — the 4--8/2--2/8--8 tree).
- **C-oracle differential** (M-B.20d): lib/rbtree.c + the augmented
  macros extracted verbatim (the provenance discipline — sha256 +
  line ranges); the harness = the host compile (the rbtree core is
  freestanding — no kernel deps beyond the headers); the corpus =
  deterministic insert/erase/rotation sequences over integer keys +
  the augmented max consistency invariants (the BST property + the
  black-height + `subtree_max_size == max(va_size)` after every op —
  the conservation discipline); the dump = the tree shape (the
  in-order walk + the node colors + the augmentation values) —
  byte-comparable vs the Rust mirror.
- The payload: the boot matrix ×8 (flag-gated silent — `vmap_init_
  free_space` emits nothing; the golden has no line here; the
  fail-loud sentinels the empirical test — the M-B.16b/c pattern).

## 7. Decomposition (each = one commit)

- M-B.20a: this design analysis.
- M-B.20b: rust/lib/rbtree crate — the core (rb_node/rb_root/color types
  + __rb_insert + the erase family + rb_next/prev/first/last +
  rb_replace_node + the postorder iterators + rb_link_node) + the
  hand-derived pins.
- M-B.20c: the augmented layer (rb_augment_callbacks + RB_DECLARE_
  CALLBACKS/_MAX transcriptions + __rb_insert_augmented +
  __rb_erase_augmented) + the pins (the vmalloc MAX shape).
- M-B.20d: the C-oracle differential (the extraction + harness +
  corpus + mirror + runner).
- M-B.20e: the vmalloc wrapper + the free-space flow (find_va_links/
  __link_va/unlink_va/__merge_or_add/insert_vmap_area_augment +
  vmap_init_free_space — the coalescing corpus) + the pins.
- M-B.20f: the payload integration (mb20 — vmap_init_free_space +
  vmap_initialized) + the boot matrix ×8.

## 8. Open items (resolve per subunit — recorded, NOT user questions)

(i) The list_head coexistence: the coalescing reads list siblings
(`get_va_next_sibling` :1246 / `list_entry` in `__merge_or_add` —
the free_vmap_area_list pairing) — the vmalloc crate's `head_init`
sentinel precedent is INSUFFICIENT for coalescing (real self-linking
needed) → M-B.20e decides the list model scope (a minimal
self-linking list_head in the vmalloc/rbtree crate vs the sentinel +
the sibling index). **RESOLVED at M-B.20e.1**: the minimal
self-linking list in the vmalloc crate (the LIST_HEAD = u32::MAX
sentinel + the area-id list nodes — the kernel list.h semantics;
the C-oracle differential at M-B.20e.2 verified the coalescing
against the frozen list inlines). (ii) The oracle corpus shape for the augmented
propagate (the random-sequence invariants vs the hand-built trees —
the M-B.11c-c D22 two-family precedent). **RESOLVED at M-B.20d**:
the two families — 7 hand-derived scenarios (the worked example +
the case shapes) + 2 LCG scenarios (the AT6c stream, invariant-
driven); tools/oracle/rbtree-aug/scenarios.txt + README.md.
(iii) The `rb_node` model
representation (the C pointer graph vs the model's index space — the
slab crate's index-space precedent vs a boxed-node model; decided at
M-B.20b by the payload-consumer needs — the payload has no heap: the
nodes live in the vmap_area slab objects → the model must address
nodes by the object identity (pfn/idx), NOT raw pointers).
**RESOLVED at M-B.20b**: the index space (addr = id<<2, pc =
addr(parent)|color). (iv) The
`va_size` macro (:~1080 — `va->va_end - va->va_start`) + the MAX
propagate's exact callback shape at M-B.20c. **RESOLVED at M-B.20c**:
va_size :1071-1074 + the RbAugment trait + the children-passing
convention. (v) The postorder
iterators' consumer inventory (the purge/shrinker units) at M-B.20b.
**RECORDED at M-B.20b**: no in-slice consumer yet; the core lands
them (self-contained) with pins.