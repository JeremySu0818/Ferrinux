# SLUB writable backing — evidence

Pin: Linux stable v7.3.9 `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`
(`docs/provenance.md`; reference HEAD verified before the change).

## What changed

`rust/mm/slub/src/slab.rs` now gives every live slab real writable
storage: a contiguous run of `1 << order` pages claimed from a
128-page first-fit chunk pool (`BACKING_PAGE_CAP`), zeroed on claim
and released/zeroed on `free_slab`. Freepointers are stored in that
backing at `object + s->offset` as a u64 address (slub.c:558-577);
the former side-table `next` array is gone. `allocate_slab` fails
loud before touching the buddy for orders above
`MAX_BACKING_ORDER` (3 = reference `slub_max_order`) and returns the
buddy page when a post-buddy `insert` fails. `free_slab` returns the
buddy page before unaccounting/removing, so a buddy error leaves
entry, backing and vmstat untouched. `alloc_from_new_slab`
preflights output-buffer and partial-list capacity before mutating
`inuse`/the freelist.

## Host tests

```sh
cargo test --locked -p slub --manifest-path rust/Cargo.toml
# 120 passed, 0 failed (slab_tests 18, incl. new bk1-bk4)
```

New pins (`rust/mm/slub/tests/slab_tests.rs`):

- `bk1_write_read_and_recycle_backing` — consumer writes a full
  64-byte object and reads it byte-exact; freepointer bytes decoded
  from raw backing; out-of-range writes atomic; `free_slab` releases
  backing and returns the pfn; re-allocation reuses the pfn with a
  rebuilt freelist.
- `bk2_allocate_failure_unwinds` — geometry overflow returns the
  buddy page (vmstat/table untouched); order > 3 fails before the
  buddy is touched.
- `bk3_alloc_from_new_slab_preflights` — short `out` buffer and full
  partial list rejected with `inuse`/freelist untouched.
- `bk4_backing_pool_exhaustion_and_release` — 16 order-3 slabs
  exhaust the pool; release frees chunks for the next insert.

A further consumer test, `sf10_backing_through_sheaf_free`
(`rust/mm/slub/tests/free_tests.rs`), writes an object allocated
through the sheaf path, frees it via `kmem_cache_free`/`__slab_free`
(pfmemalloc slow path), decodes the merged freepointer from raw
backing, re-takes the same object and rewrites it.
`cargo test --locked --workspace` (rust/): 1645 passed, 0 failed.

`cargo clippy --locked -p slub --all-targets` is clean for `slub`
(remaining warnings are pre-existing in dependency `e820`).
`cargo fmt --check -p slub` drift is pre-existing across the crate;
the one new diff in `slab.rs` was fixed. Two init-chain tests were
split (`ic3_bootstrap` → `ic3_bootstrap_case1/case2`, `ic4` fresh
guard → `ic4b`) because two live `SlubState`s (753 KiB each with the
backing pool) overflow the 2 MiB test-thread stack; no assertions
changed except the `al2` min geometry, corrected from an impossible
`(0, 64)` at stride 2048 to `oo_make(0, 2048) = (0, 2)`.

## Payload

```sh
cargo run --locked -p xtask -- build --milestone slub-backing --record build-record-slub-backing.json
cargo run --locked -p xtask -- verify dist/ferrinux-mb1-x86_64.bin
bash tools/tests/run_matrix.sh slub-backing
# MATRIX slub-backing pass=20 fail=0 (of 20)
```

Image sha256 `8f6041adc9422d1958b215fe8aba62e38f33bd6b44b1df0a580becf5740b6eaa`
(`dist/build-record-slub-backing.json`).

## Follow-on: backed object pool and SlabFileTable

`BackedObjectPool` (`rust/mm/slub/src/pool.rs`) claims one slab
through `allocate_slab`, builds its freelist in backing, and
pops/pushes the head with double-free and exhaustion detection.
`SlabFileTable` (`rust/fs/core/src/slab_file_table.rs`) stores
64-byte `File` records in the pool behind a handle -> address map;
`fput` returns the object to the freelist. Tests: `pool_tests`
(2) and `slab_file_table_tests` (3, incl. handle/object recycling
and `-ENOMEM` at `MAX_FILES`). The locking/IRQ/RCU audit is
`docs/inventory/slub-locking-audit.md`.

Re-verified after the follow-on: workspace 1650 passed, 0 failed;
payload `slub-pool-filetable` matrix 20/20, image sha256
`466df2772b37407cf99ed57c637c798da7cd603c22ffaf5b746729e99b8ca9de`
(`dist/build-record-slub-pool-filetable.json`).

## Follow-on: generic file store

`do_open`/`vfs_open`/`dentry_open` are generic over a `FileStore`
trait (alloc/get/update/fget/fput) implemented by both `FileTable`
and `SlabFileTable`. Tests in `slab_file_table_tests` drive
`do_open` (happy path, FMODE_OPENED via backing update, truncate,
re-open `-EINVAL`, unknown handle `-ENOENT`) and `dentry_open`/
`vfs_open` (success, failed-open recycling, unknown handle)
through the backed store.

Re-verified: workspace 1652 passed, 0 failed; payload
`file-store-generic` matrix 20/20, image sha256
`675d294e4aab0ac70114cf17e23b7d9967a596aee6e1bed5604ee2ba4ccd109a`
(`dist/build-record-file-store-generic.json`).

## Follow-on: path_openat generic + backed VMA store

`path_openat`/`do_o_path` are generic over `FileStore` and are
tested through `SlabFileTable` (happy path, walk-error
recycling, `do_o_path` binding). `SlabMmStruct`
(`rust/mm/mmap/src/slab_mm.rs`) stores `VmArea` records in a
`BackedObjectPool`: sorted insertion, `find_vma` /
`find_vma_intersection`, overlap `-EEXIST`, empty range
`-EINVAL`, exhaustion `-ENOMEM`, and unmap recycling.

Re-verified: workspace 1656 passed, 0 failed; payload
`file-store-vma-backed` matrix 20/20, image sha256
`21651b3cdcebe845f8df39b401edc2383249b2780e61acddb802b4dfd92eec09`
(`dist/build-record-file-store-vma-backed.json`).

## Follow-on: VmaStore generic do_mmap

`do_mmap`/`do_munmap`/`mmap_region`/`get_unmapped_area` are
generic over a `VmaStore` trait implemented by `MmStruct` and
`SlabMmStruct` (merge-aware `insert_region`, `replace_all`
split/trim rebuild, `add_locked_vm`). Differential tests run
identical sequences on both stores and compare snapshots,
errno results and `locked_vm`. `do_mprotect`/`do_mremap`/
`do_madvise`/`do_brk`/`do_mlock`/`remap_file_pages` remain
`MmStruct`-only.

Re-verified: workspace 1658 passed, 0 failed; payload
`vma-store` matrix 20/20, image sha256
`915573518253b5552312ac134d4e448dbc77b8fe4239acc7f06d48779f982892`
(`dist/build-record-vma-store.json`).

## Follow-on: remaining VmaStore legs

`do_mprotect`, `do_mremap`, `do_madvise`, `do_brk`,
`do_mlock`/`do_munlock` and `remap_file_pages` are generic
over `VmaStore` (`get`/`set`/`split_vma`/`remove_at`/`brk`
primitives, shared `merge_adjacent`). Differential tests run
mprotect/madvise/mlock, mremap shrink/move, `MADV_REMOVE`,
brk grow/shrink and `remap_file_pages` on both stores with
snapshot/errno/`locked_vm` comparison.

Re-verified: workspace 1661 passed, 0 failed; payload
`vma-store-legs` matrix 20/20, image sha256
`88b140ae3056fc593d2663a4c55b21b150e705088bf0573e925aa8c7c474b184`
(`dist/build-record-vma-store-legs.json`).

## Remaining gaps

Backing is established at the slab core. Shared lifetimes, lock
order, IRQ exclusion and RCU grace periods before concurrent use,
ctor execution over backing, and migration of the fixed VFS tables /
VMA array remain open (see `docs/inventory/foundations.md`).
