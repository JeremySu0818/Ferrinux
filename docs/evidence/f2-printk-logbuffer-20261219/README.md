# F.2 — printk log buffer (functional landing, default-boot leg) — 2026-12-19

Mission unit: docs/inventory/08-functional-obligations.md F.2. Replaces
the announcement model "printk: log buffer data + meta data" (the mb27
compute-for-log derivation) with the functional printk stack: the
message STORE path (ringbuffer), the READ/format path (record_print_-
text + print_time), and the console WRITE path (8250 CR machine) now
produce every boot-log line.

## Implementation

- New crate `rust/kernel/printk` (`printk`): the pinned v7.3.9
  printk_ringbuffer.c/.h ring (bootstrap `_DEFINE_PRINTKRB`/`prb_-
  init` facts, desc_reserve/data_alloc/data_make_reusable/
  data_push_tail/desc_push_tail, prb_reserve/fill/prb_commit/
  prb_final_commit, desc_read_finalized_seq/prb_read/
  _prb_read_valid/prb_first_seq/prb_first_valid_seq/prb_next_seq/
  prb_next_reserve_seq, usage_stats, add_to_rb) + the printk.c store/
  console slice (vprintk_store, info_print_prefix/print_time,
  record_print_text with the exact C truncation arithmetic,
  suppress_message_printing, console_flush as the single-
  CON_PRINTBUFFER-console legacy_direct flush, log_buf_add_cpu /
  log_buf_len_update). `#![no_std] #![forbid(unsafe_code)]`.
- Recorded reductions (module header of the crate): single-thread
  cmpxchg→success-path, barriers→no-ops, LOG_CONT merge family
  (desc_reopen_last/prb_reserve_in_last/data_realloc) + the
  vprintk_store truncate_msg leg + KERN prefix parsing (done by the
  payload builders) — explicitly out of model; the descriptor/data
  consistency CHECKS (ID-match desc_miss, prev-state validation,
  blocker semantics of reserved descriptors, the FAILED data-less
  fallback) remain live and are host-tested.
- Layout pins (compile + host asserted): `struct prb_desc` = 24
  (`#[repr(C)]`), `struct printk_info` = 88 with the C packed
  `flags:5|level:3` byte and dev_info at offset 24 (`#[repr(C)]`,
  offsets asserted). meta = 8192 × 112 = 917504 — the golden figure.
- Payload wiring (`rust/arch/x86/kernel/kernel-x86-64/src/main.rs`):
  the static log ring mirrors the C statics (`.bss` `__log_buf`
  262144 + descs/infos 8192 each ≈ 1.18 MB); `prb_static_init`
  bootstraps the identical state at `rust_main` entry (before the
  banner — the first consumer); `record()` (all 216 call sites
  unchanged) now builds the message TEXT into the ConsoleOut buffer
  (the vscnprintf reserve-cap truncation semantics) and flows through
  `printk_emit` = vprintk_store(facility 0, level, ts 0, caller_id 0)
  + console_flush (per-console seq/dropped statics, SerialCr write).
  The "[    0.000000] " prefix is now produced by record_print_text/
  print_time at console-read time (no longer hardcoded in record());
  ts 0 is the honest no-timekeeping-yet state, byte-identical output.
  `ConsoleOut`'s CR state machine moved to `SerialCr` (per-write-call
  cr_sent, as the C local).
- mb27 L96 leg (golden line 96): the hand-derived LOG_BUF_SHIFT/
  PRB_AVGBITS arithmetic REMOVED; the real `printk::log_buf_add_cpu`
  decision (4 possible CPUs → no-resize `out:` leg) +
  `usage_stats()` over the LIVE ring now emit the stats line; the
  boot-verification pass re-checks the live figures against the
  golden constants. The `log_buf_len=` cmdline leg and the resize
  crossing stay fail-loud sentinels (the dynamic-ring rebind is a
  tracked F.2 follow-up; the crate-side add_to_rb machinery is host-
  verified).

## Host tests (rust/kernel/printk/tests/ringbuffer.rs — 14)

layout_pins; bootstrap_invariants; usage_stats_match_golden
(262144 + 917504 = 1179648); store_read_transcript_and_order (seq 0..,
content identity, prb_next_seq/first_seq/first_valid_seq); ring_wrap_-
DROPS_OLDEST_AND_READS_CATCH_UP (suffix invariant, con->dropped);
data_less_fallback_and_reader_skip (the reserved-descriptor blocker →
FAILED fallback + reader skip — reproduces the C blocker semantics);
console_suppress_filter (level ≥ 7 suppressed, ignore_loglevel);
formatter_byte_exact (print_time "[    0.000000]"/"[   62.690000]",
record_print_text single/multi/empty-line); console_transcript_-
PREFIX_ONCE (default-level mapping 8→4, one prefix per line, newline
re-added exactly once); resize_decisions (add_cpu 1/4→None, 70→
2^20; log_buf_len= legs incl. the 2G cap); resize_copy_via_add_to_rb;
next_reserve_seq_tracks_reservations; console_prefix_uses_record_-
TIMESTAMP; plus upstream_prbtest_data_integrity_single_threaded —
the pinned tree's ringbuffer KUnit data-integrity test
(kernel/printk/printk_ringbuffer_kunit_test.c) ported to single-
threaded semantics: 500 variable-size `size|char*|NUL` records
through a 16-desc/512-byte ring with the C tolerated-reservation-
failure handling, reader verifying every readable record's content
(size field, NUL at recorded offset, repeating character) with
strictly ascending seq.

Workspace totals: 77 suites, 560 tests passed / 0 failed.

## Boot gates (image sha256 ab0fd8181e3ee38998cb9e2ef3cbc8b2fa99b21f5d80f35918b32cf4a03030b7)

Payload clippy (x86_64-unknown-none): kernel-x86-64 exactly the 8-
warning baseline (printk contributes 0). xtask build once; header
verify PASS.

- `reg-{256,512,2048,4096}.log` + `cmp-reg-*.txt`: bare-append boots,
  compare_boot vs the per-config goldens — all DIFF-PASS (the
  protocol block — banner/Command line/RAM map — now flows through
  the ring byte-exact).
- `flag-*.log` + `cmp-flag-*-check_*.txt`: ferrinux.meminfo boots ×
  4 configs × 4 checkers (check_meminfo, check_zonemap,
  check_rcu_window windows [1]-[16] incl. [2] the check_cmdline_-
  logbuf stats-line contract re-earned FROM the real ring, and the
  F.1 [15] window) — all DIFF-PASS.
- `smoke-defconfig-boot.log`: the 2048 flagged boot (all four
  checkers DIFF-PASS on it directly).
- MATRIX f2-a: **pass=20 fail=0** (reg-compare + 4 checkers ×
  256/512/2048/4096).

## Environment

Same pinned environment as the f1-initrd-release-20261219 record
(same toolchain, QEMU invocations `tools/qemu/run_kernel.sh` with the
recorded tags `f2-smoke-*`, `f2-reg-*`, matrix labels `mxb-f2-a-*`;
goldens tests/golden/reference-{defconfig,m256,m512,m4096}-boot.log;
reference builds /home/jeremy/ferrinux-ref/builds/defconfig-*).

## Status

F.2 default-boot leg: FUNCTIONALLY LANDED. Outstanding tracked
obligations (08 F.2): LOG_CONT merge family (lands with the first
cont consumer), per-message level pins (payload default KERN_INFO),
dynamic-ring resize wiring (`log_buf_len=`, add_cpu crossing — the
memblock_alloc consumers), per-message timestamps from real
local_clock once timekeeping lands, multi-console/deferred console
machinery.
