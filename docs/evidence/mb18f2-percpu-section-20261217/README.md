# M-B.18f.2 evidence — the payload .data..percpu section (2026-12-17)

The first per-cpu variables (design `docs/design/percpu-slice.md` §7.3
f.2) + the `.data..percpu` section infrastructure (link.ld —
`__per_cpu_start`/`__per_cpu_end`, the percpu.c:2822 static_size
bounds) + the boot-level section sanity check.

## Result

**Boot matrix ×8 ALL DIFF-PASS** (image sha256
`db7a836f85ed4db9d1c99df818c30f4f3550b2ef3d84d0d5d40ff6f4f6ef58b7`,
record build-record-mb18f2.json — this directory):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb18f2-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb18f2-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 |

- 8/8 RAN-TO-END; 0 `FERRINUX-PANIC-MODEL` / `MB5A: PANIC` markers —
  the section check (`mb18f_percpu_section_check` — the static_size
  precondition precursor, percpu.c:2600/:2601) passed silently on all
  8 boots (the reg ×4 exercise it — unconditional).
- Memory identity holds at m2048: 2090844K available + 5784K reserved
  = 2096628K total (the total UNCHANGED — the hard check [3]; the
  image-specific figures moved +4K/-4K: the per-cpu section is
  page-aligned → the image grew 1 page → reserved +1 page; the
  §3.4 recorded image-specific divergence — [5] reported-not-required).

## The static placement (nm-verified, the deps artifact)

- `.data..percpu` PROGBITS @0x1095000, size **0x50 = 80 B** (the two
  templates; align 8).
- `__per_cpu_start` = 0x1095000 (page-aligned — offset_in_page = 0,
  percpu.c:2601), `__per_cpu_end` = 0x1095050 → static_size = 80.
- MB18F_VFREE_DEFERRED @0x1095000 (offset 0, 40 B), MB18F_VMAP_BLOCK_
  QUEUE @0x1095028 (offset 40, 40 B) — both within the section,
  8-aligned (lld's placement order; the C does not pin the order —
  the check verifies containment + alignment + the total only).

## The link.ld pattern fix (caught on the first build)

The first build placed the templates in `.data` (the `.data` section's
`*(.data .data.*)` wildcard swept the `.data..percpu` input sections —
`*` matches the second `.`). Fixed to the baseline DATA_MAIN pattern
(include/asm-generic/vmlinux.lds.h:135 — `.data.[0-9a-zA-Z_]*`, the
character class EXCLUDES `.data..percpu`). The broken build (image
f888c99b…) is superseded; the fix is recorded in link.ld's comment.

## Files

- `ferrinux-mb18f2-{reg,flag}-{256,512,2048,4096}-*.log[.meta]` — the
  boot captures (the qemu-logs originals copied).
- `build-record-mb18f2.json` — the image build record.

## Notes

- The vbq loop body (vmalloc.c:5542-5552 — the semantic initializer)
  stays blocked on the llist/workqueue/xarray primitives (recorded —
  the f.4+ consumers); the VARIABLES + the section (this unit) are
  NOT blocked (the design §7.3 f.2 scope).
- The M-B.15 percpu WINDOW/print stays deferred (image-specific —
  open item (iv)); the static_size model (this unit) is the f.3
  embed flow's input.