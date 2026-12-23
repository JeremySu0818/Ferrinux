# Ctor in-place execution (alloc_from_new_slab)

Part of the `ctor` obligation (dependency register). The row's
work item — remove the 4096-byte scratch limit and match the
constructor ordering against the freelist commit — is
implemented; closure still waits on [`backing`](../../inventory/dependency-tracking.md)
(the bounded chunk pool itself).

## Upstream branch (pin v7.3.9)

`alloc_from_new_slab` (mm/slub.c:4484-4525) takes each object
through `next_slab_obj` (:4503-4506) — which runs
`setup_object` (:2796-2806), calling `s->ctor(object)` directly on
the object address — then sets `slab->inuse` and calls
`build_slab_freelist` (:4508). `build_slab_freelist`
(:3702-3722) visits each freelist object through `next_slab_obj`
(its ctor runs on visit) and only then `set_freepointer`s the
PREVIOUSLY visited object. Consequences: a ctor may overwrite its
whole object (any size, including its own `s->offset` slot) — each
chain link is written after the link's object finished its ctor.

## Reproduced mismatch (before)

`before-ctor-interleave.log`: the model built the whole freelist
first, then ran a scratch-buffered ctor (`[0u8; 4096]` copy-in/
copy-out per object). Two failures through the real
`alloc_from_new_slab` caller:

1. A full-stride ctor clobbered the already-written chain links —
   `get_freepointer` decoded `0xA5A5A5A5A5A5A5A5` →
   `ObjectOutOfRange` (freelist corruption upstream cannot
   produce).
2. A 4480-byte object (order-1 slab) failed loud with
   `CtorObjectTooLarge(4480)` — a model-only bound (upstream
   `s->ctor(void *)` has no size bound).

## Fix

- `SlabTable::chunks` is one flat `[u8; PAGE_SIZE *
  BACKING_PAGE_CAP]` array, so a slab's backing run is one
  contiguous slice; `SlabTable::object_bytes_mut(idx, obj)` hands
  out the object's whole stride in place (the `s->ctor(object)`
  window).
- `alloc_from_new_slab` runs each taken object's ctor at take time
  (mirroring the `next_slab_obj` loop) and passes `s.ctor` into
  `build_slab_freelist`, which runs each visited freelist object's
  ctor BEFORE writing the previous object's link — the exact
  upstream visit/link interleave.
- `SlabError::CtorObjectTooLarge` removed (no caller; the scratch
  buffer is gone). The preflight `out`-capacity and
  partial-capacity checks stay before any mutation (the row's
  failure-unwind requirement — no ctor failure path remains).
- Sheaf-refill coverage: `__refill_objects_node`-side takes and the
  bulk path (sheaf.rs:1804, :2223) go through the same
  `alloc_from_new_slab`, so refills construct through the identical
  path.

## Tests

`ctor_cannot_clobber_a_later_written_freepointer` (full-stride
ctor, `s.offset` inside the pattern: head 2→…→15→NULL intact,
pattern present outside the link slot) and
`ctor_above_4k_scratch_runs_in_place` (4480-byte object, order 1)
in `rust/mm/slub/tests/slab_tests.rs`; the pre-existing
`ctor_runs_over_fresh_slab_objects` gate re-passes unchanged.

Gates: `after-ctor-interleave-slub.log` (176) and
`after-ctor-interleave-workspace.log` (1721), fmt + clippy clean
(2026-12-23). The payload was not rebuilt for this change; the
slub payload matrix is separately pending (host-load portprobe
drift, see [reclaim](../reclaim/README.md)).

## Open

`backing` (owned page storage replacing the bounded pool) gates
closure; pool/large rechecks consume this fix.
