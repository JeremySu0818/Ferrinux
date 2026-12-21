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

The model represents addresses as shifted PFNs, free links as indexes and
slabs as 128 records with 512 links each (slab.rs). sheaf.rs also uses
fixed pools. Linux mm/slab.h slab_address obtains a folio address and
mm/slub.c manages object storage and free pointers. The current numerical
addresses alone do not establish usable virtual storage or lifetime.

**Next dependency** — trace allocate_slab through alloc_slab_page and
free_slab into buddy and compare mm/slub.c, mm/slab.h and the active
architecture mapping. Check page ownership, order fallback, initialization,
alignment, failed allocations and return to the correct zone. Require a
consumer that writes, reads, frees and reuses the backing memory, with
independent accounting and failure tests. Preserve existing oracles in
tools/oracle/slub-init and tools/oracle/buddy-alloc. Audit shared state,
IRQ exclusion and RCU before concurrent use. Never grow caps to claim parity.

## VFS and MM consumers

- Linux fs/file.c expands descriptor tables. fs/file_table.c, fs/inode.c,
  fs/dcache.c, fs/super.c and fs/namespace.c manage dynamic objects.
  rust/fs/core still bounds descriptors/files/inodes/dentries/superblocks/
  mounts at 64/32/64/128/16/16. Dentry names use 256 bytes instead of
  d_shortname and reference-counted external storage. Require growth,
  allocation failure, reference transfer, delayed reclamation and stale
  handle tests. FileTable::fput currently drops a slot without full __fput
  cleanup. [VFS results](../evidence/vfs-range/README.md) cover narrower gates.
- The x86 payload constructs fs-core tables for devtmpfs_init. This cannot
  verify fdget, open, sync or the other host syscall models. Trace each
  dispatch to the VFS consumer. Verify credential, LSM, ACL and fsnotify
  denial ordering, mount writes, locks, page cache and writeback.
- Linux include/linux/mm_types.h mm_mt and lib/maple_tree.c own VMA ranges.
  rust/mm/mmap uses a sorted 64-slot array. Require dynamic allocation,
  iterator stability, merge/split failure semantics, locked accounting,
  page-table and TLB effects under mm locks. [VMA results](../evidence/vma-boundaries/README.md)
  supersede the blanket correctness claim for operations below capacity.

These findings are a targeted source audit. Remaining inventory rows,
configurations and hardware require separate review.
