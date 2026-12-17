# M-B.19b.3 — the vmap_init_nodes payload integration

Design `docs/design/x86-memory-slice.md` §3.19 M-B.19 (b.1 the slub
large-kmalloc path → b.2 the rust/vmalloc crate → **b.3 this**). The
vmalloc_init node layer (mm/vmalloc.c:5558 — `vmap_init_nodes()`) over
the probe-verified large-kmalloc path (M-B.19b.1) + the vmap_node model
(M-B.19b.2).

## What landed

- `mb19b_vmalloc_init` (rust/kernel-x86-64/src/main.rs): after mb16c
  (the :5558 call follows the :5540 vmap_area cache), flag-gated
  (the window function's ferrinux.meminfo gate), SILENT on success.
  - n = clamp(num_possible_cpus, 1, 128) = 4 (NR_CPU_IDS — the
    golden's -smp 4) → kmalloc_objs(6272, 4, GFP_NOWAIT) = 25088 →
    the LARGE kmalloc path (get_order(25088) = 3) → the globals
    (vmap_zone_size 65536 / nr_vmap_nodes 4) + the init loop ×4 nodes.
  - `MB19B_VMAP_STATE` .bss static (~532 KB — `new_zero()` all-zero
    const init → .bss NOLOAD verified via nm: symbol 'b', size 0x82020;
    the :983-984 defaults via the runtime `init_defaults()` — the
    M-B.12e precedent, the M-B.12d .data-bloat avoidance).
  - The pr_err branch (:5477-5479) emits the message via record()
    (failure-path fidelity — unreachable under the golden conditions:
    0 "Failed to allocate" lines in all 8 captures).
  - `panic_model_vmalloc_init_fail` sentinel (the model-violation Err
    path; the baseline's NULL outcome is the graceful pr_err branch).
- vmalloc lib: `new_zero()` + `init_defaults()` (ADDITIVE — `new()`
  unchanged; the VN8 pin: new_zero+init_defaults == new field-for-field).
- The clippy doc-list warning in the new code fixed pre-verification
  (the `+ ` line-start rephrased — the mb16c "8 pre-existing" standard
  holds: no new warnings; the doc-only rebuild changed the build
  timestamp → the matrix re-run against the committed image ffc9d6ba).

## The boot matrix ×8 (this directory)

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb19b-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb19b-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 |

- 8/8 RAN-TO-END (qemu_exit=99); 0 `FERRINUX-PANIC-MODEL` / `MB5A:
  PANIC` / "Failed to allocate" markers (the node array allocated —
  the large path succeeded at ALL 4 geometries; silent).
- Image sha256 ffc9d6ba046685229ce1eb6bf53edfcab9c103afb1f7a314f11cd
  00d8b5889f7 (record rust/dist/build-record-mb19b.json).
- **THE STACK FITS at all sizes**: vmap_init_nodes → kmalloc_objs →
  kmalloc_large → get_page_from_freelist → rmqueue ran on the 16 KiB
  boot stack (no panic; the marker emitted after) — the chain depth
  class = the mb13e init chain (verified).

## The Memory: figures (the §3.4 image-specific class — reported)

m2048 flag: available 2090848K / reserved 5780K. The identity
available + reserved == total holds (2090848 + 5780 = 2096628 = the
e820-derived total). The reserved delta vs M-B.16c (5256K) = +524K ≈
the MB19B_VMAP_STATE .bss 520K + the code growth ~4K (the .bss NOLOAD
is memory-cost-only; rwdata 477K STABLE = the pre-existing MB13E_
SLUB_STATE .data placement — nm-verified, NOT this unit). bss 2025K
= the prior .bss + the 520K VmapState.

## Reproduce

```sh
cd rust && cargo run -p xtask -- build --record build-record-mb19b.json --milestone mb19b
cd ..
# reg ×4 / flag ×4 per tools/qemu/run_kernel.sh + tools/tests/{compare_
# boot,check_meminfo,check_zonemap}.py (the M-B.13e/16c pattern —
# goldens reference-m256/m512/defconfig(2048)/m4096-boot.log).
```

TEST-ONLY tooling note: the boot matrix uses the verification image
(ferrinux-mb1-x86_64.bin), NOT the reference bzImage. The goldens are
the reference captures (tests/golden/).