# Current state

**Incomplete.** Linux stable v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` is pinned in
`../ferrinux-ref/linux`. The reference was clean at the last check.
Selected x86-64 paths execute under QEMU. Other configurations and hardware
remain unverified. There is no whole-kernel parity claim.

**Resume at allocator ownership.** Read the [foundation audit](docs/inventory/foundations.md)
and compare rust/mm/slub/src/slab.rs allocation and free paths with mm/slub.c
and mm/slab.h. Establish writable backing, failure unwind and recycling
through a real consumer before migrating fixed VFS tables or the VMA array.
Shared lifetimes, locking, security checks and runtime integration remain open.

**Verified scope.** [Current verification record](docs/evidence/foundation-audit/README.md)
covers host tests, selected C comparisons, image checks and the x86 matrix.
[VFS](docs/evidence/vfs-range/README.md) and
[VMA](docs/evidence/vma-boundaries/README.md) corrections remain partial models.
Use [the lookup index](docs/index.md) for other dependencies.
