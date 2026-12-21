# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Resume at `reclaim`.** Run `python3 tools/tests/dependencies.py reclaim`.
Trace callback ownership on queue overflow, drain failure and nested discard.
Reproduce loss before fixing it. Review `ctor` next. Use the
[register](docs/inventory/dependency-tracking.md) for the remaining edges.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers 1,709 host
tests and 20 final QEMU checks. Deferred discard uses a simulated queue.
Reader grace periods, SMP and all-CPU flush remain unverified.
