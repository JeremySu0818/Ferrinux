# Foundation audit and open obligations

The comparison uses the pin in [provenance](../provenance.md).
[Workspace table](workspace.tsv) lists manifests, Cargo test targets and
normal dependency paths to kernel-x86-64. A dependency can compile without
a particular function ever executing. This table cannot measure parity.
Standalone boot stages and project tools are outside the kernel workspace.

## Allocation and lifetime

Linux init/main.c start_kernel calls mm/mm_init.c mm_core_init, which calls
kmem_cache_init. In the x86 entry file, mb13e_slub_init already invokes
rust/mm/slub/src/init_chain.rs with buddy state. Preserve that work and its
[earlier tests](obligations/0383-f04-05-buddy-slub-initcalls.md).

The model now backs each live slab entry with a contiguous run of
`1 << order` pages from a 128-page first-fit chunk pool (`slab.rs`
`BACKING_PAGE_CAP`); freepointers are stored in object memory at
`object + s->offset` as addresses, not in a side-table shadow array.
`allocate_slab` fails loud before the buddy for orders above
`MAX_BACKING_ORDER` (3, the reference `slub_max_order`) and returns
the buddy page on `insert` failure; `free_slab` returns the buddy
page before unaccounting/removing. A consumer test writes, reads,
frees and recycles through `allocate_slab`/`alloc_from_new_slab`/
`free_slab` with buddy/vmstat accounting and failure cases
(`bk1`–`bk4`, evidence `docs/evidence/slub-backing/README.md`).
sheaf.rs still uses fixed pools. Backing is zero-initialised on claim.
Constructor execution uses bounded temporary storage. See the
[source audit](../engineering/dependency-audit.md) and follow the
[dependency register](dependency-tracking.md) for current work.
Preserve the slub-init and buddy-alloc oracles. Never grow caps to claim parity.

## VFS and MM consumers

- Linux fs/file.c expands descriptor tables. fs/file_table.c, fs/inode.c,
  fs/dcache.c, fs/super.c and fs/namespace.c manage dynamic objects.
  The inline rust/fs/core tables bound descriptors/files/inodes/dentries/superblocks/
  mounts at 64/32/64/128/16/16. SlabFileTable adds a backed store with
  bounded handles. Dentry names use 256 bytes instead of
  d_shortname and reference-counted external storage. Require growth,
  allocation failure, reference transfer, delayed reclamation and stale
  handle tests. FileTable::fput currently drops a slot without full __fput
  cleanup. [VFS results](../evidence/vfs-range/README.md) cover narrower gates.
- The x86 payload constructs fs-core tables for devtmpfs_init. This cannot
  verify fdget, open, sync or the other host syscall models. Trace each
  dispatch to the VFS consumer. Verify credential, LSM, ACL and fsnotify
  denial ordering, mount writes, locks, page cache and writeback.
- Linux include/linux/mm_types.h mm_mt and lib/maple_tree.c own VMA ranges.
  rust/mm/mmap offers inline and backed VmaStore implementations. Both
  retain fixed limits. Require dynamic allocation,
  iterator stability, merge/split failure semantics, locked accounting,
  page-table and TLB effects under mm locks. [VMA results](../evidence/vma-boundaries/README.md)
  supersede the blanket correctness claim for operations below capacity.

These findings are a targeted source audit. Remaining inventory rows,
configurations and hardware require separate review.
