# M-B.16c — the vmalloc_init head: the vmap_area cache

Design `docs/design/x86-memory-slice.md` §3.19 (M-B.16a analysis →
M-B.16b head cache → M-B.16c vmalloc_init head). The vmalloc_init
first line (mm/vmalloc.c:5540 — `vmap_area_cachep = KMEM_CACHE(vmap_area,
SLAB_PANIC)`), the VM core's foundational cache.

## What landed

- `mb16c_vmalloc_init` (rust/kernel-x86-64/src/main.rs): the
  vmalloc_init head — the vmap_area cache — at the mb5c tail (after
  mb16b — the :2680 vmalloc_init follows the :2677 ptlock), flag-gated,
  silent.
  - **vmap_area cache** (KMEM_CACHE "vmap_area"): object_size =
    sizeof(struct vmap_area) = **72** on x86_64 defconfig — va_start 8 +
    va_end 8 + rb_node 24 + list 16 + union 8 + flags 8 (include/
    linux/vmalloc.h:71-89 — rb_node 24 = __rb_parent_color 8 + rb_right
    8 + rb_left 8; list 16 = next 8 + prev 8; union = max(unsigned
    long, pointer) = 8). align = __alignof__ = **8** (the KMEM_CACHE
    `.align` field — distinct from the ptlock align 0). SLAB_PANIC →
    fail-loud (panic_model_slub_init_fail).
  - THE REST OF vmalloc_init DEFERRED (design §3.19 decomposition —
    blocked on the Phase 3.2 concurrency/data-structure primitives):
    vmap_init_nodes (kmalloc_objs — not in the crate; mm/vmalloc.c:
    5449), vmap_init_free_space (rbtree; :5407), the per-cpu
    vmap_block_queue/vfree_deferred (spinlock/workqueue/xarray; :5542-
    5553), the vmap-node shrinker (:5580-5588). Triggers recorded.
- The zonelist + order_cfg mirror the mb13e/mb12/mb16b construction.

## The boot matrix ×8 (this directory)

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb16c-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb16c-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 |

- 8/8 RAN-TO-END (qemu_exit=99); 0 `FERRINUX-PANIC-MODEL` / `MB5A:
  PANIC` markers (the vmap_area cache created silently — no fail-loud).
- clippy: 8 pre-existing kernel-x86-64 warnings — NONE in the new code.
- Image sha256 639c73c973654079f311247ff8fa8c5bde984b8a053013b66a12c
  3a419cbb682.

## The Memory: figures (the §3.4 image-specific class — reported)

m2048 flag: available 2091372K / reserved 5256K — STABLE vs M-B.16b
(the mb16c code fit within the K granularity — no section-boundary
crossing). The identity available + reserved == total holds (2091372 +
5256 = 2096628 = the e820-derived total).

## Reproduce

```sh
cd rust && cargo run -p xtask -- build --record build-record-mb16c.json
cd ..
# reg ×4 / flag ×4 per tools/qemu/run_kernel.sh + tools/tests/{compare_
# boot,check_meminfo,check_zonemap}.py (the M-B.16b pattern).
```

TEST-ONLY tooling note: the boot matrix uses the verification image
(ferrinux-mb1-x86_64.bin), NOT the reference bzImage. The goldens are
the reference captures (tests/golden/).