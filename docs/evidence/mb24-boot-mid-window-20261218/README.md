# M-B.24 evidence — the start_kernel mid-window (2026-12-18)

The golden window **L104-L115** (defconfig; L109-L120 at m4096 —
byte-identical across all four goldens): the `sched_init → rcu_init →
init_IRQ → srcu_init → time_init` announce stretch
(init/main.c:1075/1095/1107/1111/1116 at `d88db0afbbce`), emitted after
the M-B.13e SLUB banner inside the `ferrinux.meminfo` gate by
`mb24_start_kernel_window` (payload). Per-site derivations + the config
pinning: `docs/design/boot-mid-window-slice.md` (§2 the full map). New
crate `rust/clocksource` (the registration arithmetic of
kernel/time/clocksource.c + the jiffies constants).

## Result

**Boot matrix ×8 ALL DIFF-PASS** — 20/20 checks (image sha256
`8c6dbaddd6a49921634db97929db7e38e473b11918908a11887a2f70f2a9629a`,
record `build-record-mb24.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb24b-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 (cmp-reg-*.txt) |
| 5-8 | ferrinux-mb24b-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 (cmp-flag-*-meminfo.txt) |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 (cmp-flag-*-zonemap.txt) |
| 13-16 | same | **check_rcu_window.py (NEW)** | DIFF-PASS ×4 (cmp-flag-*-window.txt) |

- The window checker compares the SLUB→Memory message window
  byte-identically (timestamp prefixes excluded by the documented ts=0
  policy; TAB bytes significant): the replacement emits EXACTLY the 12
  golden messages, all four configs.
- 8/8 RAN-TO-END; 0 `PANIC` lines; the boot verification pass (the
  derived j=100, shift=2/lim=1/adjust=1/cpu_ids=4, NR_IRQS 4352/
  nr_irqs 456/prealloc 16, mask/max_cycles 0xffffffff,
  max_idle_ns 1911260446275000) fired 0 times.
- The reg runs are unaffected (the window is flag-gated; the strict
  early-protocol gate still holds on all four).

## Derivation highlights (design §2)

- **L110**: `RCU_JIFFIES_TILL_FORCE_QS = 1+(HZ>250)+(HZ>500) = 3`
  (tree.h:310) → `j = 3d = 9` bumped to `HZ/10 + 4/256 = 100`
  (tree.c:464-474).
- **L112**: `lim=1` (enqueue_lim<0 leg), `cpu_ids = maxcpu+1 = 4`,
  `shift = ilog2(4/1) = 2` no-bump (tasks.h:284-288); TRAMPOLINE flavor
  only (tasks_cblist_init_generic covers tasks+rude; the trace flavor's
  line never appears in the golden boot).
- **L113**: `NR_IRQS = 256 + max(64·NR_CPUS, 32·MAX_IO_APICS=128) =
  4352`; `nr_irqs = min(min(4352, 256·4), (24+16)+8·4+24·16) = 456`
  (vector.c:721-735 — the `gsi_top=24` fixed-VM constant, boundary
  B-24-4); `preallocated = legacy_pic->probe() = 16`.
- **L115**: mult `TICK_NSEC<<JIFFIES_SHIFT = 1_000_000<<8 = 256000000`,
  maxadj `mult·11/100 = 28160000`, `max_cycles = min(ULLONG_MAX/(mult
  +maxadj) = 64916751385, mask) = 0xffffffff`, `max_idle_ns = ((mask·
  (mult−maxadj))>>8)>>1 = 1911260446275000` — all three golden constants
  reproduced by the `rust/clocksource` arithmetic (host-pinned).

## Host tests

`rust/clocksource/tests/clocksource_tests.rs` (5): the JIFFIES_SHIFT
table edges, TICK_NSEC, mask; max_adjustment floor; BOTH min() legs of
clocks_calc_max_nsecs; the golden L115 constants (the boot-pinned
values). Workspace: 73 suites green, 0 failures; clocksource clippy-0;
kernel clippy set = baseline (8); no_std check clean.

## Boundaries recorded (design §5)

- B-24-1 the window MACHINERY unmodeled (rcu node tree, sched_init
  internals, irq_desc loop, timekeeping init) — emission derivations
  only; triggers = the respective later slices.
- B-24-2 the tasks rtpcp_array/cblist allocation legs (RCU-tasks slice).
- B-24-3 early_irq_init desc loop + sparse-irq xarray (IRQ slice).
- B-24-4 gsi_top pinned (ACPI MADT/IOAPIC MMIO slice).
- B-24-5 the clocksource list/hpet registration (golden L118 "clocksource:
  hpet:" — the timekeeping slice; the window checker compares only the
  fixed 12-line window).

## Process note

The FIRST matrix run (image 8232c5e9) emitted the 12 lines inside ONE
record() — missing the per-line "[    0.000000] " prefixes (record()
prefixes per RECORD, not per line; caught by direct golden diff before
the gate was declared). The fix (one record() per message, matching the
mb10 pattern) is image 8c6dbadd — the matrix above. The discarded run's
logs (`ferrinux-mb24-*`) are NOT evidence.
