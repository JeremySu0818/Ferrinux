// SPDX-License-Identifier: GPL-2.0-only
// RFC 1952 gzip container: header validation + raw-DEFLATE handoff,
// mirroring the baseline boot decompressor's observable semantics
// (lib/decompress_inflate.c __gunzip) with one recorded, deliberate
// superset: the baseline boot path skips only the fixed 10-byte header +
// an optional FNAME string (FLG bit 3); it does NOT skip FEXTRA (bit 2),
// FCOMMENT (bit 4), or HCRC (bit 1) fields. That quirk matters only for
// streams carrying those flags — the baseline build never produces them
// (host gzip emits FLG=0 for the kernel payload; verified on the
// reference bzImage: the single gzip stream there has FLG=0x00). This
// crate parses the full RFC 1952 header, which is byte-identical in
// behavior for FLG=0 streams and strictly more correct otherwise.
//
// Trailer (CRC32 + ISIZE): the baseline NEVER verifies it (raw inflate
// stops at the DEFLATE end-of-block; *pos adds +8 only to report the
// stream end past the trailer). Mirrored: gunzip_to does not enforce the
// trailer. decompress_gz::crc32 is provided for tooling/tests.

use crate::inflate::{inflate_to, InflateError};
use core::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GzError {
    /// Missing/short input or wrong magic/CM. Baseline: "Not a gzip file"
    /// (lib/decompress_inflate.c:100-107 — includes the len < 10 case).
    NotAGzipFile,
    /// Header fields truncated/unterminated (baseline FNAME-exhaustion
    /// class: "header error", :117-127).
    HeaderError,
    /// DEFLATE payload failure. Baseline: "uncompression error" (fatal)
    /// or "read error" (input exhaustion via fill callback).
    Inflate(InflateError),
}

impl GzError {
    /// The baseline boot decompressor's error text for this class.
    pub fn baseline_string(&self) -> &'static str {
        match self {
            GzError::NotAGzipFile => "Not a gzip file",
            GzError::HeaderError => "header error",
            GzError::Inflate(e) => e.baseline_string(),
        }
    }
}

impl fmt::Display for GzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GzError::NotAGzipFile => f.write_str("gzip: not a gzip file (magic/CM/length)"),
            GzError::HeaderError => f.write_str("gzip: malformed header field"),
            GzError::Inflate(e) => write!(f, "{}", e),
        }
    }
}

/// Decompress a gzip stream (RFC 1952 wrapping RFC 1951 DEFLATE) from
/// `src` into `dst`. Returns the number of output bytes written.
///
/// The trailer is not enforced (baseline semantics, see module docs);
/// `src` may contain trailing data after the DEFLATE stream.
pub fn gunzip_to(src: &[u8], dst: &mut [u8]) -> Result<usize, GzError> {
    // Baseline header check (:100-107): len >= 10 and magic 1f 8b 08.
    if src.len() < 10 || src[0] != 0x1f || src[1] != 0x8b || src[2] != 0x08 {
        return Err(GzError::NotAGzipFile);
    }
    let flg = src[3];
    // Fixed 10-byte header: ID1 ID2 CM FLG MTIME(4) XFL OS
    let mut pos = 10usize;

    // FEXTRA (FLG bit 2): XLEN(2) LE + subfields — RFC 1952 §2.2.1
    // (baseline does NOT skip; superset divergence recorded above)
    if flg & 0x04 != 0 {
        if pos + 2 > src.len() {
            return Err(GzError::HeaderError);
        }
        let xlen = u16::from_le_bytes([src[pos], src[pos + 1]]) as usize;
        pos += 2;
        if pos + xlen > src.len() {
            return Err(GzError::HeaderError);
        }
        pos += xlen;
    }
    // FNAME (FLG bit 3): NUL-terminated — the baseline skips exactly this
    // field (:110-127), exhaustion => "header error"
    if flg & 0x08 != 0 {
        while pos < src.len() && src[pos] != 0 {
            pos += 1;
        }
        if pos >= src.len() {
            return Err(GzError::HeaderError);
        }
        pos += 1;
    }
    // FCOMMENT (FLG bit 4): NUL-terminated — RFC 1952 §2.2.1
    // (baseline does NOT skip; superset divergence recorded above)
    if flg & 0x10 != 0 {
        while pos < src.len() && src[pos] != 0 {
            pos += 1;
        }
        if pos >= src.len() {
            return Err(GzError::HeaderError);
        }
        pos += 1;
    }
    // HCRC (FLG bit 1): 2 bytes LE — RFC 1952 §2.2.1
    // (baseline does NOT skip; superset divergence recorded above)
    if flg & 0x02 != 0 {
        if pos + 2 > src.len() {
            return Err(GzError::HeaderError);
        }
        pos += 2;
    }

    // Raw DEFLATE payload (baseline: zlib_inflateInit2(-MAX_WBITS))
    let n = inflate_to(&src[pos..], dst).map_err(GzError::Inflate)?;
    Ok(n)
}