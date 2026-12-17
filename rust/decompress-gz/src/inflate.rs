// SPDX-License-Identifier: GPL-2.0-only
// RFC 1951 DEFLATE decompression (the raw payload format underneath the
// gzip container). Original implementation from the specification; the
// baseline boot path decompresses with the kernel's vendored zlib inflate
// (lib/zlib_inflate/) in raw mode (lib/decompress_inflate.c:
// zlib_inflateInit2(strm, -MAX_WBITS)) — same format, same window size
// (32 KiL), independent code.
//
// Design choices (recorded in the M-B.4 decision):
//   - clarity over speed: bit-at-a-time canonical Huffman decoding
//     (zlib's table-driven inflate_codes is the optimization path if
//     decompression time ever matters);
//   - no allocation: fixed-size arrays (max 288 lit/len + 32 dist
//     symbols, 19 code-length symbols);
//   - no unsafe.
//   - validation mirrors zlib's structure where cheap: over-subscribed
//     codes rejected; INCOMPLETE codes allowed (zlib accepts them — some
//     streams use a single-symbol distance code); reserved symbols
//     (lit 286/287, dist 30/31) and distances beyond the output written
//     so far rejected.

use core::fmt;

/// Decompression failures. `baseline_string` maps each class to the
/// baseline boot decompressor's error text where one exists
/// (lib/decompress_inflate.c): structural failures surface as
/// "uncompression error" (fatal) there; the split below is finer-grained
/// for our own diagnostics and future boot-integration mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InflateError {
    /// Input ended mid-stream. Baseline: "read error" (fill callback) or
    /// "uncompression error" depending on path.
    InputExhausted,
    /// Output buffer exhausted mid-stream. Baseline: zlib Z_BUF_ERROR ->
    /// "uncompression error" (fatal halt).
    DstExhausted,
    /// BTYPE == 3 (reserved). Baseline: "uncompression error".
    InvalidBlockType,
    /// Stored block LEN/NLEN mismatch. Baseline: "uncompression error".
    InvalidStoredBlock,
    /// Dynamic-block code-length description malformed (repeat without
    /// a previous length, overflow of the length arrays). Baseline:
    /// "uncompression error".
    InvalidCodeLengthCodes,
    /// Over-subscribed Huffman code. Baseline: "uncompression error".
    OverSubscribedCode,
    /// Reserved literal/length symbol 286/287. Baseline: "uncompression
    /// error".
    InvalidLengthCode,
    /// Reserved distance symbol 30/31. Baseline: "uncompression error".
    InvalidDistanceCode,
    /// Distance points before the start of the output. Baseline:
    /// "invalid distance too far back" -> "uncompression error".
    DistanceTooFarBack,
}

impl InflateError {
    /// The baseline boot decompressor's error class text (all structural
    /// inflate failures collapse to "uncompression error" there).
    pub fn baseline_string(&self) -> &'static str {
        match self {
            InflateError::InputExhausted => "read error",
            _ => "uncompression error",
        }
    }
}

impl fmt::Display for InflateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            InflateError::InputExhausted => "inflate: input exhausted mid-stream",
            InflateError::DstExhausted => "inflate: output buffer exhausted",
            InflateError::InvalidBlockType => "inflate: reserved block type 3",
            InflateError::InvalidStoredBlock => "inflate: stored block LEN/NLEN mismatch",
            InflateError::InvalidCodeLengthCodes => {
                "inflate: malformed code-length description"
            }
            InflateError::OverSubscribedCode => "inflate: over-subscribed Huffman code",
            InflateError::InvalidLengthCode => "inflate: reserved literal/length code 286/287",
            InflateError::InvalidDistanceCode => "inflate: reserved distance code 30/31",
            InflateError::DistanceTooFarBack => "inflate: distance too far back",
        })
    }
}

// ---------------------------------------------------------------------------
// bit reader (LSB-first within bytes, RFC 1951 §3.1.1)
// ---------------------------------------------------------------------------

pub struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bitbuf: u32,
    bitcnt: u32,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, bitbuf: 0, bitcnt: 0 }
    }

    /// Read `n` bits (n <= 25), LSB-first.
    pub fn bits(&mut self, n: u32) -> Result<u32, InflateError> {
        if n == 0 {
            return Ok(0);
        }
        debug_assert!(n <= 25);
        while self.bitcnt < n {
            if self.pos >= self.data.len() {
                return Err(InflateError::InputExhausted);
            }
            self.bitbuf |= (self.data[self.pos] as u32) << self.bitcnt;
            self.pos += 1;
            self.bitcnt += 8;
        }
        let mask = (1u32 << n) - 1;
        let v = self.bitbuf & mask;
        self.bitbuf >>= n;
        self.bitcnt -= n;
        Ok(v)
    }

    /// Discard bits up to the next byte boundary (stored-block entry,
    /// RFC 1951 §3.2.7: "align to a byte boundary").
    pub fn align(&mut self) {
        let r = self.bitcnt % 8;
        self.bitbuf >>= r;
        self.bitcnt -= r;
    }
}

// ---------------------------------------------------------------------------
// canonical Huffman decoding
// ---------------------------------------------------------------------------

/// Canonical Huffman code built from per-symbol bit lengths (zlib
/// inftrees-style counts + symbol ordering; decoded bit-at-a-time).
pub struct Huffman {
    /// counts[l] = number of codes of length l (l = 1..=15); counts[0] unused.
    counts: [u16; 16],
    /// symbols sorted by (length, symbol value).
    symbols: [u16; 288],
    nsymbols: usize,
}

impl Huffman {
    /// Build from code lengths (0 = leaf not present). Rejects
    /// over-subscribed codes (more codes than available at some length);
    /// allows incomplete codes (zlib behavior — e.g. single-symbol
    /// distance tables occur in the wild).
    pub fn build(lengths: &[u8]) -> Result<Self, InflateError> {
        let nsymbols = lengths.len();
        if nsymbols > 288 {
            return Err(InflateError::OverSubscribedCode);
        }
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return Err(InflateError::InvalidCodeLengthCodes);
            }
            counts[l as usize] += 1;
        }
        // Kraft sum check (zlib inflate.c BUILD: "over-subscribed")
        let mut left: i32 = 1;
        for l in 1..=15 {
            left <<= 1;
            left -= counts[l] as i32;
            if left < 0 {
                return Err(InflateError::OverSubscribedCode);
            }
        }
        // symbol offsets per length
        let mut offs = [0u16; 16];
        for l in 1..=15 {
            offs[l] = if l == 1 { 0 } else { offs[l - 1] + counts[l - 1] };
        }
        let mut symbols = [0u16; 288];
        for (i, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = i as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Huffman { counts, symbols, nsymbols })
    }

    /// Decode one symbol, LSB-first bit consumption.
    pub fn decode(&self, br: &mut BitReader) -> Result<u16, InflateError> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..=15 {
            code |= br.bits(1)? as i32;
            let count = self.counts[len] as i32;
            if code - first < count {
                let sym = self.symbols[(index + (code - first)) as usize];
                debug_assert!((sym as usize) < self.nsymbols);
                return Ok(sym);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(InflateError::InvalidCodeLengthCodes)
    }
}

// ---------------------------------------------------------------------------
// fixed Huffman tables (RFC 1951 §3.2.6)
// ---------------------------------------------------------------------------

fn fixed_lit_lengths() -> [u8; 288] {
    let mut l = [0u8; 288];
    for i in 0..=143 {
        l[i] = 8;
    }
    for i in 144..=255 {
        l[i] = 9;
    }
    for i in 256..=279 {
        l[i] = 7;
    }
    for i in 280..=287 {
        l[i] = 8;
    }
    l
}

fn fixed_dist_lengths() -> [u8; 32] {
    [5u8; 32]
}

// ---------------------------------------------------------------------------
// length/distance tables (RFC 1951 §3.2.5)
// ---------------------------------------------------------------------------

/// LEN values for length symbols 257..=285.
const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
/// Extra bits for length symbols 257..=285.
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
/// DIST values for distance symbols 0..=29.
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
/// Extra bits for distance symbols 0..=29.
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
    13, 13,
];
/// Code-length symbol order for dynamic blocks (RFC 1951 §3.2.7).
const CLORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

// ---------------------------------------------------------------------------
// block decoders
// ---------------------------------------------------------------------------

fn stored_block(br: &mut BitReader, dst: &mut [u8], written: &mut usize) -> Result<(), InflateError> {
    br.align();
    let len = br.bits(16)? as usize;
    let nlen = br.bits(16)? as u16;
    if (len as u16) != !nlen {
        return Err(InflateError::InvalidStoredBlock);
    }
    for _ in 0..len {
        if *written >= dst.len() {
            return Err(InflateError::DstExhausted);
        }
        dst[*written] = br.bits(8)? as u8;
        *written += 1;
    }
    Ok(())
}

fn huffman_block(
    br: &mut BitReader,
    lit: &Huffman,
    dist: &Huffman,
    dst: &mut [u8],
    written: &mut usize,
) -> Result<(), InflateError> {
    loop {
        let sym = lit.decode(br)?;
        if sym < 256 {
            if *written >= dst.len() {
                return Err(InflateError::DstExhausted);
            }
            dst[*written] = sym as u8;
            *written += 1;
            continue;
        }
        if sym == 256 {
            return Ok(()); // end-of-block
        }
        // length symbol 257..=285 (286/287 reserved — rejected below via
        // the table index bound)
        if sym < 257 || sym > 285 {
            return Err(InflateError::InvalidLengthCode);
        }
        let idx = (sym - 257) as usize;
        let mut length = LEN_BASE[idx] as usize;
        if LEN_EXTRA[idx] > 0 {
            length += br.bits(LEN_EXTRA[idx] as u32)? as usize;
        }
        // distance symbol
        let dsym = dist.decode(br)?;
        if dsym > 29 {
            return Err(InflateError::InvalidDistanceCode);
        }
        let d_idx = dsym as usize;
        let mut dist_val = DIST_BASE[d_idx] as usize;
        if DIST_EXTRA[d_idx] > 0 {
            dist_val += br.bits(DIST_EXTRA[d_idx] as u32)? as usize;
        }
        if dist_val > *written {
            return Err(InflateError::DistanceTooFarBack);
        }
        // copy `length` bytes from distance `dist_val` back (byte-at-a-time:
        // correct for overlapping runs, RLE semantics of DEFLATE)
        if *written + length > dst.len() {
            return Err(InflateError::DstExhausted);
        }
        let mut src = *written - dist_val;
        for _ in 0..length {
            dst[*written] = dst[src];
            *written += 1;
            src += 1;
        }
    }
}

fn dynamic_block(
    br: &mut BitReader,
    dst: &mut [u8],
    written: &mut usize,
) -> Result<(), InflateError> {
    let hlit = br.bits(5)? as usize + 257; // 257..=288
    let hdist = br.bits(5)? as usize + 1; // 1..=32
    let hclen = br.bits(4)? as usize + 4; // 4..=19

    // code-length table
    let mut cl_lengths = [0u8; 19];
    for i in 0..hclen {
        cl_lengths[CLORDER[i]] = br.bits(3)? as u8;
    }
    let cl_table = Huffman::build(&cl_lengths)?;

    // lit/dist code lengths
    let mut lengths = [0u8; 288 + 32];
    let mut i = 0;
    while i < hlit + hdist {
        let sym = cl_table.decode(br)?;
        match sym {
            0..=15 => {
                lengths[i] = sym as u8;
                i += 1;
            }
            16 => {
                // repeat previous 3..6 times (2 extra bits)
                if i == 0 {
                    return Err(InflateError::InvalidCodeLengthCodes);
                }
                let prev = lengths[i - 1];
                let rep = 3 + br.bits(2)? as usize;
                if i + rep > hlit + hdist {
                    return Err(InflateError::InvalidCodeLengthCodes);
                }
                for _ in 0..rep {
                    lengths[i] = prev;
                    i += 1;
                }
            }
            17 => {
                // zero lengths 3..10 (3 extra bits)
                let rep = 3 + br.bits(3)? as usize;
                if i + rep > hlit + hdist {
                    return Err(InflateError::InvalidCodeLengthCodes);
                }
                for _ in 0..rep {
                    lengths[i] = 0;
                    i += 1;
                }
            }
            18 => {
                // zero lengths 11..138 (7 extra bits)
                let rep = 11 + br.bits(7)? as usize;
                if i + rep > hlit + hdist {
                    return Err(InflateError::InvalidCodeLengthCodes);
                }
                for _ in 0..rep {
                    lengths[i] = 0;
                    i += 1;
                }
            }
            _ => return Err(InflateError::InvalidCodeLengthCodes),
        }
    }

    let lit = Huffman::build(&lengths[..hlit])?;
    let dist = Huffman::build(&lengths[hlit..hlit + hdist])?;
    huffman_block(br, &lit, &dist, dst, written)
}

// ---------------------------------------------------------------------------
// top level
// ---------------------------------------------------------------------------

/// Decompress a raw DEFLATE stream (RFC 1951) from `src` into `dst`.
/// Returns the number of bytes written. Errors mirror the baseline's
/// fatal classes (see `InflateError`).
pub fn inflate_to(src: &[u8], dst: &mut [u8]) -> Result<usize, InflateError> {
    let mut br = BitReader::new(src);
    let mut written = 0usize;
    loop {
        let bfinal = br.bits(1)?;
        let btype = br.bits(2)?;
        match btype {
            0 => stored_block(&mut br, dst, &mut written)?,
            1 => {
                let lit_lens = fixed_lit_lengths();
                let dist_lens = fixed_dist_lengths();
                let lit = Huffman::build(&lit_lens)?;
                let dist = Huffman::build(&dist_lens)?;
                huffman_block(&mut br, &lit, &dist, dst, &mut written)?;
            }
            2 => dynamic_block(&mut br, dst, &mut written)?,
            _ => return Err(InflateError::InvalidBlockType),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(written)
}