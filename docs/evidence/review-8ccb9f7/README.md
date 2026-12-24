# Deferred free review of 11a9ce1..8ccb9f7

Reference Linux v7.3.9 d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5.
Host models use x86-64, one node and serialized execution. No closure
claim. The original gates and historical proofs remain in the register.

## SLUB

- Linux mm/slub.c 3024–3037 and 3548–3570 enqueue through the slab's
  embedded rcu_head. With 31 pending entries, a two-slab flush used to
  publish one slab, fail on the second and retry both. With 32, the head
  callback could never progress. Keep the external admission check.
  While dispatching, detached slabs beyond the inline FIFO use their
  two former list words for next PFN and enqueue generation. The cache
  comes from the still-live head page. Only the initial count runs.
  The pending iterator exposes both parts. The 40-slab case checks all
  identities in order and zero charge after the second grace period.
- Each successful detached group commits the remaining compacted sheaf
  prefix. Outside dispatch, a forced overflow after one group leaves
  exactly one pending object and retry frees it once.
- Linux flush_rcu_sheaf at 4130–4149 detaches this_cpu_ptr under local
  lock. Test CPU 1 with both slots populated, lock contention and a
  rejected handoff. CPU 0 must keep its original sheaf.
- Linux list_move at 8502 puts each empty slab first. Partial walk
  3051,3050 must enqueue 3050,3051. The first fixture lacked a main
  sheaf and now uses a capacity-zero cache to isolate the discard path.
- Linux clears PageLargeKmalloc at 6836. On 8ccb9f7 three release
  tests fail because debug_assert skipped the removal. Execute it
  unconditionally. The model still returns pages before clearing the
  mark to preserve its buddy error semantics.

Run from rust with cargo test --locked -p slub --no-fail-fast
--test shrink_tests --test rcu_tests. See before.log for the failures
and base-release.log for cargo test --release --locked -p slub
--test large_tests on an archive of the original rust tree.
The combined review also runs the original backing, smp and offline
differentials. Their existing corpus covers adjacent consumers.
The new failure cases are Rust regressions against source-derived
expectations. Actual reader quiescence and all-CPU flushing remain open.
