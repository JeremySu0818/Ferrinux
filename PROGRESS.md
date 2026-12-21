# Current state

**Incomplete.** Linux stable v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` is pinned in
`../ferrinux-ref/linux`. The reference was clean at the last check.
Selected x86-64 paths execute under QEMU. Other configurations and hardware
remain unverified. There is no whole-kernel parity claim.

**Allocator ownership: writable backing established.** Slab entries now own
contiguous backing chunks (first-fit page pool, `MAX_BACKING_ORDER` 3),
freepointers live in object memory at `s->offset`, `allocate_slab` unwinds
the buddy page on `insert` failure, `free_slab` is failure-atomic, and
`alloc_from_new_slab` preflights before mutating. Evidence:
[slub-backing](docs/evidence/slub-backing/README.md) (120 slub tests,
payload matrix 20/20). **Resume at shared lifetimes/locking:** audit
shared state, IRQ exclusion and RCU before concurrent use, then migrate
fixed VFS tables or the VMA array onto the backed allocator. Security
checks and runtime integration remain open.

**Verified scope.** [Current verification record](docs/evidence/foundation-audit/README.md)
covers host tests, selected C comparisons, image checks and the x86 matrix.
[VFS](docs/evidence/vfs-range/README.md) and
[VMA](docs/evidence/vma-boundaries/README.md) corrections remain partial models.
Use [the lookup index](docs/index.md) for other dependencies.
