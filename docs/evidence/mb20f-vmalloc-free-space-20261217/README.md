# M-B.20f evidence — the vmalloc free-space payload integration (2026-12-17)

The vmap_init_free_space window (design `docs/design/rbtree-slice.md`
§5/§7 M-B.20f; mm/vmalloc.c:5577 + :5578) integrated into the payload
(`rust/kernel-x86-64/src/main.rs` `mb20_vmalloc_free_space` after
mb19b) and verified by the boot matrix ×8.

## Result

**Boot matrix ×8 ALL DIFF-PASS** (image sha256
`33d4bde937c71045ea77a8f5807f1cfffc6ed5a5ca4676c06e1631d3545d5051`,
record build-record-mb20f.json — this directory):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb20f-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb20f-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 |

- 8/8 RAN-TO-END (qemu_exit=99 / isa-debug-exit); 0 `FERRINUX-PANIC-
  MODEL` / `MB5A: PANIC` / "Failed to allocate" markers (silent — the
  golden emits nothing here; vmap_init_free_space has no output path).
- Memory identity holds at m2048: 2090848K available + 5780K reserved
  = 2096628K total; the K-granularity footprint STABLE vs mb19b
  (rwdata 477K / bss 2025K — the MB20_VA_STATE .data 256 B is below
  the K granularity).
- **The static placement** (nm-verified, the deps artifact):
  MB20_VA_STATE `d` (.data — 0x101d288, 256 B — the new() non-zero
  init: the LIST_HEAD sentinel (vmalloc.c:909) + the tree's ADDR_NONE
  empty root — the MB13E_SLUB_STATE precedent for small non-zero
  states; the M-B.12d .data-bloat concern is the 532 KB class).
  MB19B_VMAP_STATE `b` (.bss — unchanged). MB20_VMAP_INITIALIZED:
  merged by the linker (zero-init bool, write-only in the slice —
  recorded; the consumers are the later vmalloc units).

## The window (payload)

`mb20_vmalloc_free_space` after `mb19b_vmalloc_init` (the :5577 call
follows the :5558 call): the crate's `vmap_init_free_space(&[])` (the
payload's vmlist ≡ empty — the M-B.19b recorded fact: the gap loop
:5420-5434 never iterates; the final-gap branch :5436-5446 fires —
ONE zalloc + the single augmented insert of [1, ULONG_MAX)) +
`MB20_VMAP_INITIALIZED = true` (:5578). Flag-gated (the caller block's
ferrinux.meminfo gate — the reg ×4 strict-protocol gate holds). The
per-cpu vbq+vfree loop (:5542-5551) + the shrinker (:5580-5588):
DEFERRED (the per-cpu runtime / the shrinker unit — triggers
recorded).

## Files

- `ferrinux-mb20f-{reg,flag}-{256,512,2048,4096}-*.log[.meta]` — the
  boot captures (the qemu-logs originals copied).
- `build-record-mb20f.json` — the image build record.

## Notes

- The build-toolchain anomaly (the release/ferrinux-x86_64 hardlink
  entry becoming unopenable post-build — listdir-visible, stat ENOENT;
  the manual `cargo build -p` stub artifact clobbering the hardlink):
  the xtask builds are canonical (the ELF verified DURING the build —
  entry32/entry64 VMA + _end + readelf sections + objcopy); the nm
  verification ran on the deps artifact (accessible). Recorded (the
  harness-side artifact, not a code/behavior issue).
- The differential chain: the crate algorithms (M-B.20e.1 pins
  VM1-VM9) + the wrapper family (M-B.20e.2 oracle DIFF-PASS 670 lines)
  + this integration (the boot matrix ×8) — the layering residual
  (mirror-vs-payload) closed at the boot level for the easy path (the
  M-B.7c precedent).