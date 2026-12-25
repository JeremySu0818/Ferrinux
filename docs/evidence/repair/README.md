# Flush and reclamation repair

Base a234a40, Linux d88db0afbbce, x86-64 PREEMPT_RCU. The interrupted
index had 16 files and a matching 1,812-test [log](../flush/m38-exercise-b-20261226.log.gz).
It lacked a commit and flush verification. The staged workspace here is a
different snapshot. See workspace-final.log.gz for the 1,821 passing tests.

- The before logs reproduce early release under a reader, a barrier draining
  nested work, failed handoff ownership, lost deferred work and a stuck retry.
  The shared task and RCU state now gates XArray and SLUB. Two preempted readers
  hold reclamation until both unlock. A late enqueue waits another GP.
- Run bash tools/oracle/reclaim/run.sh. Both 9,827-line dumps use the same
  24 cases. The C side links frozen tree RCU. In rc-reader-barrier, X -1
  blocks, r 2 runs the preceding callbacks and W retains slab 3215.
  The probe log shows the changed partial order when skipping sheafless caches
  and the rejected missing data and compiler failure.
- The other six oracle runners, format, Clippy and 309 release tests passed.
  Commands open the compressed logs. Miri found invalidated tail pointers,
  test pool reborrows and leaked fixture storage. Reifying callbacks also broke
  address comparisons. The final 27 targeted Miri tests passed, including
  teardown. The earlier slow resize run was stopped after the owned zeroed
  fixture passed. Integer-to-pointer warnings limit provenance coverage.
- QEMU 11.1.4, labels rcu-repair-20261226a through d. Intermediate b failed
  flag256 at timer_irq_works (3 ticks, pin requires more than 4). Two checks
  failed but the shell returned zero. The same image booted separately.
  Cause unresolved. The runner now propagates comparison, missing log and
  launcher failures (fr-matrix-probe). Final image c passed all 20 checks
  twice, including d with the repaired runner. No retries.

Keep the reopened rows pending. SLUB retains a bounded local FIFO and
serialized CPU drains. Exercise remote QS, worker completion, hotplug and
IRQ delivery under actual scheduling. The boot windows do not exercise
those interleavings. No closure is claimed.
