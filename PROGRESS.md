# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Resume at `reclaim`.** Run `python3 tools/tests/dependencies.py reclaim`.
Run `python3 tools/tests/context.py` without arguments. It reads the
following selection from the committed handoff.

```sh
python3 tools/tests/context.py reclaim mm/slub.c:3048-3073 rust/mm/slub/src/rcu.rs:175-211 rust/mm/slub/tests/rcu_tests.rs:203-212
```

No gate closed. The workflow now checks exact context and raw test logs.
First reproduce a rejected handoff. In a temporary host probe with the
queue full, `flush_rcu_free` returned overflow and cleared the pending
slot. Verify a reachable owner remains and exactly one retry succeeds.
Check that a full queue with nested discard can make progress after
pressure subsides and that failed spare flushes retain ownership.
Trace callback ownership on queue overflow, drain failure and nested discard.
Reproduce loss before fixing it. Review `ctor` next. Use the
[register](docs/inventory/dependency-tracking.md) for the remaining edges.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers 1,709 host
tests and 20 final QEMU checks. Deferred discard uses a simulated queue.
Reader grace periods, SMP and all-CPU flush remain unverified.
