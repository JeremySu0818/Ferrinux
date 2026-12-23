# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Resume at `reclaim`.** Run `python3 tools/tests/context.py` to load this selection.

```sh
python3 tools/tests/context.py reclaim mm/slub.c:3048-3073 rust/mm/slub/src/rcu.rs:175-211 rust/mm/slub/tests/rcu_tests.rs:203-212
```

No gate closed. Implement the ownership handoff and verify its real caller.
A temporary host probe saw overflow clear the pending slot. Reproduce it,
then test retention, a single successful retry, nested discard progress
and failed spare flushes. Trace internal ownership and external release
and reuse separately. Review `ctor` next.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
