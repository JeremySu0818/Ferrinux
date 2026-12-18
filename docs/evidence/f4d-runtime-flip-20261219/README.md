# F.4d — the runtime-owner FLIP (the count model retires from the payload)

LANDED 2026-12-19 — final matrix f4-d 20/20 (all checks green; flag geometries 4/1/2/1 bounded PIT retries — documented flake class).

- Image: 12d2e51168f77b7271109c32b5dc1002997c4bd8327a91a59b9e5fbf5ee93a00
  (dist/build-record-f4d.json, milestone F.4d).
- Host gates (all re-run on the FINAL flipped tree): buddy workspace
  tests 623/0 (incl. the 6 new buddy_objfree_f4d_tests cells: the
  frozen-free leg + coalescence + folds, the order-4 direct leg, the
  fail-loud guards, the HIGHATOMIC-map drain cell (the C
  free_pcppages_bulk :1525 map re-read — the commit clamp steers only
  the PCP list), pfn_in_buddy containment, listed==stat under load);
  buddy lib clippy 0; payload clippy EXACTLY the 8-baseline after
  retiring 5 dead helpers (panic_model_buddy_alloc_sink_fail /
  runtime_fail / conservation_cell / conservation_total +
  alloc_error_text — dead_code-enumerated, zero warnings introduced);
  tools/oracle/buddy-alloc/run.sh f4d: DIFF-PASS 260 (C==count) AND
  OBJ-DIFF-PASS 260 (C==object) with the clamp legs live; 
  tools/oracle/slub-init/run.sh: DIFF-PASS 1670 lines — the REAL
  kmem_cache_init chain now consuming the OBJECT buddy reproduces the
  C oracle byte-exactly (the central F.4 re-earn).
- smoke/flag-256.log: single boot on the new image — 0 panic
  sentinels; Memory: `254124K/261620K available (371K code, 526K
  rwdata, 22K rodata, 0K init, 1727K bss, 7412K reserved, 0K cma)`
  vs the f4-b era `252696K/261620K (377K, ..., 3149K bss, 8840K
  reserved)`: bss −1422K + code −6K + rodata −1K = the retired
  MB11_ALLOC_MODEL static + D21 block + helpers; totalram +357 pages
  (reserved −1428K) = the released image reservation entering the
  boot fold; available +1428K = the same pages free in the OBJECT
  buddy at mem_init; the denominator (physpages) and the SLUB banner
  and Freeing-initrd lines byte-identical. Signature IDENTICAL in
  kind to the recorded f3e static-retirement precedent (inventory 08
  F.3e). All four flag-checkers PASS on the golden m256 contract
  (smoke/check_*.txt rc=0).
- New fixture corrections: the object seed's C-structural alignment
  guard rejected the count-era pfn 500 at order 3 — the sheaf LP3 +
  vmalloc VN3/6/7 fixtures re-anchored to the aligned 504
  (assertions re-derived); one stale push_tail comment in
  slab_tests.rs corrected (the object TAIL-insert order).
- matrix-f4-d/: the 20-check boot matrix 20/20 (attempts.txt + cmp-* + logs, included).
- oracle-buddy-alloc-f4d/: the F.4d re-run corpus outputs (diff.txt +
  obj-diff.txt BOTH empty; provenance.json hashes).
