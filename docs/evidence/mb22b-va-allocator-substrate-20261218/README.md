# M-B.22b evidence — the vmap_area allocator substrate (2026-12-18)

The first implementation pass of the vmap_area allocator slice (design
`docs/design/vmap-area-allocator.md`): the multi-container heap
substrate (`rust/vmalloc/src/va_heap.rs` — the list.h op set + the
(tree, head)-parameterized wrapper family + the `vmap_area_cachep`
model + the `VaHeads` head table), the `VmapAreaState` DELEGATION
refactor, and the allocator class (`rust/vmalloc/src/vmap_alloc.rs` —
the `vn_id` codecs :1029-1067, the node geometry :993-1006, the pool
family :1932-1998 + `node_alloc` :2004-2029).

## Gates

- **va-wrapper oracle re-run (the refactor gate): DIFF-PASS, 670 dump
  lines byte-identical** — the frozen M-B.20e.2 C oracle drove the
  refactored `VmapAreaState` (delegation to `va_heap`) and the dump is
  unchanged. `bash tools/oracle/va-wrapper/run.sh`.
- **Host battery: `cargo test -p vmalloc` 37** (16 NEW
  `tests/va_pool_tests.rs`: the codec round-trips + wrap/invalid legs,
  the pool idx boundaries + the size-0 underflow, the head-insert
  LIFO order, the alignment-MISS rotation (hand-pinned 3-cycle), the
  3 sanity-WARN err legs (entry STAYS, len unchanged), the node_alloc
  single-node/bounds fallbacks + the cpu→node routing + the ENCODED
  vn_id returns, the head-table index scheme (disjoint, all
  self-linked), the list-op semantics (add/add_tail/move_tail/
  del_init/replace_init walks pinned), the fail knob + LIFO reuse, a
  400-op fuzz with the per-pool len≡walk invariant) + the 21
  pre-existing. **Workspace: 475 passed, 0 failed.**
- **clippy `-p vmalloc --all-targets --no-deps`: 0**; **`cargo check
  --target x86_64-unknown-none`: clean**.
- **Boot matrix ×8 ALL DIFF-PASS** (the payload LINKS the vmalloc
  crate — `VmapArea` gained the `flags`/`vm` fields, growing
  `MB20_VA_STATE` 256 B → **352 B** (.data, nm-verified via
  `readelf`-adjacent `nm -S`: `0x160`; the payload file size UNCHANGED
  614568 — absorbed by section padding): image
  `96ed13696fbed7d369e2783fe2f0a51e16d1488461fa8632cf123d4a12ebd01c`,
  record `build-record-mb22b.json`): reg ×4 `compare_boot.py` strict
  (7/7 conditions each) + flag ×4 `check_meminfo.py` [1]-[4] +
  `check_zonemap.py`; 8/8 RAN-TO-END; 0 panic/"Failed to allocate"
  markers.

## Files

- `build-record-mb22b.json` — the xtask image build record.
- `ferrinux-mb22b-{reg,flag}-{256,512,2048,4096}-*.log[.meta]` — the
  boot captures.
- `compare-{reg,flag}-*.txt` — the comparison outputs (12 verdicts).

## Scope notes

- The `VmapArea` record widened to the C's `flags` (vmalloc.h:74 — the
  vn_id composite home) + `vm` (:71) fields — additive; the 20e-era
  dumps never printed them, the oracle re-run confirms byte identity.
- The head-ref model (bit-31 tagged head slots) is the multi-head
  generalization of the 20e.1 `LIST_HEAD` sentinel; the single-head
  `HeadSlot` impl preserves the legacy semantics exactly (the oracle
  gate).
- The transients (DECAY/LOCAL heads) are single slots — SAFE under the
  sequential scripted purge/decay choreography (design §4.2, re-
  checked in 22d).
- `node_alloc`'s `(Option<u32>, u32)` return: the fallback leg returns
  vn_id 0 UN-encoded (:2010/:2016-2019 — the distinction from the
  pool-miss leg's ENCODED vn_id is pinned by the tests).

## Verify

```sh
bash tools/oracle/va-wrapper/run.sh          # DIFF-PASS 670
cd rust && cargo test -q -p vmalloc          # 37
cargo clippy -q -p vmalloc --all-targets --no-deps   # 0
grep -h VERDICT docs/evidence/mb22b-va-allocator-substrate-20261218/compare-*.txt  # 12 DIFF-PASS
```
