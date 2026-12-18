# M-B.22e — `va-alloc` C-oracle differential (the vmap_area allocation + lazy/purge slice)

Differential between the FROZEN upstream C (`/home/jeremy/ferrinux-ref/linux`
= pinned v7.3.9, `mm/vmalloc.c` lines 947–2568 + `include/linux/list.h`
additions) and the Rust model `rust/mm/vmalloc/src/vmap_alloc.rs`
(`VmapAlloc<64,4,4>`). The C side runs the REAL bodies of the slice;
everything around them is a scripted seam. The Rust side is the model,
driven over the SAME op corpus; the per-op state dumps are compared
BYTE-FOR-BYTE, ×8 determinism on both sides.

    ./run.sh                    # generate → corpus → gcc → oracle ×8 → rust ×8 → diff
    FERRINUX_REF_LINUX=...      # frozen tree root (default /home/jeremy/ferrinux-ref/linux)

## Files

- `generate_oracle.py` — extracts the frozen fragments (anchor + brace
  balance, occurrence-selected) and emits `out/oracle_generated.c` with
  each fragment behind a `#line <original-start>` so WARN `__LINE__`
  keys are the vmalloc.c lines; records `out/provenance.json`.
- `oracle_main.c` — the harness: environment stubs (cpumask/workqueue/
  mutex/spin/no-op seams), the fake `kmem_cache` (bump + LIFO + fail
  knob — the exact Rust `VaCache` mechanics), the WARN-site table, the
  ops interpreter (with the lifecycle guards) and the state dump.
- `gen_corpus.py` — 11 hand scenarios + 60 seeded fuzz scenarios (the
  shared op language; also replayed by
  `rust/mm/vmalloc/tests/va_alloc_oracle.rs`).
- `run.sh` — the pipeline + the ×8 determinism + the byte-diff.

## The slice boundary (what runs as REAL C)

`insert_vmap_area_augment`, `find_vmap_lowest_match` (+ the rb-tree
augment helpers incl. `rb_insert_augmented`/`rb_erase_augmented` #1),
`link_va`/`unlink_va`/`merge_or_add_vmap_area`, `augment_tree_
propagate_from`, `insert_vmap_area`, `find_va_links`,
`classify_va_fit_type`, `va_clip`, `va_alloc`, `__alloc_vmap_area`,
`is_within_this_va`, `find_vmap_lowest_match_check` (dead),
`preload_this_cpu_lock`, `size_to_va_pool`, `node_pool_add_va`,
`node_pool_del_va`, `node_alloc`, `alloc_vmap_area`, `free_vmap_area`,
`lazy_max_pages`, `reclaim_list_global`, `decay_va_pool_node`,
`kasan_release_vmalloc_node` (compile-only: KASAN_VMALLOC=n),
`purge_vmap_node`, `__purge_vmap_area_lazy`, `drain_vmap_area_work`
(#1), `free_vmap_area_noflush`, `__find_vmap_area`, `find_vmap_area`,
`find_unlink_vmap_area`, `encode_vn_id`/`decode_vn_id`/`is_vn_id_valid`
+ the `list.h`/`rbtree` pieces.

Harness COPIES (cited in oracle_main.c):
`reclaim_and_purge_vmap_areas` = mutex no-op + the seam counter + the
real `__purge_vmap_area_lazy`. The excluded leg
`purge_fragmented_blocks_allcpus()` is the per-cpu-blocks subsystem
(vmap_block/xarray — a separate unit); the harness pcpu state is empty
⇒ provably inert (RECORDED exclusion of this slice).

## Scripted seams (identically modeled in Rust)

- workqueue: `schedule_work`/`_on` = pending mark (re-schedule = the
  coalescing no-op; the counter counts EFFECTIVE enqueues);
  `flush_work` = run the func (the sequential deferred pass).
- `cond_resched`, `flush_tlb_kernel_range`, `pr_warn`, the notifier
  (`blocking_notifier_call_chain` writes the scripted `freed` and
  consumes it), `printk_ratelimit` = 1 (the recorded assumption), the
  kasan legs (KASAN=n stub shapes), `raw_smp_processor_id()` = the
  op-supplied cpu.
- locks: the C spin/mutex = no-ops (the single-threaded model — the
  same as the Rust sequential semantics).
- `seam_inject` (the Rust scripted reclaim hole) is NEVER armed in
  this corpus; the C side has no counterpart (RECORDED).

## Lifecycle guards (shared skip semantics)

Ops act only when the target object's CONTAINER matches the
precondition; a mis-ordered op prints `= skip` on both sides (never a
corrupt state). The container walk (`obj_state`: FREE/BUSY/LAZY/PURGE/
POOL/SLOTTED/ORPHAN/UNALLOC) is computed identically on both sides.
The lifecycle: BUSY --W--> FREE; BUSY --u--> dangling --z--> LAZY --
purge--> POOL|FREE; dangling --B/J/C-->. Infra ops (never kernel
calls): `C` (a fresh dangling object: cache-alloc + memset +
INIT_LIST_HEAD), `J` (script the `ne_fit_preload_node` slot), `H`/`B`
(pool pop/park — `H` is a real call; `B` guards ORPHAN-only), `Y`
(the preload call). `R` = full state reset (= `oracle_init` ≡ the
Rust `VmapAlloc::new` defaults + `last = -1`).

## WARN-site table (`WM` line, per-reset)

| slot | vmalloc.c line | site | counting |
|---|---|---|---|
| 0 | 1234 | `find_va_links` overlap | every |
| 1 | 1322 | `__unlink_va` RB_EMPTY_NODE | every |
| 2 | 1037 | `encode_vn_id` | ONCE (first fire keys the counter) |
| 3 | 1056 | `decode_vn_id` | ONCE |
| 4 | 1840 + 1987 | `va_alloc` clip-ENOMEM + `node_pool_del_va` sanity | ONCE, SHARED (the Rust `warn_pool_sanity` single latch — recorded merge) |
| 5 | 2469 | `free_vmap_area_noflush` list-busy | ONCE |
| 6 | 1018 | `find_vmap_node` oob | unreachable (the harness always passes a valid node; the Rust model has no counter — prints 0) |

An unregistered WARN line ABORTS the oracle.

## Divergences found + resolved (the differential's findings)

1. **cache zeroing** — the slice's real call sites are
   `kmem_cache_alloc`/`kmem_cache_alloc_node` (:1794/:1924/:2081: NO
   zeroing — a reused object carries its previous life's fields);
   `kmem_cache_zalloc` appears only at :5437 (`vmap_init_free_space` =
   the S op shape). The Rust model initially reset EVERY allocation →
   the stale-field V lines caught it. Fix (in the MODEL, the faithful
   direction): `va_heap::Heap::alloc_raw` (no-zero) for the alloc
   paths vs `alloc_va` (zalloc) for the seed/inject shape
   (`vmalloc/src/va_heap.rs`, M-B.22e).
2. **WARN_ONCE counter keying** — the kernel prints once, so the C
   counter keys on the FIRST fire per boot (reset); the Rust dump
   prints the `fired` latch for the once-sites, the raw counters for
   the multi-sites.
3. **`purge_fragmented_blocks_allcpus`** — excluded (above).
4. WARN slots 0/1/4/5 are unreachable UNDER THE GUARDS (the
   cross-container double-membership legs the guards exist to
   exclude); their WARN *evaluations* still execute (registered lines
   verified non-firing = the guards hold).

## Corpus + coverage (this run: DIFF-PASS 89503 lines, ×8 deterministic)

27 op kinds executed (A 591, u 388, z 411, S 292, E 92, F 96, T 84,
U 80, H 84, O 89, I 74, L 72, D 64, C 60, R 73, M 50, J 49, P 47,
K 46, Y 40, B 38, G 36, N 35, X 31, W 27, Z 29 …); results: 363 OK /
327 ERR / 445 miss / 247 guard-skip / …; V-state classes BUSY0-3,
FREE, LAZY0-3, POOL n.s, ORPHAN all observed; WM slots 2+3 fired;
SC seam/notifier/pr_warn/tlb/drain counters all nonzero; `GFP
3264 10240 781536` byte-equal ⇒ the C gfp pins ≡ the Rust
`GFP_KERNEL`/`GFP_NOWAIT`/`GFP_RECLAIM_MASK` constants.

## Status

**DIFF-PASS** (2026-12-18): 89503 dump lines byte-identical, oracle ×8
deterministic, Rust ×8 deterministic; `cargo test -p vmalloc` green,
workspace green, clippy `--no-deps` 0, kernel no_std check clean.
Evidence: `docs/evidence/mb22e-va-alloc-oracle-20261218/`.
