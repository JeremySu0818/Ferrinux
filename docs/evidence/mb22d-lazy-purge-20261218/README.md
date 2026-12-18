# M-B.22d evidence — the lazy/purge/decay choreography (2026-12-18)

The second allocator pass (design `docs/design/vmap-area-allocator.md`
§6): `free_vmap_area_noflush` (:2461-2492), `lazy_max_pages`
(:2205-2211, the scripted `cpu_online_mask`), `reclaim_list_global`
(:2218-2233), `decay_va_pool_node` (:2236-2294, the ~25% left-objects
partial decay + full decay), `purge_vmap_node` (:2319-2356, the pool
recycle gate), `__purge_vmap_area_lazy` (:2361-2435, the lazy-swap +
clamp + the helper-budget inline/deferred two-pass execution ORDER —
the workqueue seam run sequentially ascending by node id), the
`find_vmap_area`/`find_unlink_vmap_area` descending node cycles
(:2508-2568) and the `va_drain_step` scripted entry. The 22c overflow
SEAM now calls the REAL `reclaim_and_purge_vmap_areas` body (the
counter + the scripted inject kept for the allocation-leg tests).

## Gates

- **Host battery: `cargo test -p vmalloc` 69** (15 NEW
  `tests/va_lazy_tests.rs`: the lazy_max_pages/fls pins, the noflush
  WARN + routing legs (encoded-vn vs addr, the truncated
  `decode_vn_id(flags)` + the UINT_MAX wrap NO-warn), the drain
  schedule coalescing, the find-cycle descending wrap + the
  initialization gate, the decay partial/full/merge/empty legs, the
  purge pool-recycle/global/full-decay/budget legs, `va_drain_step`,
  and a 400-op alloc/lazy-free/drain FUZZ checking — in EVERY state —
  the `vmap_lazy_nr ≡ lazy+purge pages` accounting bracket, the
  subtree consistency, the cross-container membership uniqueness and
  the pool len≡walk) + the 54 from 22b/22c. **Workspace: 507, 0
  failed.**
- **clippy `-p vmalloc --all-targets --no-deps`: 0** (rbtree likewise);
  **`cargo check --target x86_64-unknown-none`: clean**.
- **Boot matrix ×8 ALL DIFF-PASS** (the payload LINKS the vmalloc +
  rbtree crates — the new `RbTree::set_root` + the `VaHeads` `tmp`
  slot shifted the linked payload: image `2eab5f6e5b44438517be8161ab
  16f3862f2f6bd0036a464795a36e78c38a86f5` vs 22b
  `96ed13696fbed7d3…`, payload `init_size` 0xb60d→0xb60e — hence the
  FULL matrix, not a skip; record `build-record-mb22d.json`): reg ×4
  `compare_boot.py` strict (7/7 conditions each) + flag ×4
  `check_meminfo.py` [1]-[4] + `check_zonemap.py`; 8/8 RAN-TO-END;
  0 panic/"Failed to allocate" markers.

## Files

- `build-record-mb22d.json` — the xtask image build record.
- `ferrinux-mb22d-{reg,flag}-{256,512,2048,4096}-*.log[.meta]` — the
  boot captures.
- `compare-{reg,flag}-*.txt` — the comparison outputs (12 verdicts).

## Scope notes (C-faithfulness findings)

- `reclaim_list_global` does NOT unlink from the source list (the C's
  `list_for_each_entry_safe` + `list_add` splice): the DECAY/LOCAL
  transient heads are LEFT DANGLING in the C too (function-locals out
  of scope); the model re-INITs them at each entry, so their content
  is not an observable. The fuzz invariant accordingly pins only the
  TMP transient as empty.
- `size_to_pool_idx` = `(size-1)/PAGE_SIZE` — the pool bound
  `MAX_VA_SIZE_PAGES = 256` makes only sizes > 256 pages "over-pool".
- The lazy-swap (`WRITE_ONCE(root.rb_node, NULL)` +
  `list_replace_init`) abandons the lazy topology with stale
  per-node metadata BY DESIGN; `RbTree::set_root` models the
  WRITE_ONCE directly.
- The deferred-vs-inline purge split is observable ONLY through the
  execution ORDER (pool recycles + merge order) — the model runs the
  workqueue sequentially: pass 1 ascending (inline runs), pass 2 the
  deferred in ascending `flush_work` order.
