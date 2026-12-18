# M-B.22 — the vmap_area allocator slice (mm/vmalloc.c, v7.3.9)

Baseline: Linux stable v7.3.9 `d88db0afbbce`, `mm/vmalloc.c` (frozen
tree `/home/jeremy/ferrinux-ref/linux`). Config source:
`/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config`.

## 1. Mission position and why now

The vmalloc crate today models the vmalloc_init window (node layer
M-B.19b.2, the global free-space heap + the augmented wrapper family
M-B.20c–20f). The still-open consumers:

- the per-cpu `vmap_block_queue` loop body (M-B.18f.4) — blocked on
  `alloc_vmap_area`/`free_vmap_area` + `xa_insert` (the vbq body:
  `new_vmap_block` :2719 calls `alloc_vmap_area` + `xa_insert`);
- the `vfree`/lazy-free/purge runtime flow;
- the `vmap-node` shrinker (`vmap_shrink` — a later unit, consumes the
  lazy lists + decay machinery landed here).

This slice lands the ALLOCATOR: the per-node size-segregated pools, the
global augmented-heap search + split, the busy/lazy bookkeeping and the
purge choreography, per the no-stub rule at the full required depth.

## 2. The baseline landscape (frozen line refs)

Objects/globals: `vmap_area_cachep` :904; `free_vmap_area_list` :910;
`free_vmap_area_root` :923; per-cpu `ne_fit_preload_node` :931;
`struct rb_list` :936-940; `MAX_VA_SIZE_PAGES` 256 :946;
`struct vmap_pool` :949-952; `struct vmap_node` :959-975 + the `single`
static :975; `vmap_nodes`/`nr_vmap_nodes`/`vmap_zone_size` :982-984;
`for_each_vmap_node` :986-989; `addr_to_node_id` :993;
`addr_to_node` :998; `id_to_node` :1003 (modulo); `node_to_id`;
`encode_vn_id` :1029-1040 (`(id+1) << 8`, invalid → 0 + WARN_ONCE);
`decode_vn_id` :1046-1060 (`(val >> 8) - 1`, out-of-range →
`nr_vmap_nodes` + WARN_ONCE unless UINT_MAX wrap); `is_vn_id_valid`
:1062; `va_size` :1071; the MAX-shape augment callbacks :1086-1087
(the existing M-B.20c instantiation); `drain_vmap_work` :1092
(`DECLARE_WORK`); `vmap_lazy_nr` :1094 (atomic_long).

Search + split (global heap + decay scratch): `is_within_this_va`
:1560-1577 (the ALIGN + overflow-guard test); `find_vmap_lowest_match`
:1586-1648 (the augmented descent: left-subtree-max >= length &&
vstart < va_start → left; else self-match, else right-subtree-max;
else the rb_parent ROLLBACK walk with `vstart = va_start + 1`);
`find_vmap_lowest_match_check` :1670 (GATED:
`DEBUG_AUGMENT_LOWEST_MATCH_CHECK` is a literal `#define … 0` :891 →
compiled OUT, both legs :1650/:1882); `enum fit_type` :1688-1696;
`classify_va_fit_type` :1698-1722; `va_clip` :1725-1822 (FL: unlink +
kmem_cache_free; LE/RE: field shrink; NE: the per-cpu preload
`__this_cpu_xchg` + the GFP_NOWAIT fallback −ENOMEM, build lva +
shrink va; then `augment_tree_propagate_from(va)` +
`insert_vmap_area_augment(lva, &va->rb_node, …)` for every non-FL);
`va_alloc` :1825-1846 (ALIGN start, `nva_start_addr + size > vend` →
−ERANGE, va_clip, −ENOMEM warn leg); `__alloc_vmap_area` :1855-1888
(the `adjust_search_size` rule: false iff `align <= PAGE_SIZE ||
(align > PAGE_SIZE && (vend - vstart) == size)`).

Global free/alloc entry: `free_vmap_area` :1893-1909 (busy unlink +
`merge_or_add_vmap_area_augment` under `free_vmap_area_lock`);
`preload_this_cpu_lock` :1911-1930 (the `ne_fit_preload_node`
try_cmpxchg — the loser kmem_cache_free's); `alloc_vmap_area`
:2045-2172 (validation −EINVAL; −EBUSY `!vmap_initialized`;
`gfp_mask &= GFP_RECLAIM_MASK`; `might_sleep_if`; the `node_alloc`
fast path; the fresh `kmem_cache_alloc_node` (−ENOMEM); `retry`:
preload + `__alloc_vmap_area` under the global lock + `cond_resched`;
error → overflow-if-`allow_block` else `out_free_va`; `va->flags =
va_flags | vn_id`; the busy insert; BUG_ONs; `kasan_populate_vmalloc`
(KASAN=n → 0); `overflow`: ONE `reclaim_and_purge_vmap_areas` + retry,
then the `vmap_notify_list` notifier (freed > 0 → repeat), pr_warn,
`out_free_va` → kmem_cache_free + −EBUSY).

Pools: `size_to_va_pool` :1932-1941 (`idx = (size-1)/PAGE_SIZE`,
NULL if >= 256); `node_pool_add_va` :1943-1959 (`list_add` HEAD +
`len+1`); `node_pool_del_va` :1961-1998 (first-entry; aligned: the
3-check `err` sanity → `WARN_ON_ONCE(err)` (va=NULL on warn) else
`list_del_init` + `len-1`; misaligned: `list_move_tail` ROTATION,
va=NULL); `node_alloc` :2004-2029 (`*vn_id = 0`, `*addr = -EINVAL`;
the fallback NULL when `vstart != VMALLOC_START || vend != VMALLOC_END
|| nr_vmap_nodes == 1`; `vn_id = raw_smp_processor_id() %
nr_vmap_nodes`; the pool lookup; `encode_vn_id`).

Lazy/purge: `lazy_max_pages` :2205-2212 (`fls(num_online_cpus()) *
(32 MiB / PAGE_SIZE)`); `vmap_purge_lock` :2216; `reclaim_list_global`
:2219-2238 (`merge_or_add_vmap_area_augment` each under the global
lock); `decay_va_pool_node` :2240-2294 (per pool: `list_replace_init`
detach, `len → 0`; `n_decay = len` (full) or `len >> 2`; the head
`n_decay` entries → `merge_or_add_vmap_area` NON-augment into the
transient `decay_root`/`decay_list`; the remainder re-attached via
`list_replace_init` + `WRITE_ONCE(len, pool_len)`;
`reclaim_list_global(&decay_list)`); `purge_vmap_node` :2319-2355 (the
work fn: `nr_purged = 0`; per purge_list entry: decode vn_id,
`list_del_init`, count, `is_vn_id_valid && !skip_populate` →
`node_pool_add_va` (continue) else `list_add` the local list;
`atomic_long_sub`; `reclaim_list_global`); `__purge_vmap_area_lazy`
:2364-2437 (per node: `INIT_LIST_HEAD(purge_list)`, `skip_populate =
full_pool_decay`, `decay_va_pool_node`; empty-lazy skip; the LAZY SWAP
(`WRITE_ONCE(root.rb_node, NULL)` + `list_replace_init(head,
purge_list)`); the start/end min/max; the cpumask;
`flush_tlb_kernel_range`; `nr_purge_helpers = clamp(vmap_lazy_nr /
lazy_max_pages, 1, nr_purge_nodes) − 1`; per node: schedule_work_on
(`purge_work.func` set) or the INLINE `purge_vmap_node` (`func =
NULL`); then flush_work the scheduled ones);
`reclaim_and_purge_vmap_areas` :2440-2447 (purge_lock +
`purge_fragmented_blocks_allcpus` — VBQ-dependent, §5 seam — +
`__purge(ULONG_MAX, 0, true)`); `drain_vmap_area_work` :2449-2454
(`__purge(ULONG_MAX, 0, false)`); `free_vmap_area_noflush` :2461-2491
(the `WARN_ON_ONCE(!list_empty(&va->list))` early return;
`atomic_long_add_return_relaxed` → `nr_lazy`; `vn =
is_vn_id_valid(decoded) ? id_to_node : addr_to_node(va_start)`; the
lazy `insert_vmap_area` (non-augment); `nr_lazy > lazy_max_pages` →
`schedule_work(&drain_vmap_work)`).

Find: `__find_vmap_area` :1120-1141 (first-area-wins walk: `va_end >
addr` → record + (va_start <= addr → break, else LEFT); else RIGHT);
`find_vmap_area` :2508-2543 (the `!vmap_initialized` → NULL + the
node CYCLE `i = (i + nr − 1) % nr` until back to j);
`find_unlink_vmap_area` :2545+ (same cycle + unlink).

## 3. Reference-config pins (all verified against the .config)

| item | value |
|---|---|
| CONFIG_KASAN | unset → `kasan_populate_vmalloc` → 0 (kasan.h:609), `kasan_release_vmalloc_node` compiled-out of purge (:2326 `IS_ENABLED`), `kasan_reset_tag` identity |
| CONFIG_DEBUG_VM | unset (no extra BUG legs) |
| `DEBUG_AUGMENT_LOWEST_MATCH_CHECK` | literal 0 (:891) — the check legs OUT |
| CONFIG_LOCKDEP / KASAN_HW_TAGS | unset → the gfp enum ends at `___GFP_ZEROTAGS_BIT` = 23, `___GFP_LAST_BIT` = 24 (the 21d correction); `___GFP_NOLOCKDEP` = 0 (gfp_types.h:96) |
| `GFP_RECLAIM_MASK` | mm/internal.h:146-150: `__GFP_RECLAIM|HIGH|IO|FS|NOWARN|RETRY_MAYFAIL|NOFAIL|NORETRY|MEMALLOC|NOMEMALLOC|NOLOCKDEP` = bits {5,6,7,10,11,13,14,15,16,17,19} at this config = 0xBFEE0…(computed in the mirror) |

`num_online_cpus`/`num_possible_cpus`/`smp_processor_id` are RUNTIME
inputs — parameterized (§5). The vmalloc bounds VMALLOC_START/END
(x86_64: 0xffffc90000000000 / +448 TiB per the existing crate pins).

## 4. The model

### 4.1 The arena = the vmap_area_cachep model

ONE pool of vmap_area objects (ids 0..CAP) — a C vmap_area lives in
exactly ONE container at a time (pool list / busy / lazy / global free
/ decay / purge / preload slot). Record: `va_start`, `va_end`,
`flags` (the `va_flags|vn_id` composite), `vm` (0 = NULL — the
vm-binding pass-through, stored only), the list `prev`/`next` (id
space + the `LIST_HEAD`/NONE sentinels as in M-B.20e.1). The rb
topology lives in per-CONTAINER `RbTree` handles (the rbtree crate) —
the ids ARE the areas (bijection, the 20e.1 precedent). The cache
model: the LIFO free stack + bump (the 20e.1 discipline) + the
fail-knob (the 21d precedent: a countdown forcing the
`kmem_cache_alloc*` NULL legs — the ENOMEM/−EBUSY paths become
REACHABLE in tests, unlike the 20e.1 fail-loud exhaustion).

### 4.2 Multi-tree parameterization (the key refactor)

The M-B.20e.1 wrapper family (`find_va_links`/`get_va_next_sibling`/
`__link_va`/`__unlink_va`/`merge_or_add{,_augment}`/`insert_vmap_area
{,_augment}`/`augment_tree_propagate_from`) is needed for THREE tree
shapes: the global free heap (augmented), the per-node busy/lazy
(plain) and the decay scratch (plain). Decision (the no-duplication
rule): generalize the family into free functions parameterized by
(`&RbTree`, head-id, &arena, &mut augment store) inside the crate;
`VmapAreaState` keeps its public API as a thin delegation (its own
tree + head 0). The refactor is verified by RE-RUNNING the frozen
va-wrapper oracle (`tools/oracle/va-wrapper/run.sh` must stay
byte-identical) — a zero-risk gate on the oracle-proven class.
The augment store is SHARED (one `[u64; CAP]` subtree home): an area
is in one container at a time and only the global tree READS
subtree_max_size, so cross-container staleness is never observed —
the C has the same field in the object (the faithful reduction,
recorded).

The heads table: fixed head ids (a `const`-indexed `[(next, prev);
NH]`): 0 = `free_vmap_area_list`; `1 + 3n/3n+1/3n+2` = node n's
busy/lazy/purge heads; then the pool heads `1 + 3·NN + 256n + i`
(the `len` array lives with the pool model); the transients DECAY and
LOCAL (purge's `local_list`) get dedicated slots — SAFE because the
purge/decay choreography is SEQUENTIAL in the scripted seam model
(recorded invariant; the C uses stack locals, so no identity claim is
made). `NN` (the node bound) and `CAP` are const generics.

### 4.3 The container state

`VmapAlloc<CAP, NN>`: the arena + augment store + heads table; the
trees: `free: RbTree`, `busy: [RbTree; NN]`, `lazy: [RbTree; NN]`,
`scratch: RbTree` (decay — sequential, §4.2); the `VmapState` node
layer (REUSED as-is: pool `len`, `skip_populate`, `nr_purged`); the
globals: `vmap_initialized`, `vmap_lazy_nr: i64`, `nr_vmap_nodes`/
`vmap_zone_size` via VmapState; the per-cpu `ne_fit_preload:
[Option<u32>; NC]` (the scripted `cpu` input); the WARN/BUG/seam
counters + the `vmap_notify_list` notifier stub input (a scripted
`freed` value, §5).

### 4.4 vn_id

`encode_vn_id`/`decode_vn_id`/`is_vn_id_valid` mirror :1029-1067
exactly (the `+1 << 8` composite; the −1 decode wrap: `node_id =
(val >> 8) - 1` in u32 wrapping — val 0 → UINT_MAX → the
NO-warn branch; the WARN_ONCE counters). `va->flags` stores the
composite (:2127).

## 5. The seams (scripted, single-threaded — the gp_step precedent)

The allocator is called from process context with per-cpu state; the
model scripts every environment interaction, all counters VERIFIED
zero/unset at the end of a scenario unless the scenario exercises
them (the 21c/21d seam-guard discipline):

1. `cpu: u32` — `raw_smp_processor_id()` (node_alloc) + the
   `ne_fit_preload_node` slot; `num_online_cpus` for `lazy_max_pages`;
   `num_possible_cpus` already a `vmap_init_nodes` input.
2. `va_drain_step(full_pool_decay, online_mask: &[bool])` — the
   workqueue analogue of `gp_step`: runs the `drain_vmap_work`/
   `purge_work` bodies (the scripted `schedule_work` arms merely SET
   a pending flag; the step consumes it; `assert pending == 0`
   at scenario end). `nr_purge_helpers` picks inline-vs-"scheduled"
   exactly as C; the "scheduled" ones run inside the step (inline
   order = the C `for_each_cpu` order, recorded).
3. `flush_tlb_kernel_range` — a recorded no-op + counter (no
   page-table consumer yet — the vbq/boot units assert it stays 0 or
   account it).
4. `vmap_notify_list` — the scripted `notifier_freed: i64` input
   (one call per overflow leg — the counter verified).
5. `reclaim_and_purge_vmap_areas` calls `purge_fragmented_blocks_
   allcpus` — VBQ-dependent: a counted SEAM until the vbq unit lands
   (the body then swaps in; VERIFIED counter records the deferral,
   never silently zero behavior).
6. `kasan_*` → 0/none (§3); `cond_resched`/`might_sleep_if` →
   recorded no-ops; `BUG_ON`/`WARN_ON_ONCE` → fail-loud counters
   (BUG_ON: panic — a model violation, corpus must never fire it;
   WARN: count + the faithful branch).
7. Locks: single-threaded — the qspinlock fields exist (the VmapNode
   model) but `spin_lock` is a no-op; no ordering claim (recorded).

## 6. The decomposition (execution order — mine, per AGENTS.md)

- **M-B.22a** (this note): design + pins.
- **M-B.22b** the substrate + pool family: the VmapAlloc arena
  (+fail knob), the heads table + the full list op set (add/del_init/
  move_tail/replace_init/empty/first/last_entry — list.h semantics),
  the generic (tree, head)-parameterized wrapper family + the
  VmapAreaState DELEGATION refactor (va-wrapper oracle re-run gate),
  the vn_id codecs, `size_to_va_pool`/`node_pool_add_va`/
  `node_pool_del_va`/`node_alloc`; host battery: hand-derived pins
  (codec round-trips incl. the wrap legs, pool LIFO/FIFO + the
  rotation + the sanity-WARN leg, node_alloc fallbacks) + the
  rbtree/augment invariants on the busy/lazy trees.
- **M-B.22c** the allocation path: `is_within_this_va`/
  `find_vmap_lowest_match` (the rollback walk) / the fit-type/clip/
  alloc triple / `__alloc_vmap_area` / `preload_this_cpu_lock` /
  `alloc_vmap_area` (retry + overflow + notifier seams) /
  `free_vmap_area`; host battery: the fit-type × align matrix, the
  lowest-match-vs-brute-force oracle-in-the-test (every step), the
  ENOMEM/EBUSY legs via the fail knob.
- **M-B.22d** the free/lazy/purge path: `free_vmap_area_noflush`,
  `lazy_max_pages`, the `find_vmap_area`/`find_unlink_vmap_area`
  cycles, `decay_va_pool_node`/`reclaim_list_global`/
  `purge_vmap_node`/`__purge_vmap_area_lazy`/`drain_vmap_area_work`/
  `reclaim_and_purge_vmap_areas` + `va_drain_step`; host battery: the
  lazy→drain threshold arithmetic (fls pins), the decay 25% math, the
  pool re-population vs global reclaim, the vn_id routing.
- **M-B.22e** the C-oracle differential: `tools/oracle/va-alloc`
  (fragments: the §2 function set verbatim + the 21d env-model + a
  vmap_area kmem_cache fake (LIFO + fail knob, the SAME id discipline
  as the Rust arena) + the scripted seams 1-6 as C globals; the
  shared concrete corpus (scenarios.txt, xorshift seeds replayed
  concretely); the dump: the arena table (id start end flags loc) +
  the free-tree DFS + per-node busy/lazy DFS + per-node pool contents
  (head→tail id order + len) + purge/lazy counters + the seam
  counters; run.sh determinism ×8 + evidence dir). Gate: byte-exact
  diff, C exit 0, seam guards.

The vbq loop body (M-B.18f.4) consumes 22c/22d + the `xa_insert`
mirror (xarray crate, land with the vbq unit). The shrinker unit
consumes 22d (the lazy lists + decay).

## 7. Risks / notes

- The `find_vmap_lowest_match` rollback walk is the subtle piece —
  the brute-force cross-check in EVERY 22c test state is the guard.
- The augmented store sharing (§4.2) must never leak subtree values
  into the plain trees' behavior — the plain trees never read
  subtree; the 22e dump does not print subtree for busy/lazy (the C
  object's field would be stale there too — printing it would be
  over-faithful to an UNOBSERVED field; recorded).
- `vmap_zone_size = 1` pre-expansion makes `addr_to_node_id` divide-by
  −… zone=1 is the literal default; VMALLOC-range addresses mod 1 = 0
  → node 0 always — consistent with `nr_vmap_nodes = 1` (the
  node_alloc fallback keeps the global path authoritative).
- The 20e-era `VmapAreaState` tests/oracle access its public fields
  (`tree`, `areas`, `head_next`) — the delegation refactor updates
  those accessors, the oracle dump text must stay identical (the
  gate).
