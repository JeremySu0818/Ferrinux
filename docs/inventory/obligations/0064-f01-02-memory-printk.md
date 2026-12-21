
## Functional track (dependency-ordered, from the pinned call graph)

The order below is derived from start_kernel()'s actual call graph in
the pinned v7.3.9 plus the concrete dependency edges above. Boot-log
lines are only produced by these units as a side effect of real
initialization; sequencing does not follow golden line order.

- **F.1 — memblock allocator integration + real initrd release**
  (rust/mm/memblock + rust/mm/page_alloc + arch/x86 glue): real
  consumers of memblock_alloc/phys_free; the initrd extent is removed
  from the LIVE reserved list and its pages are freed through the
  integrated buddy free path (pcp+buddy), with the golden free-size
  line derived from the ACTUAL state deltas; totalram read off live
  memblock state. **LANDED 2026-12-19**: image 0fc57af1…, matrix
  f1-a 20/20, window [15] re-earned from the functional producer,
  host contracts initrd_free_membership_coalescing_and_reuse +
  phys_free_returns_the_extent_to_free_space, evidence
  docs/evidence/f1-initrd-release-20261219/. Remaining F.1-adjacent
  obligation: further memblock_alloc/phys_free CONSUMERS arrive with
  F.2+ (each real allocation enters the live lists at its upstream
  site).
- **F.2 — printk log buffer** (rust/kernel/printk): the real ring
  buffer (prb subset), loglevel filtering, console flush ordering;
  payload messages become printk() calls with real severities; M-B.27
  logbuf-stats contract migrates to the real producer; preserves every
  golden byte via ordering+formatting. **DEFAULT-BOOT LEG LANDED
  2026-12-19**: crate `rust/kernel/printk` (ring bootstrap/reserve/
  commit/read-side + vprintk_store/record_print_text/print_time/
  suppress/console flush + setup_log_buf decision functions; 14 host
  tests incl. the data-less blocker fallback, ring-wrap suffix
  invariants and the upstream ringbuffer-KUnit data-integrity port); all 216 payload record() sites flow through
  vprintk_store + the synchronous boot-console flush; the "[    0.
  000000] " prefix is produced by record_print_text at read time;
  mb27 stats line reads usage_stats() off the LIVE ring; matrix f2-a
  20/20, image ab0fd818…, evidence docs/evidence/f2-printk-logbuffer-
  20261219/. Outstanding F.2 obligations (tracked): LOG_CONT merge
  family (desc_reopen_last/prb_reserve_in_last/data_realloc — lands
  with the first cont consumer); per-message severity pins (payload
  default KERN_INFO until producers map pr_* levels); dynamic-ring
  resize wiring (`log_buf_len=` / log_buf_add_cpu crossing →
  memblock_alloc consumers; add_to_rb host-verified); per-message
  local_clock timestamps CLOSED by F.6d (per-record ts from the
  sched-clock enable epoch); multi-console/
  deferred flush machinery (registers with F.6+/console drivers).
