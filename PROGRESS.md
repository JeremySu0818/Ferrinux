# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `irq`** (M-B.37 — the irq row recheck) **CLOSED this
commit**: acceptance at docs/evidence/irq/README.md, verify PASSED at
`58a04f2` with tools/oracle/reclaim/run.sh (15 scenarios incl. the
six M-B.37 `defer` legs; observations byte-equal C-vs-mirror; exit
0). The M-B.30..M-B.37 narrative moved verbatim to
docs/evidence/unit-history/mb30-37-20261225.md (bounded resume).
Digest: Commit A `bd0047d` froze the deferred_percpu_work family
(rcu_free_sheaf, __kfree_rcu_sheaf, defer_free,
deferred_percpu_work_fn, kfree_nolock + llist/irq_work/dpw env +
ops J/W/Y/M + the D record); Commit B `871547c` landed the Rust
mirror (per-cpu dpw arrays, the rcu_sheaves queue with the SHARED
pending flag, gated delivery with clear-before-body, the
`!allow_spin && irqs_disabled()` fork, retention + pending RE-ARM,
the documented `__kmalloc_nolock_noprof` fold) and the six defer
scenarios (reclaim 7178→8063, FIRST-9 prefix byte-preserved);
FIRST-RUN Rust-vs-C diff ZERO; probes drain-FIFO DETECTED,
irqs-fork-swap DETECTED, always-queue VACUOUS-as-predicted;
AUDIT FINDING fixed: the pre-existing `del_all` FIFO drain vs the
pin's llist newest-first (docs/design/irq-recheck.md §7); out of
slice recorded at obligations/2089 (batched kvfree_call_rcu, real
irq_work machinery).

Next action: re-anchor to the `flush` row (M-B.38 — its inputs
workers, offline, discard, irq are now ALL closed; the
`deferred_work_barrier`/`irq_work_sync` handoff, slub.c:4182-4189,
is the fresh input from this row; `pcs_flush_all` at
rust/mm/slub/src/flush.rs:46 is the live consumer). `large`
(backing+discard) is the other fully unblocked recheck.

```sh
python3 tools/tests/context.py irq mm/slub.c:6509-6555 rust/mm/slub/src/defer.rs:242-296 rust/mm/slub/tests/defer_tests.rs:472-513
```

The grace/reclaim/discard/task cycle and the irq row are CLOSED
(docs/evidence/grace-cycle/README.md, docs/evidence/irq/README.md).
Keep the flush, large, pool, files, policy, vmas and dispatch
rechecks and the registry work row open. No blockers. Earlier
evidence for smp (92e231d), offline (8e21dfe), backing (a04ea45) and
workers (8ccb9f7) is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8).
