# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Active ID `smp`** (cycle entry: SlubState, CPU sheaves, node
lists, freelist — real IRQ exclusion, lock order, migration,
atomic retries).

```sh
python3 tools/tests/context.py smp mm/slub.c:448-470 rust/mm/slub/src/lock.rs:1-116 rust/mm/slub/tests/lock_tests.rs:1-80
```

Blocked reclaim on smp <cycle closure needs real IRQ exclusion,
lock order and atomic retries exercised by these callers; discard
and grace both hang off smp; return when the smp gate closes>.
Blocked discard on smp <IRQ-exclusion and lock-order evidence for
detach/counter claims; return when smp exercises these callers>.

Reclaim/discard unit work is committed: reproduced queue overflow
clearing the pending slot and losing deferred work
(`docs/evidence/reclaim/before-overflow-ownership.log`); retention
implemented in `flush_rcu_free`, `pcs_flush_all` (slot restore)
and `synchronize_rcu` (in-place FIFO dispatch, remove only after
success); `discard` retested against the fixed queue through
`kmem_cache_free` (rejection before mutation, single deferral
retry, release-once, page reuse; plain side unaffected). 172 slub
+ 1717 workspace tests, fmt, clippy; matrix pending label
`reclaim-retention-20261223` (image 73abbaac…).

Remaining gaps: grace-period simulation, SMP/all-CPU flush, the
`context.py --verify` closure harness (cycle closes together after
every direction tests). Next: review the `smp` register row against
`lock.rs`/`lock_tests` call sites, then the 4096-byte scratch
review carried from `ctor`.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
