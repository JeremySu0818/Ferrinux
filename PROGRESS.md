# Current state

**Incomplete.** Linux stable v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` is pinned in
`../ferrinux-ref/linux`. The reference was clean at the last check.
Selected x86-64 paths execute under QEMU. Other configurations and hardware
remain unverified. There is no whole-kernel parity claim.

**Allocator ownership: writable backing established, plus a backed
object pool and a migrated file store.** Slab entries own contiguous
backing chunks (first-fit page pool, `MAX_BACKING_ORDER` 3),
freepointers live in object memory at `s->offset`, `allocate_slab`
unwinds the buddy page on `insert` failure, `free_slab` is
failure-atomic, and `alloc_from_new_slab` preflights before
mutating. `BackedObjectPool` (slub) is the allocator service;
`SlabFileTable` (fs-core) stores `File` records in backing with
handle recycling and `-ENOMEM` on exhaustion, and `do_open`/
`vfs_open`/`dentry_open`/`path_openat`/`do_o_path` are generic
over a `FileStore` trait implemented by both tables (errno/FMODE
behavior preserved, tested through the backed store). The VMA
array has a backed form too: `SlabMmStruct` stores `VmArea`
records in a `BackedObjectPool` with sorted insertion, overlap
rejection and unmap recycling. `do_mmap`/`do_munmap`/
`mmap_region`/`get_unmapped_area` are generic over a `VmaStore`
trait both stores implement (merge-aware insert, split/trim
rebuild, `locked_vm` accounting), differential-tested against
`MmStruct`. All `do_mmap`-family legs are now `VmaStore`-generic:
`do_mprotect`, `do_mremap`, `do_madvise`, `do_brk`,
`do_mlock`/`do_munlock` and `remap_file_pages` use `get`/`set`/
`split_vma`/`remove_at`/`brk` primitives, differential-tested
against `MmStruct`. Locking/IRQ/RCU audited in
[slub-locking-audit](docs/inventory/slub-locking-audit.md):
the model guarantee is exclusive `&mut` (single-threaded BSP);
SMP, IRQ deferral and RCU reclamation remain unclaimed. Evidence:
[slub-backing](docs/evidence/slub-backing/README.md) (workspace
1675 tests, payload matrix 20/20). Real lock primitives
landed (sheaf trylock + node list_lock, contention-tested),
RCU deferred reclamation landed (`crate::rcu`: grace-period
queue, `rcu_free_sheaf`/`rcu_free_sheaf_nobarn`/`rcu_free_slab`,
`SLAB_TYPESAFE_BY_RCU` deferral), and ctor execution over
backing landed (`setup_object` runs `KmemCache::ctor` on every
fresh-slab object). Credentials/LSM open-path integration
landed (`crate::lsm`: `security_inode_permission` last in
`inode_permission_lsm`/`may_open_lsm`, `security_file_open`
before `->open`, `security_file_post_open` before truncate,
`security_file_truncate` after `get_write_access`;
denial-ordering tested). IRQ/NOLOCK deferral landed
(`crate::defer`: `kfree_nolock` fast path +
`defer_free`/`run_deferred_work`, contention-tested).
The flush family landed (`crate::flush`: `pcs_flush_all` +
`__pcs_flush_all_cpu`, RCU-deferred `rcu_free`), the
large-kmalloc free path landed (`crate::large`:
`free_large_kmalloc` + `kfree` dispatch), and the public
`kmalloc` family landed (`crate::kmalloc_api`:
`kmalloc`/`kmalloc_node`/`kzalloc`/`kmalloc_array`/
`kcalloc`/`krealloc`).
**Resume at:** the remaining baseline inventory (true SMP
interleaving remains a model limit: exclusive `&mut`
enforces exclusion, so SMP claims need real shared-state
primitives); next bounded units from the inventory
obligations in `docs/inventory/08-functional-obligations.md`
(e.g. `kmem_cache_zalloc`/`kmem_cache_shrink` or the
next unimplemented obligation).
Security checks and runtime integration remain open.

**Verified scope.** [Current verification record](docs/evidence/foundation-audit/README.md)
covers host tests, selected C comparisons, image checks and the x86 matrix.
[VFS](docs/evidence/vfs-range/README.md) and
[VMA](docs/evidence/vma-boundaries/README.md) corrections remain partial models.
Use [the lookup index](docs/index.md) for other dependencies.
