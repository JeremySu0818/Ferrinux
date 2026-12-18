# M-B.23a evidence — the vmap-node shrinker (2026-12-18)

The vmalloc_init TAIL (mm/vmalloc.c:5580-5588 — `shrinker_alloc(0,
"vmap-node")` + the `count_objects`/`scan_objects` stores +
`shrinker_register`, after vmap_initialized=true :5578 = mb20f) + the
new `rust/shrinker` crate (mm/shrinker.c:690-772 alloc/register subset +
the shrinker.h:82-123 layout — the !CONFIG_MEMCG / !CONFIG_SHRINKER_DEBUG
legs; the value model per the 19b item (i): the C object state in typed
fields, the list links carrying the C pointer identities;
`#![forbid(unsafe_code)]`). THIS LANDS vmalloc_init FULLY MIRRORED in
the payload (cache :5540 = 16c → vbq loop :5542-5552 = 18f.4b/c →
vmap_init_nodes :5558 = 19b.3 → free_space :5577/:5578 = 20f →
shrinker :5580-5588 = this unit; the vmlist loop :5560-5572 ≡ empty —
the 19b recorded fact).

## Result

**Boot matrix ×8 ALL DIFF-PASS** (image sha256
`aa3d9d66b7bf24d25f7f5cb0d6eaf3ca341fd63f9bb91e7265152475a25c33e3`,
record `build-record-mb23a.json` — this directory):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb23a-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 (cmp-reg-*.txt) |
| 5-8 | ferrinux-mb23a-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 (cmp-flag-*-*.txt) |

- 8/8 RAN-TO-END; 0 `PANIC` lines — the shrinker flow ran SILENTLY on
  all 4 flag configs (the golden emits nothing on success) and the
  verification pass (flags 3, seeks 2, batch 0, refcount 1, the
  kmalloc-128/kmalloc-8 identities distinct and non-zero, the
  shrinker_list links pinned at `alloc_addr+96`, the completion's
  task_list self-link at `alloc_addr+56`, the stored callback
  identities) passed on every boot.
- THE FIRST SMALL-KMALLOC CONSUMER through the slub model at boot:
  120 B → kmalloc-128 + 8 B → kmalloc-8 via the kmalloc_slab
  size-index decode + first-use slab pages (the host test exercises
  the same path over the kmem_cache_init chain).
- Memory identity holds on all 4 flag configs (e.g. m2048
  2090668K + 5960K = 2096628K total; the available/reserved split moved
  with the payload code growth — the §3.4 image-specific policy; the
  [3] total + [4] e820-derivation hard checks pass).

## The verification (the boot-level pass)

`mb23a_vmap_node_shrinker` (payload) runs the C flow (alloc → callback
stores → register) then pins EVERY field the flow wrote (the
`FERRINUX-PANIC-MODEL: shrinker register failed` sentinel fired 0
times). The failure legs: the :5581-5584 alloc-failure emits the
golden's `Failed to allocate vmap-node shrinker!` line + returns
(unreachable under the golden conditions — the 19b pr_err precedent);
the NotAllocated/ForeignPrev register guards are structurally
unreachable at the single registration site.

## Host tests (hand-derived pins)

`rust/shrinker/tests/shrinker_tests.rs` (4):
- `shrinker_layout` — every C-field offset (the !MEMCG/!DEBUG legs) +
  SHRINKER_C_SIZE = 120;
- `completion_swait_layouts` — completion 32 / swait head 24 / rcu_head
  16 + the pointer-identity helpers (`&obj->list` = addr+96,
  `&wait.task_list` = addr+56);
- `flags_constants` — shrinker.h:119-132 + SHRINK_STOP/EMPTY;
- `alloc_register_flow` — the FULL flow over the kmem_cache_init chain
  (seeded buddy): the alloc fields (flags ALLOCATED, seeks 2, the
  zero-image fields, the distinct kmalloc identities), the register
  legs (list identities both ways, the completion init, refcount 1) +
  the guard legs (NotAllocated, ForeignPrev — the multi-shrinker
  boundary).

## Boundaries recorded

- The RECLAIM machinery (shrink_slab → the callback CALLS) stays out of
  the subset — the golden boots run zero invocations; the payload's
  stored callbacks are the fail-loud models (`vmap_node_shrink fired` —
  0 fires). Trigger: the VM reclaim slice.
- MULTI-shrinker registration (the previous-tail `next` patch needs an
  object registry) — `ForeignPrev` fail-loud; trigger: the second
  shrinker registration (the FS/dcache slices).
- `kfree` (the :743-746 alloc-failure leg + shrinker_free) — the slub
  model has no kfree yet; the leg LEAKS in the model (unreachable under
  the golden conditions). Trigger: the first kfree consumer.
- No C oracle: the unit is layout pins + two straight-line functions
  with zero golden-observable output — the verification stack is the
  hand pins (cited line-by-line in the crate), the model-flow host test
  and the boot gate (the mb18f3/mb18f4 precedent shape).
