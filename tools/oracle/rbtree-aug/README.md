# M-B.20d rbtree-aug oracle differential — 2026-12-17

Evidence for the rbtree slice's core + augmented layer (M-B.20b/c,
`rust/lib/rbtree/src/lib.rs`): the **C-oracle differential** leg of the
dual-oracle verification strategy (design note
`docs/design/rbtree-slice.md` §6). lib/rbtree.c is SELF-CONTAINED —
the ideal oracle target (the M-B.11/13 pattern).

## What this directory is

`run.sh` orchestrates the differential:

1. **Generate** — `generate_oracle.py` extracts the baseline fragments
   from the FROZEN reference tree
   (`/home/jeremy/ferrinux-ref/linux`, v7.3.9 `d88db0afbbce`, read-only)
   by unique-anchor matching: 45 fragments — the color/pc constants +
   the callback-declaration macros (RB_DECLARE_CALLBACKS_MULTI :100-131 /
   _CBACKS :144-152 / _MAX :167-189) from `include/linux/rbtree_
   augmented.h`, the rb_parent/RB_EMPTY_NODE/RB_CLEAR_NODE/rb_entry
   macros + rb_first/rb_last/rb_link_node from `include/linux/rbtree.h`,
   the core (__rb_rotate_set_parents/__rb_insert/____rb_erase_color/
   __rb_erase_color/rb_insert_color/rb_erase/rb_next/rb_prev/
   rb_replace_node/the postorder family/the dummies) from
   `lib/rbtree.c`, the augmented inlines (rb_set_parent/_color/
   __rb_change_child/rb_insert_augmented/__rb_erase_augmented/
   rb_erase_augmented/__rb_insert_augmented) from the headers, and
   `va_size` (vmalloc.c:1071-1075). Every fragment is recorded in
   `out/provenance.json` (source + line range + anchor + sha256).
   Two anchors match a declaration line as a SUBSTRING (occurrence
   selections recorded): rb_insert_augmented (hits[0] = the
   __rb_insert_augmented extern decl, hits[1] = the definition) and
   rb_erase_augmented (hits[0] = the __ definition, hits[1] = the
   plain one). The tree is never modified.
2. **Compile** — `oracle_main.c` (harness: env stubs + harness copies
   + the corpus runner) + the generated fragments, unmodified bodies.
3. **Run** — the oracle processes the shared scenario corpus
   (`scenarios.txt`, 9 scenarios: 7 hand + 2 LCG) →
   `out/oracle-dump.txt` (the invariants guard every op — violation =
   exit 2).
4. **Rust side** — `cargo test -p rbtree --test rbtree_oracle_dump`
   runs the SAME corpus through the rbtree crate primitives + the
   vmalloc consumer-contract mirror → `out/rust-dump.txt` (via
   `FERRINUX_RBTREE_DUMP`, absolute path — cargo test's CWD is the
   package dir).
5. **Diff** — byte-compare the two dumps. Any mismatch = FAIL (exit 1);
   raw dumps + provenance are kept for evidence.

This is a differential EXPERIMENT using the original as oracle
(AGENTS.md); the oracle is test-only tooling and never enters the
kernel build (the payload integration is M-B.20f).

## Harness design (oracle_main.c)

- **Environment stubs**: `__always_inline` (guarded — glibc's
  sys/cdefs.h:595 also defines it), `unlikely`/`likely`,
  `WRITE_ONCE`/`READ_ONCE` (the kernel's `volatile typeof` cast shape —
  a naive `*(addr) = (val)` mis-types the rbtree core's every pointer
  WRITE_ONCE; found at build time, recorded), `EXPORT_SYMBOL`,
  `container_of` (the container_of.h:19-23 offsetof shape). Host
  LP64: the kernel's `unsigned long` == the host's — the C side runs
  the REAL pointer graph; the Rust side's index space is the MODEL;
  the differential compares OBSERVABLE state, not encodings.
- **Harness copies** (citations inline): `struct rb_node`/`rb_root`
  (rbtree_types.h:5-12/:16-18), `struct rb_augment_callbacks`
  (rbtree_augmented.h:27-31), `struct vmap_area` (vmalloc.h:71-89
  subset — va_start/va_end/rb_node/subtree_max_size; the list field
  :76 OMITTED — the list model = M-B.20e open item (i); the busy-tree
  union member + flags out of the slice). The MAX instantiation
  (vmalloc.c:1086-1087) verbatim — a macro INVOCATION, not a
  definition (the macros themselves are extracted fragments).
- **Fragment dependency order** (the generator's FRAGMENTS list): the
  macros/constants first; then rb_first/rb_last/rb_link_node; then the
  pc writers; then __rb_insert_augmented (the definition) BEFORE
  rb_insert_augmented (the inline wrapper); ____rb_erase_color +
  __rb_erase_color BEFORE __rb_erase_augmented/rb_erase_augmented (the
  wrappers call them). C requires definition-before-use; the order is
  load-bearing.
- **Excluded with citations** (design §3): rb_erase_linked
  (rbtree.c:449 — no vmalloc consumer), rb_replace_node_rcu (:558 —
  no RCU consumer), the *_cached variants (no cached-root consumer),
  __rb_change_child_rcu.
- **The invariants** (after EVERY op, both sides — violation = loud
  abort/panic, never silent): BST strictly increasing + root black +
  no red-red + uniform black height + parent-link consistency +
  subtree_max == max(size, children's subtrees) (the DEBUG-check shape
  vmalloc.c:1347-1372 — compute_subtree_max_size).

## Corpus discipline (scenarios.txt)

Grammar: `S <name> <family>` scenario header (the state RESETS on S —
both sides); `I <key> <size>` insert (the __link_va augment contract:
scalar set → link → rb_insert_augmented → subtree_max_size = 0
(vmalloc.c:1294) → propagate_from (:1409); va_start = key, va_end =
key + size); `M <key> <newsize>` scalar change + propagate (the AT7
semantics — the real vmalloc resize path __merge_or_add is M-B.20e,
recorded); `E <key>` erase (rb_erase_augmented + RB_CLEAR_NODE
:1319-1333); `R <victim> <newsize>` replace (the synthetic probe —
rb_replace_node + clear + propagate; vmalloc has no replace consumer);
`D` dump (D/F/L/P/N/V lines — the format documented in the file
header).

**Hand family (7 scenarios — every expected structure HAND-DERIVED
from the frozen C case diagrams first, the M-B.7c discipline):**

- `worked-example` — the vmalloc comment's tree (vmalloc.c:1374-1400:
  root 4, leaves 2/8): (a) M 4 2 → STABILIZE at the root ("no any
  modification required"); (b) M 2 1 → leaf-only ("updated only");
  (c) M 8 6 → leaf + root ("parent node becomes 4--6"). The AT7 pin
  mirrored at the corpus level.
- `case1-partial` — the AT2 shape (10/5/15/7): Case 1 (no rotate —
  the flips :131/:132/:135) + the partial propagate (3→7, 1→7, the
  root stabilized at 15).
- `case23-straight` — the AT3 shape (30/20/10): the Case 2-SKIP path
  (10 is 20's LEFT child — the tmp reassignment :139 — the M-B.20c
  core-bug site) + Case 3 (the right rotate at gparent; the rotate
  hook copy :294 shape: subtree[20] = 30).
- `erase-splice` — the AT4 shape (20/10/30, erase 20): the Case 2
  successor splice (the copy :294 + the rebalance-NONE + the
  propagate skip — start == stop).
- `iteration-replace` — 10/5/15/3/7 + the R 5 100 probe (the replace
  + the propagate-up: subtree[5] = 100, subtree[10] = 100) + the
  iteration probes (the N/V walks + the postorder P — the frozen
  rb_next_postorder :592-608 "already seen our children" variant).
- `erase-cases` — the RT5 shapes: (a) the RED leaf (Case 1
  rbtree_augmented.h:253-268 — the rebalance NONE, pc red :268);
  (b) the black leaf (Case 1 → the rebalance = parent →
  rb_erase_color Case 2 rbtree.c:261-291 — the sibling flip + the
  root recursion stop).
- `empty-boundary` — the empty-tree ops (the first D: no D lines,
  F -/L -/P -; the insert/erase round-trip).

**LCG family (2 scenarios — invariant-driven, the M-B.11c-c D22
precedent):** `r1-lcg-inserts-20` (the AT6c insert phase — 20 distinct
keys in [1, 10000), D after every insert) + `r2-lcg-interleaved-20`
(the FULL AT6c sequence — the same stream then the erase loop
`pick = next % live.len()`). Generated by `gen_corpus.py` (the
recurrence + seed + draw rules mirror the Rust `Lcg` EXACTLY —
s = s*1664525 + 1013904223 mod 2^32, seed 0xA1D7_0001); the corpus is
PRE-GENERATED + committed (both sides consume the file; no runtime
LCG).

The C oracle output matched every hand derivation (the worked-example
a/b/c states, the Case-1 flips, the rotate copy, the splice values,
the postorder sequences). The Rust side then had to match the C side
byte-for-byte — and DID on the first full run (2136 dump lines; the
harness build-time defects — the WRITE_ONCE shape, the fragment order,
the struct order — are harness-side, recorded above; the ALGORITHM
transcriptions (M-B.20b/c) needed no change — the M-B.20c core fix
predates this unit).

## Design boundary (recorded)

- **Mirror-vs-payload layering**: the Rust dump side mirrors the frozen
  C consumer contract on top of the crate primitives; the payload's
  M-B.20f integration (mb20 — vmap_init_free_space) is the same
  transcription reviewed against the same citations. The differential
  verifies the ALGORITHMS + the augmented consistency; the layering
  residual (mirror vs payload drift) is recorded with trigger: the
  M-B.20f payload integration (the boot matrix ×8 gates it).
- **The M op is synthetic** (the AT7 semantics): the real vmalloc
  resize path (__merge_or_add_vmap_area — the coalescing) lands at
  M-B.20e with its own oracle leg (the list model — open item (i)).
- **The R op is synthetic** (no vmalloc replace consumer — the
  primitive is pinned RT7 + exercised here against C).
- **The slot/id spaces differ** (the C pool array vs the Rust id
  array; neither reuses slots) — the dump is KEY-based, so the
  encodings never surface.

## How to run

```sh
./run.sh                 # default out dir; FERRINUX_REF_LINUX override
./run.sh /tmp/some-out   # custom out dir
```

Dependencies: python3, gcc (host), cargo (workspace `rust/`). The Rust
side runs the dump test target (`rbtree_oracle_dump`; the other rbtree
targets report filtered-out and pass).

## Evidence

- `out/oracle-dump.txt` / `out/rust-dump.txt` / `out/diff.txt` /
  `out/provenance.json` / `out/oracle_generated.c` — raw artifacts.
- Formalized copies + run log:
  `docs/evidence/mb20d-rbtree-aug-20261217/`.