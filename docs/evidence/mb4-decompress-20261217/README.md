# M-B.4 decompressor verification — 2026-12-17

Evidence for the M-B.4 compression decision + in-tree Rust decompressor
(`rust/decompress-gz/`). Decision rationale and baseline-semantics mirror
table: `docs/design/x86-boot-slice.md` (M-B.4 entry).

## What `test-output.log` contains

- `cargo test -p decompress-gz -- --nocapture` (toolchain recorded in the
  log header): **15/15 passed** — crc vectors, gzip happy paths
  (stored/dynamic/FNAME/FEXTRA/FCOMMENT/HCRC/trailing-data), raw
  inflate (stored/dynamic/fixed), error classes (not-gzip, header
  truncation, stream truncation, corruption-never-panics, dst
  exhaustion, baseline error-string mapping), and the baseline payload
  differential.
- **Baseline payload differential** (the core verification): the
  reference bzImage's own gzip stream (located by its single magic
  occurrence) decompressed with THIS crate →
  `15,466,812 gzip bytes -> 45,580,128 bytes out (vmlinux.bin 44,740,128
  + relocs 840,000) in 1.56s; byte-exact; trailer CRC32+ISIZE verified`.
  Ground truth: the compression INPUT is `vmlinux.bin.all`
  (arch/x86/boot/compressed/Makefile:132-136, CONFIG_X86_NEED_RELOCS=y) =
  vmlinux.bin ++ vmlinux.relocs. The test's initial expectation (bin
  alone) was wrong; zlib ground-truth decompression corrected it — and
  the crate's DstExhausted fired exactly at the true output boundary,
  independently corroborating the size.
- `cargo build -p decompress-gz --target x86_64-unknown-none`: no_std
  bare-target build OK (early-boot usability precondition).

## Fixtures

`rust/decompress-gz/tests/common/mod.rs` — 13 embedded streams generated
by host tooling (python zlib/gzip, mtime=0) on 2026-12-17; every stream
cross-verified against zlib at generation time (raw decompress equality /
header-field assertions); recipe recorded in the file header. Hand-built
streams: fixed-Huffman literal block (zlib-verified) and the
FEXTRA/FCOMMENT/HCRC header variants.

## Gating semantics

The differential test is environment-gated (FERRINUX_REF_BUILD env or
auto-detect under /home/jeremy/ferrinux-ref/builds/defconfig-*/): when
the reference tree is absent it prints an explicit SKIP — never a silent
pass. In this environment it RUNS (output above).

## Not covered here (tracked elsewhere)

- Boot integration of the decompressor (mkpiggy/ZO_ geometry,
  memory-aware decompression destination, reloc application) — image
  milestone after M-B.5; design doc M-B.4 entry records the deferral and
  the deviation status of the uncompressed slices.
- Compression-side tooling (xtask will use host gzip — build tooling,
  permitted format — at the image milestone).