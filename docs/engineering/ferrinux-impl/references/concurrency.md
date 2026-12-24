# Check safety and progress separately

Identify actors and execution contexts. Draw the events from initialization
to publication, observation, removal and reclamation. For each shared field
name the lock or ordering edge and its matching reader. Check wakeups against
predicate changes, interrupt state restoration, preemption, CPU migration,
lock nesting, sleepability and lifetime through final completion.

Pause each actor just before and after publication. Race lookup with removal,
timeout with completion, cancellation with resubmission and teardown with a
late observer. Reenter through indirect calls. Identify locks, borrows or
capacity still held. For DMA and MMIO trace ownership, visibility, barriers,
register widths and ordering against the device contract.

At saturation name the actor that frees capacity and what it waits for.
Trace what the releasing actor itself needs to finish. Draw the wait
cycle or show a transition that breaks it. Compare successive state snapshots.
Test a delayed participant and sustained new arrivals. Compare allowed traces
and progress conditions under the same scheduling assumptions. Keep seeds,
event order and timeouts. Serialized fixtures cannot establish SMP behavior.
Use appropriate VM or hardware tests for the remaining claims.
