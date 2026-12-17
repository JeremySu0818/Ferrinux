# M-B.21d evidence — the xarray mutation-slice oracle differential (2026-12-18)

The C-oracle differential for the Rust xarray mutation mirror
(`rust/xarray/`, x.1–x.4): the frozen baseline `lib/xarray.c`
mutation core (`xa_lock_type`→`xas_init_marks`, :33–961: the marks,
the ENOMEM legs, the allocs, the MULTI-gated `xas_size/xas_max`,
expand/create/create_range, shrink/delete/free_nodes, `update_node`,
`xas_store`, the mark ops) + the `xa_load/__xa_erase/__xa_store`
wrappers (:1617–1746) + `radix_tree_node_rcu_free` + the whole
`include/linux/xarray.h` + the gfp bit arithmetic + the FROZEN 21c
RCU enqueue/batch fragment set (the shared seam per
`docs/design/rcu-callback-slice.md` §3 — the same 29 anchors, now
41 fragments total), compiled verbatim on the host (harness
`tools/oracle/xarray/` — the 21c environment model plus the
`xa_node` slab-pool LIFO + fail-knob mirror and the scripted GP step)
and driven through the SAME concrete corpus as the Rust mirror
interpreter (`rust/xarray/tests/oracle_dump.rs`).

## Result

**DIFF-PASS: 21135 dump lines byte-identical, 8 repeats per side,
19 scenarios / 2158 ops** (`oracle-dump.txt.gz` vs `rust-dump.txt.gz`
— uncompressed sha256 `0300a8bc26923899…139a` BOTH sides per
`dump-sha256.txt`; `diff.txt` empty; `provenance.json` = the 41
frozen fragments' anchors/line-ranges/sha256 + the reference-config
pins (incl. XARRAY_MULTI=y, BASE_SMALL/LOCKDEP/KASAN_HW_TAGS unset)
+ baseline `linux-stable-v7.3.9@d88db0afbbce`). The C binary exits 0:
the nocb/invoke_core/fqs seam counters stayed 0 and
accel_unlocked == note_gp.

Records per op: `O` (op idx, op, ret — entry-tokened for S/R/L/O,
raw hex for C/G —, head token, xa_flags, the cache counters
`n_alloc n_free n_fail fail_next nfree`, `n_cbs gp_clock gp_seq[1]
gp_seq[2]`, warn) + the DFS ` T` node lines (id shift count
nr_values offset parent-tag tags[0..2] + 64 slot tokens) + the ` K`
pending-callback node-id chain + ` E`.

## What this differential proved (beyond the host battery)

- x.4 (`xas_store`/`xas_expand`/`xas_create{,_range}`/`xas_shrink`/
  `xas_delete_node`/`xas_free_nodes`/the ENOMEM retry legs, the
  multi-index order 7/12/18 stores, the track-free ZERO-entry
  substitution + mark aggregate legs) is behaviorally identical to
  the frozen baseline through 2158 scripted ops, INCLUDING the
  node-identity-sensitive LIFO cache-reuse order (pool ids in every
  dump line) and the call_rcu/GP two-step node-free choreography.
- THREE divergences were found and fixed before this pass:
  1. `__GFP_BITS_SHIFT`: the frozen `___GFP_LAST_BIT` enum is 24 at
     the pinned defconfig (LOCKDEP=n drops 1 member, KASAN_HW_TAGS=n
     drops 2); the mirror's 27 (a LOCKDEP=y-era reading) shifted the
     `XA_FLAGS_MARK` aggregate bit, diverging the `xas_shrink`
     aggregate-CLEAR leg. Fixed in `rust/xarray/src/lib.rs`
     (constant + doc) and the two 1<<27-era host pins.
  2. `IS_ENABLED(CONFIG_XARRAY_MULTI)` must evaluate TRUE (the
     sibling-entry collapse in `xas_load`/`xa_is_sibling`/the
     MULTI-gated inline legs) — the 21c harness's blanket
     `IS_ENABLED -> 0` was replaced with the kernel `kconfig.h`
     `config_enabled` scheme, every consulted config pinned against
     the reference `.config`.
  3. The dump grammar itself: pointer-valued returns (a multi-store
     replacing the root subtree returns the old node entry) and the
     plain-pointer `parent` field must be tokenized via the pool
     range — raw addresses are binary-relative and undiffable.
- The faithful `xas_clear_mark` walk-stop semantics (phantom
  `node_mark_all` bits on unused slots keep `node_any_mark` true, so
  the walk never escapes the leaf) — the aggregate stays SET through
  the stores; only the shrink leg clears it (and only when the
  promoted slot-0 mark is clear).

## Scope note

The xarray crate is not payload-linked at this phase (rbtree/llist/
rcu precedent): crate-only verification, no boot gate. The GP
machinery remains the tracked seam (design §3): the scripted
`xa_gp_step`/`gp_step()` is the shared rcu_core analogue on both
sides, as proven for the segcblist functions by 21c.

## Verify

```
sh tools/oracle/xarray/run.sh            # regenerates out/ + DIFF-PASS
cd docs/evidence/mb21d-xarray-oracle-20261218
gunzip -c oracle-dump.txt.gz | sha256sum # == 0300a8bc…139a
gunzip -c rust-dump.txt.gz   | sha256sum # == 0300a8bc…139a
```
