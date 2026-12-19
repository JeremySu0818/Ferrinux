# F.9a — resource core (`rust/kernel/resource`) — LANDED 2026-12-19

Obligation: docs/inventory/08-functional-obligations.md (F.9a row);
design: docs/design/f9-pci-notes.md §4 (unit decomposition).

## Scope

The `kernel/resource.c` tree core + `include/linux/ioport.h`
representation as a slot-table state machine, transcribed leg-by-line
with pinned citations (all line numbers line-verified against
`/home/jeremy/ferrinux-ref/linux` v7.3.9 on 2026-12-19):

* `__request_resource` (:189-215) — three out-of-root guards,
  sorted child-list insert, conflict return;
* `__release_resource` (:217-245) — the `release_child || !child`
  plain-splice vs the child re-home splice (the `release_resource`
  vs `remove_resource` API split, :314-321/:1075-1083);
* `__release_child_resources` (:246-267) — recursive unlink, range
  reset to `[0, size-1]`, flags kept;
* `__insert_resource` (:925-970) — containment-descent loop,
  exact-match break, `first == parent` conflict, `first == new`
  WARN leg, "Partial overlap? Bad, and unfixable" scan, child
  re-home wiring;
* `__request_region_locked` (:1315-1364) — BUSY/type-ext/desc
  derivation from the parent, descend-past-non-busy leg, iomem
  device-private warn leg, the `IORESOURCE_MUXED` condition with
  explicit out-of-model DETECTION (event bit) + honest `-EBUSY`;
* `__request_region` (:1375-1396) + `__release_region`
  (:1409-1447) — alloc/free, the `**p` link walk incl. the
  descend-past-container leg, exact-busy-match unlink, the
  "Trying to free nonexistent resource" pr_warn leg as an event.

`resource_size`/`resource_type`/`resource_ext_type`
(ioport.h:297-308), the full pinned `IORESOURCE_*` constant block
(ioport.h:37-75) and `enum io_resource_descriptor` (:136-147).

## Verification (commands + outcomes)

```
cd rust && cargo test -p resource        # 17/17 (raw output: resource-tests.txt)
cargo clippy -p resource --all-targets   # 0 warnings (incl. test targets)
cargo fmt -- --check                     # clean
cargo test --workspace                   # 841 passed / 0 failed (824 + 17)
```

No payload boot surface in this unit (F.9b wires it into the boot
stream), so no image/matrix artifacts here; `dist/` is unchanged
(22e7479d…, matrix f8c2 20/20 remains the active regression state).

## Gate lessons captured during this unit

* errno constants must be magnitudes when the code negates them at
  the call site (`-EBUSY`): first host execution caught the double
  negation (+16 vs -16) — same "provisional until first live run"
  pattern as the F.8c gate fixes; here the failing layer was the
  TEST expectation and one real transcription sign bug.
* `__release_region`'s C `**p` link genuinely needs the
  (holder, is_child) pair — the descend-past-container leg
  (:1438-1440) re-points `p` at `res->child`, which a
  sibling-only link model mis-splices.
