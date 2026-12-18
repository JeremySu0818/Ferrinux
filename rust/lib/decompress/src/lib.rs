// SPDX-License-Identifier: GPL-2.0-only
// decompress-gz — Ferrinux in-tree Rust gzip/DEFLATE decompressor (M-B.4).
//
// WHY THIS CRATE EXISTS (decision recorded in docs/design/x86-boot-slice.md,
// "M-B.4 compression decision"): the baseline boots a gzip-compressed
// payload (reference defconfig: CONFIG_KERNEL_GZIP=y) whose decompressor is
// the kernel's in-tree vendored zlib inflate (lib/zlib_inflate/, driven by
// lib/decompress_inflate.c). The mission rewrites kernel logic in Rust with
// no external crate dependencies (the baseline's own precedent is in-tree
// vendoring, not dependency-taking), so the decompressor is implemented
// here from the specifications — RFC 1951 (DEFLATE) and RFC 1952 (gzip) —
// plus the baseline's observed behavior. NO zlib source is copied or
// transpiled; this is original code (GPL-2.0-only, matching the kernel).
//
// BASELINE SEMANTICS MIRRORED (lib/decompress_inflate.c, v7.3.9):
//   - header check: >= 10 bytes, magic 1f 8b 08            -> "Not a gzip file"
//   - fixed 10-byte header skip + optional NUL-terminated
//     filename when FLG bit 3 (FNAME) is set; filename
//     exhausting the buffer                          -> "header error"
//     (NOTE: the baseline boot path does NOT skip
//      FEXTRA/FCOMMENT/HCRC — a quirk that matters only
//      for streams carrying those flags; the baseline
//      build never produces them (host gzip emits
//      FLG=0 here). This crate parses the FULL RFC 1952
//      header — a strict superset, identical behavior
//      for FLG=0 streams. Divergence recorded in the
//      design doc.)
//   - payload decompressed as RAW DEFLATE (zlib
//     inflateInit2(-MAX_WBITS), window 32 KiB)
//   - CRC32/ISIZE trailer: the baseline NEVER verifies
//     it (raw inflate never reaches it). Mirrored:
//     gunzip_to does not enforce the trailer. The
//     crc32 utility is provided for tooling/tests.
//   - end of stream: Z_STREAM_END == success; any other
//     inflate error, including output-buffer
//     exhaustion, == "uncompression error" (fatal in
//     the baseline boot path). Mapped here to
//     GzError::Inflate(InflateError::DstExhausted) etc.
//
// BOOT INTEGRATION STATUS (tracked, not silent): the decompressor is
// implemented + differentially tested (tests/baseline_diff.rs) but NOT yet
// wired into the image build — the boot decompressor stub needs memory-map
// awareness (safe decompression destination = reserved region), which
// lands with M-B.5. M-B.1..M-B.3 images remain protocol-valid
// uncompressed (loaders do not inspect compression; proven by three
// boots + two DIFF-PASS runs).
//
// Environment: no_std (early-boot usable); tests run on the host via
// tests/ integration tests (std harness).

#![no_std]
#![forbid(unsafe_code)]

pub mod crc32;
pub mod gzip;
pub mod inflate;

pub use crc32::crc32;
pub use gzip::{gunzip_to, GzError};
pub use inflate::{inflate_to, InflateError};