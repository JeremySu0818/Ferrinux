# M-B.7c initrd-relocate oracle differential — 2026-12-17

Evidence for the initrd relocate branch (payload hard path, M-B.7b;
`rust/arch/x86/kernel/kernel-x86-64/src/main.rs` `mb5c_memory_accounting` +
`panic_model_no_ramdisk_room`) and the memblock allocation primitives
(M-B.7a, `rust/mm/memblock/src/alloc.rs`): the **C-oracle differential**
leg of the dual-oracle verification strategy (design note
`docs/design/x86-memory-slice.md` §3.6).

## What this directory is

`run.sh` orchestrates the differential:

1. **Generate** — `generate_oracle.py` extracts the baseline fragments
   from the FROZEN reference tree
   (`/home/jeremy/ferrinux-ref/linux`, v7.3.9 `d88db0afbbce`, read-only)
   by unique-anchor + brace-balanced matching: 34 fragments from
   `include/linux/memblock.h`, `mm/memblock.c`, `arch/x86/kernel/setup.c`
   and `arch/x86/mm/init.c` (the flow functions `get_ramdisk_image`,
   `get_ramdisk_size`, `relocate_initrd`, `early_reserve_initrd`,
   `reserve_initrd`, `pfn_range_is_mapped`; the memblock list engine
   `memblock_add_range`/`insert_region`/`merge_regions`/`remove_region`/
   `isolate_range`/`remove_range`/`cap_size`; the allocator
   `__next_mem_range_rev`/`__memblock_find_range_top_down`/
   `memblock_find_in_range_node`/`memblock_prep_allocation`/
   `memblock_alloc_range_nid`/`memblock_phys_alloc_range`; the
   reservation inlines; `should_skip_region`). Every fragment is recorded
   in `out/provenance.json` (source file + line range + anchor + sha256
   of the extracted text). Dual-definition sites (`early_reserve_initrd`/
   `reserve_initrd` exist twice in setup.c — the `CONFIG_HAVE_INITRD_EARLY`
   variant and the plain one) are selected by recorded occurrence index
   (the plain variant, #0 — the slice's config does not define
   HAVE_INITRD_EARLY; `occurrence_selections` in provenance.json). The
   tree is never modified.
2. **Compile** — `oracle_main.c` (harness: env typedefs, globals with
   citations, loud-abort stubs, printk capture, panic→canonical-record
   + longjmp) + the generated fragments, unmodified bodies.
3. **Run** — the oracle processes the shared scenario corpus
   (`scenarios.txt`, 18 scenarios) → `out/oracle-dump.txt`.
4. **Rust side** — `cargo test -p memblock scenario_corpus_differential_dump`
   (`rust/mm/memblock/tests/initrd_oracle_dump.rs`) runs the SAME corpus
   through the memblock crate primitives + a clearly-labeled mirror of
   the frozen control flow → `out/rust-dump.txt` (via
   `FERRINUX_MEMBLOCK_DUMP`, absolute path — cargo test's CWD is the
   package dir).
5. **Diff** — byte-compare the two dumps. Any mismatch = FAIL (exit 1);
   raw dumps + provenance are kept for evidence.

This is a differential EXPERIMENT using the original as oracle
(AGENTS.md); the oracle is test-only tooling and never enters the
kernel build (the payload's inline branch is the kernel-side
transcription; see "Design boundary" below).

## Harness design (oracle_main.c)

- **Environment copies, not extracts**: `u64`/`u32`/`phys_addr_t`
  typedefs (LP64-equivalent; citations inline), `struct memblock_region`
  / `memblock_type` / `struct memblock` mirrors of the baseline layouts
  (memblock.h:56-112/132-143 ranges cited per field group), config facts
  pinned from the reference defconfig
  (`/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config`:
  NUMA=y, PHYS_ADDR_T_64BIT=y, NODES_SHIFT=6 → MAX_NUMNODES=64,
  MEMORY_HOTPLUG not set, ARCH_KEEP_MEMBLOCK not set,
  RANDOMIZE_MEMORY=y). The harness copies are compile-verified against
  the extracted fragments (the fragments' uses pin the shapes).
- **Loud-abort stubs** (e820-oracle precedent — reaching one = the
  scenario/corpus violated a recorded fact = harness bug, never silent
  success): `memblock_double_array` (fixed-array capacity headroom),
  `memblock_set_current_limit`/bottom-up writers, `kzalloc_node`/
  `slab_is_available` (slab never up in early boot), `virt_to_phys`,
  `__free_reserved_area` (post-buddy branch unreachable),
  `__memblock_find_range_bottom_up` (memblock.bottom_up == false,
  memblock.c:138 sole writer — design §3.6 decision 3).
- **printk capture**: level-prefix strip (`<6>` etc.) so the dump
  carries message text only; the canonical decision record is what the
  differential compares (design §3.6 decision 5 — the payload's actual
  panic emission is the FERRINUX-PANIC-MODEL marker; the dump compares
  the decision, not the emission text).
- **panic → canonical message record + longjmp**: the scenario ends
  after the dump line; the baseline's panic does not return, and the
  corpus never continues past it.
- **copy_from_early_mem stub → success** (design §3.6 decision 4 — the
  slice does not manage memory contents; the prints depend only on the
  decisions).
- **Compile flags** (documented deviations, extracted code unmodified):
  - `-Wno-format`: the kernel's `%llx`/`%pa` shapes are LP64-equivalent
    on host but glibc's checker complains (e820-oracle precedent).
  - `-Wno-unused-variable`: the harness's `memblock_dbg` no-op
    (oracle_main.c) drops the ONLY use of the frozen fragments'
    debug-only `end` locals (memblock.c `__memblock_reserve`/
    `memblock_remove_range`/`memblock_add` bodies) — a host-side
    artifact of the stub, not a code change.
  - The `end_rgn` maybe-uninitialized warning from the FROZEN
    `__memblock_add_range` flow is deliberately NOT suppressed (gcc's
    host analysis of frozen code; benign — verified by hand: the
    two-pass `repeat` structure (memblock.c:644-707) assigns
    `end_rgn` at both `nr_new++` sites whenever `insert` is true, and
    the merge at :705 is reached with `nr_new > 0 && insert` only on
    the second pass, where every increment assigned it; gcc cannot
    prove the cross-`goto` correlation. Recorded here rather than
    hidden.)

## Corpus discipline (scenarios.txt)

Grammar: `S <name> initrd` scenario header; `L <loader>` zeropage
type_of_loader (default 0xB0 = QEMU's loader byte, setup.S:35);
`R <addr> <size>` baseline memblock_reserve lines (applied BEFORE
early_reserve_initrd — the baseline's 64K-low reservation
setup.c:819 precedes the initrd reservation :821; union result is
order-independent); `M <addr> <size>` memory-list ingestion results
(memblock_add); `I <image> <size>` zeropage ramdisk fields; `X <ext_image>
<ext_size>` ext fields; `P <start> <size>` phys_initrd fallback fields.

18 scenarios covering: the boot-captured golden easy path (2048M +
256M — the RAMDISK line must reproduce
`tests/golden/reference-defconfig-boot.log` verbatim), zero-padded
small addresses (`%#010llx` formatter path), top-down relocation
(hand-derived candidate 0x7ffdd000), fragmented free space, undersized
top-range skip (relocate lands in a lower fragment — hand-derived
0x7ffbf000), alloc-failure panic (size 8192 + 4096 records),
empty-memory hard path (sentinel coincidence recorded below), the three
guard conditions (no loader / no image / no size), the phys_initrd
fallback (easy + hard), >32-bit ext fields, straddle-gap reservations,
>4G memory, initrd inside the 64K-low reservation (the old-reservation
surgery: overlap add inert + phys_free split), and non-page-aligned
size (the RAMDISK-line-vs-Allocated/Move-vs-phys_free extent asymmetry,
setup.c:376-377 vs :336-337 vs :389).

Every scenario's expected decision structure was HAND-DERIVED from the
frozen algorithms first; the C oracle output matched every derivation
(golden RAMDISK line, padded 0x00002000, 0x7ffdd000/0x7ffbf000
candidates, skip-path 0x1000, panic sizes 8192/4096). The Rust side
then had to match the C side byte-for-byte — and DID, after the
differential caught a real defect (below).

## DEFECT FOUND + FIXED by this differential (2026-12-17)

Scenario `hard-initrd-in-64k` mismatched on the FIRST Rust run: the
M-B.5c `RegionList::remove` single-pass write-index reconstruction
CLOBBERED unread slots when a region split into two fragments inside
one remove() and the write index caught up to the read index (three
identical fragments instead of the correct excision result). The C
oracle was correct. `remove` was rewritten as a faithful two-phase
port of the baseline (`memblock_isolate_range` split dance incl. the
`idx--` reprocess + descending `memblock_remove_region`,
memblock.c:812-870/:364-379/:872-885 — `rust/mm/memblock/src/region.rs`),
and the scenario was pinned as the regression test
`remove_split_clobber_regression` (`rust/mm/memblock/tests/memblock_tests.rs`).
`remove` is now fallible (`Result<(), MemblockError>` — the fixed-array
NoRoom bound, add() precedent); `phys_free` discards the Result the
same way the baseline caller does (setup.c:389). Post-fix: 18/18
scenarios byte-identical (159 dump lines).

This is the dual-oracle method earning its keep: the defect was latent
since M-B.5c ("provided for completeness", never exercised — the M-B.5c
corpus had no phys_free-split case) and the boot level could never
reach it (the fixed QEMU harness always places the initrd inside RAM —
decision 7).

## Design boundary (recorded)

- **Mirror-vs-payload layering**: the Rust dump side mirrors the frozen
  C control flow on top of the crate primitives; the payload's inline
  branch (`mb5c_memory_accounting`) is the same transcription reviewed
  against the same citations. The differential verifies the
  ALGORITHMS + decision structure; the layering residual (mirror vs
  payload drift) is recorded with trigger: a boot-reachable hard-path
  scenario (custom-loader unit) or any future edit to either side
  without the other. The easy path is boot-gated by the M-B.6c/M-B.7b
  regression runs.
- **Boot level is regression-only** (decision 7): the hard path is
  BOOT-UNREACHABLE under the fixed QEMU harness (the initrd always
  lands inside RAM → easy path). The M-B.7b boots
  (`ferrinux-mb7b-reg` + `ferrinux-mb7b-flag-2048`,
  `/home/jeremy/ferrinux-ref/qemu-logs/`) prove the easy path is
  untouched (zero relocate/panic lines; strict + content DIFF-PASS);
  the C-oracle leg is the hard-path differential evidence.
- **List comparison = union coverage**: the dump compares the lists as
  sorted/disjoint/minimal region sequences (the Rust `RegionList` is
  already minimal); the C side interval-merges its raw list before
  emitting. Flag-sensitive merge grouping (memblock.c:535-562 merges
  only same-node+same-flag adjacent regions) is observationally inert
  for this flow (all regions MEMBLOCK_NONE, nid MAX_NUMNODES/
  NUMA_NO_NODE per the ingestion inlines) — recorded.
- **Empty-memory-hard sentinel coincidence**: the `empty-memory-hard`
  scenario (no memory regions) makes `highest_region_end` return 0 →
  the alloc bound is 0 → alloc fails → the panic record. The C and Rust
  sides agree because both model the bound as the highest region end
  (decision 2); the coincidence (bound 0 ≡ no room) is recorded, not
  hidden.
- **phys_initrd fallback**: modeled by BOTH sides here (corpus-level);
  the payload's own `get_ramdisk_image/size` mirrors document the
  fallback as 0-in-this-slice (never set under the QEMU harness —
  main.rs citation). The fallback differential is corpus-level only;
  a boot-level fallback test needs a custom loader (recorded, same
  trigger class as the boot-path sentinel differential).

## How to run

```sh
./run.sh                 # default out dir; FERRINUX_REF_LINUX override
./run.sh /tmp/some-out   # custom out dir
```

Dependencies: python3, gcc (host), cargo (workspace `rust/`). The Rust
side runs the whole memblock test suite filter
(`scenario_corpus_differential_dump` selects the dump test; the other
targets report filtered-out and pass).

## Evidence

- `out/oracle-dump.txt` / `out/rust-dump.txt` / `out/diff.txt` /
  `out/provenance.json` / `out/oracle_generated.c` — raw artifacts.
- Formalized copies + run log:
  `docs/evidence/mb7-initrd-relocate-20261217/`.
- Boot regression (easy path): `ferrinux-mb7b-reg` +
  `ferrinux-mb7b-flag-2048` logs in
  `/home/jeremy/ferrinux-ref/qemu-logs/` (meta `<tag>.log.meta`);
  evidence-dir copies + compare report alongside.