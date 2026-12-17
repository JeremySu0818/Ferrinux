# M-B.16b — the post-Memory: head cache window (ptlock_cache_init)

Design `docs/design/x86-memory-slice.md` §3.19 (M-B.16a analysis →
M-B.16b integration). The mm_core_init tail AFTER the Memory: emit —
the first post-Memory: mechanism window (the page-tables/VM slice
head).

## What landed

- `mb16_pgtable_head_window` (rust/kernel-x86-64/src/main.rs): the
  post-Memory: head cache window at the mb5c tail (after the Memory:
  emit — the mm_core_init tail order :2677-2679 follow mem_init
  :2669). Flag-gated (the enclosing `ferrinux.meminfo` gate — the reg
  ×4 strict-protocol gate holds; the flag ×4 boots exercise it).
  - **ptlock_cache_init** (mm/memory.c:7803): `kmem_cache_create
    ("page->ptl", sizeof(spinlock_t), 0, SLAB_PANIC, NULL)` over the
    mb13e-initialized SLUB state (MB13E_SLUB_STATE + MB11_ALLOC_MODEL,
    the mb13e handoff). object_size = sizeof(spinlock_t) = **4** on
    x86_64 defconfig: !CONFIG_DEBUG_SPINLOCK / !CONFIG_DEBUG_LOCK_ALLOC
    → spinlock_t = raw_spinlock = arch_spinlock_t (the qspinlock union,
    include/asm-generic/qspinlock_types.h:14-44 — 4 bytes). The args
    = the C zeroed kmem_args (align 0, no freeptr, no ctor, no sheaf —
    KmemCacheArgs::new()). SLAB_PANIC → fail-loud
    (panic_model_slub_init_fail).
  - **pgtable_cache_init** (mm_init.c:2678): WEAK NO-OP on x86 (init/
    main.c:803 `__weak pgtable_cache_init(void) { }` — only
    powerpc/arm64/sparc/riscv/sh override; x86 alloc_pages page tables
    — no cache). Recorded (no modeling).
  - **debug_objects_mem_init** (mm_init.c:2679): no-op (CONFIG_DEBUG_
    OBJECTS unset — defconfig). Recorded.
  - SILENT — no new output (the golden emits nothing between Memory:
    and devtmpfs, later slices). The fail-loud panic on a SLAB_PANIC
    violation is the empirical test.
- The zonelist + order_cfg mirror the mb13e/mb12 construction (the
  populated zones descending; the SLUB order config from the crate
  constants).

## The boot matrix ×8 (this directory)

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb16-reg-{256,512,2048,4096} | compare_boot.py strict (conditions/e820/gaps/protocol byte-exact) | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb16-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 |

- 8/8 RAN-TO-END (isa-debug-exit, qemu_exit=99); 0 `FERRINUX-PANIC-
  MODEL` / `MB5A: PANIC` markers in all 8 captures (the window ran
  silently — kmem_cache_create "page->ptl" succeeded; no fail-loud).
- The window is silent: the flag-2048 capture shows SLUB banner →
  Memory: → done marker (no new lines — the mechanism runs between
  Memory: and the shutdown).
- clippy: 8 pre-existing kernel-x86-64 warnings (main.rs:89/369/743/
  744/1209/1303/1410/1738) — NONE in the new code (no new warnings).
- Image sha256 991fd452193dc5182a833669acfe783b945d769ad98b51855a12a
  79ff1ebab2d.

## The Memory: figures (the §3.4 image-specific class — reported)

m2048 flag: available 2091372K / reserved 5256K (vs M-B.14b 2091376K
/ 5252K — delta −4K/+4K = the image growth from the new window code,
the §3.4 class; the ptlock cache allocates from buddy/SLUB, NOT
memblock — reserved tracks the image reservation only). The identity
available + reserved == total HOLDS (2091372 + 5256 = 2096628 = the
e820-derived total, unchanged).

## Reproduce

```sh
cd rust && cargo run -p xtask -- build --record build-record-mb16.json
cd ..
# reg ×4 (the strict protocol gate — the window is flag-gated):
tools/qemu/run_kernel.sh --kernel rust/dist/ferrinux-mb1-x86_64.bin \
  --tag ferrinux-mb16-reg-2048 --memory 2048 --timeout 300 \
  --append "console=ttyS0 panic=-1" --marker "FERRINUX-MB5A: done"
# flag ×4 (the window path): add ferrinux.meminfo to --append
# per-config: --memory {256,512,4096}
python3 tools/tests/compare_boot.py --golden tests/golden/reference-<cfg>-boot.log \
  --replacement <reg-capture>.log --golden-meta ... --replacement-meta ...
python3 tools/tests/check_meminfo.py --golden tests/golden/reference-<cfg>-boot.log \
  --replacement <flag-capture>.log
python3 tools/tests/check_zonemap.py  --golden tests/golden/reference-<cfg>-boot.log \
  --replacement <flag-capture>.log
```

TEST-ONLY tooling note: the boot matrix uses the verification image
(ferrinux-mb1-x86_64.bin — the build artifact), NOT the reference
bzImage. The goldens are the reference captures (tests/golden/).