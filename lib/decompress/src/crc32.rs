// SPDX-License-Identifier: GPL-2.0-only
// CRC-32 (IEEE 802.3, reflected, poly 0xEDB88320) — the gzip trailer's
// checksum field (RFC 1952 §2.3.1). Provided as a utility: the baseline
// boot decompressor never verifies it (raw DEFLATE inflate), and
// gunzip_to mirrors that (no enforcement). Used by the test suite to
// validate decompressed output against the trailer checksum.

/// Reflected CRC-32 table, computed at compile time.
const fn make_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB88320 } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = make_table();

/// CRC-32 of `data` (initial 0xFFFFFFFF, final XOR 0xFFFFFFFF — the
/// standard gzip/zlib checksum).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = CRC_TABLE[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}