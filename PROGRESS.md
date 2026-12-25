# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `flush`** (M-B.38 — the flush row recheck) STARTED:
contract + scope + predictions P1-P7 in docs/design/flush-recheck.md
— the pin's `pcs_flush_all` (spare→rcu_free→main order beyond the
lock), `flush_all_cpus_locked` (the `has_pcs_used`-gated online-cpu
workqueue drain), `__kmem_cache_shrink` = flush-all THEN do_shrink
(the register's order claim; the Rust `kmem_cache_shrink` uses a
BSP `pcs_flush_all` stand-in today — the drift this row retires),
`__kmem_cache_do_shrink` (barn_shrink + discard + the
MOST-FILLED-FIRST promote splice), the dead-cpu `__pcs_flush_all_cpu`
leg, and the `flush_all_rcu_sheaves` family with its
`deferred_work_barrier` preamble (the fresh handoff from the CLOSED
irq row: the dpw delivery per cpu). Corpus home: the reclaim superset
grammar (`T <cpu>` + `D <cpu>` machinery exists); C oracle grows
ZERO-shrink → the frozen shrink/flush family (Commit A), then the
Rust mirror (Commit B).

Closed just before: **`irq` CLOSED** (M-B.37) — acceptance at
docs/evidence/irq/README.md, verify PASSED at `58a04f2` with
tools/oracle/reclaim/run.sh (six defer legs; byte-equal
observations). Digest: Commit A `bd0047d` froze the
deferred_percpu_work family; Commit B `871547c` landed the Rust
mirror (per-cpu dpw arrays, the rcu_sheaves queue + SHARED pending,
gated delivery, the irqs fork, retention RE-ARM, the
`__kmalloc_nolock_noprof` fold) + six defer scenarios
(reclaim 7178→8063); FIRST-RUN diff ZERO; probes drain-FIFO and
irqs-fork-swap DETECTED, always-queue VACUOUS-as-predicted; AUDIT
FIX: `del_all` FIFO→pin's llist newest-first
(docs/design/irq-recheck.md §7); out-of-slice at obligations/2089.
The M-B.30..M-B.37 narrative lives at
docs/evidence/unit-history/mb30-37-20261225.md (bounded resume).

```sh
python3 tools/tests/context.py flush mm/slub.c:8529-8547 rust/mm/slub/src/shrink.rs:267-283 rust/mm/slub/tests/flush_tests.rs:400-431
```

The grace/reclaim/discard/task cycle and the irq row are CLOSED
(docs/evidence/grace-cycle/README.md, docs/evidence/irq/README.md).
Keep the flush, large, pool, files, policy, vmas and dispatch
rechecks and the registry work row open. No blockers. Earlier
evidence for smp (92e231d), offline (8e21dfe), backing (a04ea45) and
workers (8ccb9f7) is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8).
