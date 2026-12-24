# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `reclaim`**. Review of 11a9ce1..8ccb9f7 reproduced
nested callback starvation, partial bulk retry, CPU selection and
discard order errors. See docs/evidence/review-8ccb9f7/. SLUB repairs
6a1e49f and paired workqueue pinning, aliasing and IRQ fixes pass
1762 workspace tests, 291 release tests, Miri, 36 oracle scenarios
and review-final-8ccb9f7 (20/20, no retry). Workers reverified
at 7e91a2f (19 cases, verify-workers-desc.log) after setting
WORKER_DESC_LEN/WQ_NAME_LEN=32 and syncing worker_run comments. The
live sheaf flush and callback path is now compared under reclamation
pressure (M-B.25): the X advance (rcu_do_batch extraction leg) drives
the frozen rcu_free_sheaf_nobarn/rcu_free_slab bodies and the
production synchronize_rcu over the same corpus — byte-identical
2193-line dumps x8, nested deferrals batch to the next advance,
mutations (drain-all, free-at-discard) detected. See
docs/evidence/reclaim/m25-callback-pressure-20261225.log and
tools/oracle/reclaim/run.sh. Next recheck discard through the real
bulk-free fallback + min_partial discards now that callback discards
are observed, then closure of reclaim needs the grace recheck.
External admission remains bounded at 32. Nested slab
overflow now uses detached slab links.

```sh
python3 tools/tests/context.py reclaim mm/slub.c:3024-3037 rust/mm/slub/src/rcu.rs:277-302 rust/mm/slub/tests/rcu_tests.rs:492-503
```

Keep reclaim, discard and downstream gates open. Grace
needs scheduler/timers/softirq. IRQ depends on reclaim and flush
needs workers, offline, discard and IRQ. Earlier evidence for smp
(92e231d), offline (8e21dfe), backing (a04ea45), workers (8ccb9f7)
and reclaim retention is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8). The original reclaim-retention and
backing-b3 runs lacked completion sentinels.
