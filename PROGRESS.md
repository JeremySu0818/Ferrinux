# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
Selected x86-64 QEMU paths run. Other configurations remain unverified.

SLUB cache shrink and ordinary discard now route typesafe slabs through
the callback queue. [Regression evidence](docs/evidence/cache-shrink/README.md)
covers 1,709 host tests and 20 final boot checks. Reader grace periods, cross-CPU flush
and error recovery remain open. Next, reconcile allocator, MM and VFS
consumers with the dependency inventory before adding new APIs.
