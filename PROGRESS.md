# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Active ID `reclaim`.** The startup command loads this selection automatically.

```sh
python3 tools/tests/context.py reclaim mm/slub.c:3048-3073 rust/mm/slub/src/rcu.rs:183-253 rust/mm/slub/tests/rcu_tests.rs:216-333
```

No gate closed. Reproduced the probe (five failing tests,
`docs/evidence/reclaim/before-overflow-ownership.log`): overflow
cleared the pending slot, failed spare flushes lost both detached
sheaves, callback failure silently emptied the queue. Implemented
retention in `flush_rcu_free`, `pcs_flush_all` (slot restore) and
`synchronize_rcu` (in-place FIFO dispatch, remove only after
success); six new tests cover retention, a single successful
retry, nested discard progress and failed spare flushes through
`kmem_cache_shrink` (`docs/evidence/reclaim/`, image 73abbaac…,
170 slub + 1715 workspace tests). Remaining mismatch: closure
harness not yet run (`context.py --verify` with both-stream
observations); grace periods, SMP and all-CPU flush unverified.
Next: closure review for `reclaim`, then review `ctor`.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
