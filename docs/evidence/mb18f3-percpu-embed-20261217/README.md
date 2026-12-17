# M-B.18f.3 evidence — the embed first-chunk flow (2026-12-17)

The per-cpu embed first-chunk flow (design `docs/design/percpu-slice.md`
§7.3 f.3 — pcpu_embed_first_chunk mm/percpu.c:3025-3133 + the
pcpu_setup_first_chunk finalization :2597-2679/:2741) + the runtime
per-cpu state production (the delta/base_addr producer) + the
boot-level empirical check.

## Result

**Boot matrix ×8 ALL DIFF-PASS** (image sha256
`93d1d1f769ce0be1034afc789d0030f4e1a85cca19be17597020694b1e2c15de`,
record build-record-mb18f3.json — this directory):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb18f3-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb18f3-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 |

- 8/8 RAN-TO-END; 0 `FERRINUX-PANIC-MODEL` / `MB5A: PANIC` markers —
  the f.3 flow passed silently on all 8 boots: the memblock allocation
  (the areas 4KB + the group 2MB), the unit copies (the 80-byte static
  template → each unit), the sanity checks (percpu.c:2598-2613), and
  the empirical access-arithmetic check all passed.
- Memory identity holds: m2048 2090676K available + 5952K reserved =
  2096628K total; m4096 4184756K + 9024K = 4193780K. The reserved grew
  (5784→5952 at m2048 — the per-cpu alloc net +42 pages: the group
  2MB reserved minus the 4×483328 tail frees + the areas 4KB; the
  image-specific figures — §3.4 recorded divergence, hard checks
  unaffected).

## The empirical check (the boot-level verification)

The f.3 flow's `per_cpu_ptr(&MB18F_VFREE_DEFERRED, delta, cpu)` must
equal `base + template_off + cpu * unit_size` for all 4 cpus — the
access arithmetic (the M-B.18c per_cpu_ptr) against the runtime
allocation. PASSED on all 4 flag configs (the alloc landed < 4GB —
mapped; the m4096 high RAM excluded by the 4GB clamp).

## The allocation bound (the recorded decision)

The baseline's current_limit = get_max_mapped() = max_pfn << PAGE_SHIFT
(setup.c:1158 — the direct map's extent, init_mem_mapping :1138); the
payload has NO direct map — its early-boot PD covers [0, 4GB) (entry32
— 2048 × 2MB) → the bound = min(highest_region_end, 4GB). The clamp is
inert for ≤ 2GB configs (the free ranges bound the alloc below the
faithful bound); effective at -m 4096 (the high RAM excluded — the
alloc lands in the low RAM, mapped). Recorded in the design §7.3
refinement + the flow's doc comment.

## The chunk machinery deferral (the design refinement)

The f.3 scope EXCLUDES pcpu_alloc_first_chunk (:1351-1430) + the
slot/list/bitmap/md bookkeeping (:2685-2741) — deferred to f.3b: the
payload's consumers are STATIC per-cpu variables (the qspinlock qnodes
qspinlock.c:80 DEFINE_PER_CPU_ALIGNED; the vbq/vfree vmalloc.c:2634/
:93 DEFINE_PER_CPU) — no dynamic pcpu_alloc consumer yet; the
deferred trigger = the first dynamic per-cpu allocation. Recorded in
the design §7.3 refinement.

## Files

- `ferrinux-mb18f3-{reg,flag}-{256,512,2048,4096}-*.log[.meta]` — the
  boot captures (the qemu-logs originals copied).
- `build-record-mb18f3.json` — the image build record.

## Notes

- The host pins: rust/percpu/tests/percpu_embed_tests.rs 10/10 (the
  payload sizing 80/8192/28672/2MiB → upa 4 / nr_units 4 / unit_size
  524288 / size_sum 40960; the embed arithmetic; the sanity checks +
  the violations; the delta producer; the pipeline). The pre-existing
  percpu_layout_tests 11/11 unchanged.
- The M-B.15 "Embedded ..." window stays deferred (image-specific —
  open item (iv)); the flow computes the same figures (the sizing→
  layout pipeline — host-tested).