# M-B.14b — the vfs-caches-early payload integration + boot matrix ×8

Design `docs/design/x86-memory-slice.md` §3.17 (M-B.14a analysis →
M-B.14b integration). The Dentry/Inode-cache hash prints
(vfs_caches_init_early) at the payload position + the +3MB memblock
reservation model + the boot matrix ×8.

## What landed

- `mb14_vfs_caches_early` (rust/kernel-x86-64/src/main.rs): the
  Dentry/Inode-cache hash window at the payload position (after the
  mb9 zone cluster — the Initmem/unavailable window, before the mb10
  zonelist cluster; baseline order mm_core_init_early :1023 →
  vfs_caches_init_early :1059 → mm_core_init :1062, golden m2048
  0.063086/0.063349 < zonelists 0.068018).
  - `mb14_nr_kernel_pages`: `calc_nr_kernel_pages` (mm_init.c:1253-
    1275) — the free-memblock page counts over `buddy::FreeRangeWalk`
    (the `for_each_free_mem_range` engine); x86_64 no-HIGHMEM →
    nr_all ≡ nr_kernel.
  - `mb14_hash_sizing`: `alloc_large_system_hash` auto-sizing
    (mm_init.c:2325-2371) — round_up(,256) → adapt-scale loop
    (ADAPT_SCALE_NPAGES 16M — never iterates at corpus sizes) → scale
    shift (dentry 13 → >>1; inode 14 → >>2) → low floor (×8 < 4096 →
    512) → roundup_pow_of_two → max = nr_all×32 (min 0x80000000) →
    the low/high clamps → ilog2 → size = 8 << log2qty.
  - `mb14_get_order` (asm-generic/getorder.h:41-47 — fls64((size-1)
    >> 12)); `mb14_roundup_pow_of_two`; `mb14_ilog2` (fls64 − 1).
  - The memblock_alloc side effect (HASH_EARLY|HASH_ZERO —
    :2372-2374, align SMP_CACHE_BYTES = 64): `alloc_range` top-down
    (the M-B.7 slice shape; the position unobservable beyond the
    totals — recorded) + the reserved-list growth (the §3.17 DECISION
    — modeled: the chain fidelity; the reported figures narrow toward
    the golden; the HARD checks unaffected). The failure →
    panic("Failed to allocate %s hash table\n") fail-loud model (the
    memblock_alloc internal panic makes the do-while retry dead —
    recorded).
  - The prints (dcache_init_early fs/dcache.c:3494-3516 scale 13
    low 2, THEN inode_init_early fs/inode.c:2654-2672 scale 14 low 0
    — the golden order 0.063086 < 0.063349):
    `"%s hash table entries: %ld (order: %d, %lu bytes, %s)\n"` —
    entries = 1 << log2qty, order = get_order(size), virt = false →
    "linear" (memblock path).
  - The shift/mask side effects (d_hash_shift = 32 − log2qty;
    i_hash_shift/i_hash_mask) — internal, not boot-observable
    (recorded).
- Gating: the enclosing `ferrinux.meminfo` gate (mb5c_memory_
  accounting) — reg boots stay protocol-clean (0 hash lines ×4
  verified); flag boots emit.

## The hand-derived pins (M-B.10 pattern — derived FIRST, verified after)

The sizing input = the payload's free-memblock page count at the
window = the golden zonelists `Total pages` figure (the same
free-range sum — free_area_init computes both from the same snapshot;
the M-B.10/M-B.11 records pinned the payload's zonelist totals
golden-exact): m256 65405 / m512 130941 / m2048 524157 / m4096
1048445.

| cfg | Total pages | round_up(,256) | Dentry (>>1 → pow2) | Inode (>>2 → pow2) |
|-----|------------|----------------|---------------------|--------------------|
| 256 | 65405 | 65536 | 32768 (2^15, ord 6, 262144 B) | 16384 (2^14, ord 5, 131072 B) |
| 512 | 130941 | 131072 | 65536 (2^16, ord 7, 524288 B) | 32768 (2^15, ord 6, 262144 B) |
| 2048 | 524157 | 524288 | 262144 (2^18, ord 9, 2097152 B) | 131072 (2^17, ord 8, 1048576 B) |
| 4096 | 1048445 | 1048576 | 524288 (2^19, ord 10, 4194304 B) | 262144 (2^18, ord 9, 2097152 B) |

All four match the reference goldens byte-exact (the m2048 golden
anchor 262144/9/2097152 + 131072/8/1048576 — reference-defconfig-
boot.log 0.063086/0.063349). The adapt-scale loop never iterates
(numentries ≤ 2^20 < 16M); the max clamp never fires (nr_all×32 ≥
2^21 > the largest dentry 2^19); the low floor never fires.

## The boot matrix ×8 (this directory)

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb14-reg-{256,512,2048,4096} | compare_boot.py strict (conditions/e820/gaps/protocol byte-exact) | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb14-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 |

- 8/8 RAN-TO-END (isa-debug-exit); 0 `FERRINUX-PANIC-MODEL` /
  `MB5A: PANIC` markers in all 8 captures.
- The flag captures emit the hand-derived pins ×4 byte-exact; the reg
  captures emit 0 hash lines (protocol-clean — the gate discipline).
- The line order (flag-2048 capture): Initmem/unavailable window →
  Dentry/Inode → zonelists → Memory: (the golden order).
- Image sha256 42b0b917efe2bb1eead25cd18081abc6e478c6d62fb2f5e3295a238592a73a95
  (the final binary — the div_ceil cleanup rebuild; the matrix re-run
  on it: 12/12 gates DIFF-PASS).

## The Memory: figures (the §3.4 image-specific class — reported)

m2048 flag: available 2094960K → 2091376K (−3584K); reserved 1668K
→ 5252K (+3584K). The delta decomposition: +3072K the hash
reservations (2097152 + 1048576 bytes — the §3.17 DECISION modeled) +
~512K the image growth (the M-B.13 statics — code +30K, bss +1422K,
rwdata −944K). The replacement-side identity available + reserved ==
total HOLDS (2091376 + 5252 = 2096628); the TOTAL = the golden
(e820-derived invariant). The golden reserved (79724K — the full
C-kernel reservations) remains unmodeled by design (the slice models
the boot-window reservations only — the §3.4 class).

## Reproduce

```sh
cd rust && cargo run -p xtask -- build --record build-record-mb14.json
cd ..
# reg ×4 (the strict protocol gate — the window is flag-gated):
tools/qemu/run_kernel.sh --kernel rust/dist/ferrinux-mb1-x86_64.bin \
  --tag ferrinux-mb14-reg-2048 --memory 2048 --timeout 300 \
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
(the xtask pipeline — the same as M-B.11b/c/d, M-B.12d). No oracle leg
(the M-B.14c DECISION — the sizing is hand-derivable + the golden
anchor verifies m2048 exactly; design §3.17).