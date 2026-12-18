# F.3a — the buddy OBJECT core (struct page / zones / free_area)

**Date:** 2026-12-19 · **Unit:** F.3a (docs/inventory/08-functional-obligations.md)
**Tree:** pinned v7.3.9 `d88db0afbbce`

## What landed

Real-object buddy core in the `buddy` crate (library only — no
payload behaviour change; the object core is dead code in the image
until the F.3b/F.3d wiring):

- `rust/mm/page_alloc/src/obj.rs` — `#[repr(C, align(16))] PageObj`,
  the DWARF-pinned 64-byte `struct page` (offsets + page-flag /
  page_type / refcount semantics; the VM_BUG colliders live).
- `rust/mm/page_alloc/src/store.rs` — `PageArena`: the flat
  SPARSEMEM_VMEMMAP pfn↔address translation + the `&page->buddy_list`
  list-key semantics.
- `rust/mm/page_alloc/src/objfree.rs` — `ZoneObj`/`FreeArea` (72 B),
  the list.h primitives over slot keys, `account_freepages`,
  `__add/__del_page_from_free_list`, the FULL `__free_one_page`
  merge loop (+ `buddy_merge_likely`, `change_pageblock_range`),
  `free_one_page`/`split_large_buddy`, `__free_pages_prepare`
  (non-debug effect subset), `__free_pages_core`, `memmap_init` +
  `init_unavailable_range` (pfn_valid section model),
  `memmap_init_reserved_pages`, `memblock_free_all`; the NR_FREE_PAGES
  / managed / totalram / NR_FREE_PAGES_BLOCKS / nr_free_highatomic /
  highest_memmap_pfn counters.

## Layout oracle

`/home/jeremy/ferrinux-ref/builds/btf-20261218T135138Z/` — the pinned
defconfig + `CONFIG_DEBUG_INFO_DWARF_TOOLCHAIN_DEFAULT` (BTF NOT
enabled — BPF_SYSCALL absent from the pinned config; gdb DWARF used
instead). Pins extracted with `gdb -batch -ex "ptype /o"`:

- `struct page` 64 B: flags@0, buddy_list next@8 prev@16,
  mapping@24, index@32, private@40, page_type@48, _refcount@52,
  align 16 (`CONFIG_HAVE_ALIGNED_STRUCT_PAGE=y`).
- `struct free_area` 72 B (free_list[4]@0, nr_free@64).
- `struct zone` full layout captured (boot-slice members mirrored).

Flag encoding pins (bounds.h + .config): NR_PAGEFLAGS 22,
ZONES_PGSHIFT 56/2 bits, NODES_PGSHIFT 58/6 bits, ZONEID (flags>>56)
& 0xff, PG_reserved 13, PGTY_buddy 0xf0<<24, CHECK_AT_PREP
(1<<22)-1, MIGRATE_HIGHATOMIC = MIGRATE_PCPTYPES = 3,
MIGRATE_TYPES 4.

## Verification

1. **Oracle TRIANGLE** — `tools/oracle/buddy-free/run.sh` gained the
   third leg (`FERRINUX_BUDDYOBJ_DUMP`, `rust-obj-dump.txt`):
   C oracle == count model == OBJECT model, 558 dump lines
   byte-identical over the 8-scenario corpus. Run log:
   `run.log` here; dumps: `oracle-dump.txt`, `rust-dump.txt`,
   `rust-obj-dump.txt`, `diff.txt` (empty), `diff-obj.txt` (empty).
2. `rust/mm/page_alloc/tests/buddy_obj_tests.rs` — 9 tests (layout
   pins; page-state semantics; pinned 16 MiB free case; the
   object-vs-count per-(zone,order,mt) LIST-ORDER differential over
   7 geometries; hole/reserved page states; both buddy_merge_likely
   FPI_NONE legs with pinned geometries; corrupt-list guard).
3. `rust/mm/page_alloc/tests/buddy_obj_oracle_dump.rs` — the
   third-leg dump (corpus grammar re-parsed independently).
4. Gates: buddy clippy 0 (baseline e820 11 / bootparam 1 unchanged);
   workspace 77 suites / 570 tests / 0 fail; payload clippy exactly
   the 8-baseline; matrix `f3a-a` **20/20** on image
   `sha256 3df4faa017ec5252b562792225c32632c928b812ddc1ad7a39a899302ee6eb15`
   (boot path unchanged by design).

## Bugs caught by the differential

- Link VALUES must be the `&page->buddy_list` FIELD address
  (`page + 8`) — not the page base (the first run tripped
  CorruptList on ARENA_BASE+8).
- The merge loop must call the BARE `__del_page_from_free_list`:
  `account_freepages(+nr)` fires ONCE per free at the loop top; the
  accounted del variant is the rmqueue-path entry (first run showed
  NR_FREE_PAGES = 2048 for 4096 freed).

## Status classification

F.3a = FUNCTIONAL LIBRARY, verified (oracle triangle + 10 new tests),
NOT yet the payload's live path. The payload buddy path (mb11/mb12)
is UNCHANGED; F.3b wires the arena into the payload (memblock-
allocated), F.3d re-earns the consumers (Memory: line counters,
mb9 zone lines, mb12 gates) from the object path.
