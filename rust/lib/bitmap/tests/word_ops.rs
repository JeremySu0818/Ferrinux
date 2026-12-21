// SPDX-License-Identifier: GPL-2.0-only
//! Word-op, arr32, and `bitmap_parselist` cells
//! (lib/bitmap.c, lib/bitmap-str.c).

use bitmap::*;

#[test]
fn and_xor_and_weight() {
    let mut a = [0usize; 2];
    let mut b = [0usize; 2];
    bitmap_set(&mut a, 0, 70);
    bitmap_set(&mut b, 32, 40);
    let mut dst = [usize::MAX; 2];
    assert!(bitmap_and(&mut dst, &a, &b, 70));
    assert_eq!(bitmap_weight(&dst, 70), 38);
    // Tail bits above nbits are masked in `and`.
    assert_eq!(dst[1] & !0x3f, 0);
    let mut x = [0usize; 2];
    bitmap_xor(&mut x, &a, &b, 70);
    assert_eq!(bitmap_weight(&x, 70), 70 - 38);
    // Empty `and` returns false.
    let mut c = [0usize; 1];
    assert!(!bitmap_and(&mut c, &a, &b, 32));
}

#[test]
fn zero_fill_clear_empty_full() {
    let mut a = [usize::MAX; 2];
    bitmap_zero(&mut a, 70);
    assert_eq!(a, [0, 0]);
    bitmap_fill(&mut a, 70);
    assert_eq!(a[0], usize::MAX);
    assert_eq!(a[1], (1usize << 6) - 1);
    assert!(bitmap_full(&a, 70));
    assert!(!bitmap_empty(&a, 70));
    bitmap_clear(&mut a, 10, 20);
    assert_eq!(bitmap_weight(&a, 70), 50);
    assert!(!test_bit(15, &a));
    assert!(test_bit(30, &a));
    bitmap_zero(&mut a, 70);
    assert!(bitmap_empty(&a, 70));
}

#[test]
fn arr32_round_trip_and_tail_mask() {
    let mut a = [0usize; 2];
    bitmap_set(&mut a, 0, 70);
    bitmap_set(&mut a, 100, 1); // tail garbage above nbits
    let mut buf = [0u32; 3];
    bitmap_to_arr32(&mut buf, &a, 70);
    assert_eq!(buf, [u32::MAX, u32::MAX, 0x3f]);
    let mut b = [usize::MAX; 2];
    bitmap_from_arr32(&mut b, &buf, 70);
    assert_eq!(b[0], usize::MAX);
    assert_eq!(b[1], 0x3f);
}

#[test]
fn parselist_ranges_and_groups() {
    let mut a = [usize::MAX; 2];
    bitmap_parselist(b"0-3,5,7-9", &mut a, 128).unwrap();
    assert_eq!(bitmap_weight(&a, 128), 8);
    assert!(test_bit(9, &a));
    assert!(!test_bit(4, &a));
    // Group form: 0,1,256,257,... (upstream doc example).
    let mut b = [0usize; 17];
    bitmap_parselist(b"0-1023:2/256", &mut b, 1024).unwrap();
    assert_eq!(bitmap_weight(&b, 1024), 8);
    assert!(test_bit(257, &b));
    assert!(!test_bit(2, &b));
    // `all` and `N`.
    let mut c = [0usize; 2];
    bitmap_parselist(b"all", &mut c, 70).unwrap();
    assert!(bitmap_full(&c, 70));
    let mut d = [0usize; 2];
    bitmap_parselist(b"68-N", &mut d, 70).unwrap();
    assert!(test_bit(68, &d));
    assert!(test_bit(69, &d));
    assert!(!test_bit(67, &d));
}

#[test]
fn parse_hex_chunks() {
    let mut a = [0usize; 2];
    bitmap_parse(b"1,2", usize::MAX, &mut a, 64).unwrap();
    assert_eq!(a, [0x1_0000_0002, 0]);
    // Short chunks are zero-padded on the left.
    let mut b = [0usize; 2];
    bitmap_parse(b"ff", usize::MAX, &mut b, 64).unwrap();
    assert_eq!(b, [0xff, 0]);
    // Whitespace and empty regions are skipped.
    let mut c = [0usize; 2];
    bitmap_parse(b" 1,, 2 \n", usize::MAX, &mut c, 64).unwrap();
    assert_eq!(c, [0x1_0000_0002, 0]);
    // Nine hex digits in one chunk: -EOVERFLOW.
    assert_eq!(bitmap_parse(b"123456789", usize::MAX, &mut c, 64), Err(-75));
    // Illegal character: -EINVAL.
    assert_eq!(bitmap_parse(b"1g", usize::MAX, &mut c, 64), Err(-22));
    // More chunks than BITS_TO_U32(nbits): -EOVERFLOW.
    assert_eq!(bitmap_parse(b"1,1,1", usize::MAX, &mut c, 64), Err(-75));
    // Bits above nbits in the last chunk: -EOVERFLOW.
    let mut d = [0usize; 2];
    assert_eq!(bitmap_parse(b"ffffffff,80000000", usize::MAX, &mut d, 40), Err(-75));
    // buflen bounds the input.
    let mut e = [0usize; 2];
    bitmap_parse(b"1,2", 1, &mut e, 64).unwrap();
    assert_eq!(e, [0x1, 0]);
}

#[test]
fn hex_and_list_formatters() {
    let mut a = [0usize; 2];
    bitmap_set(&mut a, 0, 4);
    bitmap_set(&mut a, 32, 1);
    bitmap_set(&mut a, 63, 1);
    let mut buf = [0u8; 32];
    let n = bitmap_to_hex(&mut buf, &a, 64);
    assert_eq!(&buf[..n], b"80000001,0000000f");
    // Top chunk: nr_bits % 32 bits, zero-padded
    // to DIV_ROUND_UP(8, 4) = 2 hex digits.
    let n = bitmap_to_hex(&mut buf, &a, 40);
    assert_eq!(&buf[..n], b"01,0000000f");
    // Round trip through bitmap_parse.
    let mut b = [0usize; 2];
    bitmap_parse(&buf[..n], n, &mut b, 40).unwrap();
    assert_eq!(b[0] & ((1usize << 40) - 1), a[0] & ((1usize << 40) - 1));
    // List form: ranges and singletons.
    let n = bitmap_to_list(&mut buf, &a, 64);
    assert_eq!(&buf[..n], b"0-3,32,63");
    // Truncation at the buffer end.
    let mut tiny = [0u8; 3];
    let n = bitmap_to_list(&mut tiny, &a, 64);
    assert_eq!(n, 3);
    assert_eq!(&tiny, b"0-3");
}

#[test]
fn shift_left_right() {
    let mut src = [0usize; 2];
    bitmap_set(&mut src, 0, 1);
    bitmap_set(&mut src, 63, 1);
    bitmap_set(&mut src, 64, 1);
    // Shift right by 1: 0->gone, 63->62, 64->63.
    let mut dst = [usize::MAX; 2];
    bitmap_shift_right(&mut dst, &src, 1, 128);
    assert_eq!(dst, [3usize << 62, 0]);
    // Shift left by 1: 0->1, 63->64, 64->65.
    bitmap_shift_left(&mut dst, &src, 1, 128);
    assert_eq!(dst, [1 << 1, (1 << 0) | (1 << 1)]);
    // Whole-word shift: 0->64, 63->127, 64->lost.
    bitmap_shift_left(&mut dst, &src, 64, 128);
    assert_eq!(dst, [0, (1usize << 63) | 1]);
    bitmap_shift_right(&mut dst, &[0, 1], 64, 128);
    assert_eq!(dst, [1, 0]);
    // Sub-word shift past the top is lost.
    bitmap_shift_left(&mut dst, &src, 100, 128);
    assert_eq!(bitmap_weight(&dst, 128), 1);
    assert!(test_bit(100, &dst));
    // Shift beyond the bitmap zeroes it.
    bitmap_shift_right(&mut dst, &src, 200, 128);
    assert_eq!(dst, [0, 0]);
}

#[test]
fn replace_intersects_subset() {
    let mut old = [0usize; 2];
    let mut new = [0usize; 2];
    let mut mask = [0usize; 2];
    bitmap_set(&mut old, 0, 64);
    bitmap_set(&mut new, 32, 64);
    bitmap_set(&mut mask, 32, 32);
    let mut dst = [0usize; 2];
    bitmap_replace(&mut dst, &old, &new, &mask, 128);
    // Bits 0-31 from old, 32-63 from new, 64-127
    // from old (mask clear there).
    assert_eq!(bitmap_weight(&dst, 128), 64);
    assert!(test_bit(0, &dst));
    assert!(test_bit(63, &dst));
    assert!(!test_bit(64, &dst));
    assert!(bitmap_intersects(&old, &new, 128));
    assert!(!bitmap_intersects(&old, &[0, 1], 64));
    assert!(bitmap_subset(&old, &old, 128));
    assert!(!bitmap_subset(&new, &old, 128));
    // Partial-word tail: bit 70 set only in `a`.
    let mut a = [0usize; 2];
    let b = [0usize; 2];
    bitmap_set(&mut a, 70, 1);
    assert!(!bitmap_subset(&a, &b, 71));
    assert!(!bitmap_intersects(&a, &b, 71));
    // ...but above nbits it is masked out.
    assert!(bitmap_subset(&a, &b, 70));
    assert!(!bitmap_intersects(&a, &b, 70));
}

#[test]
fn parselist_errors() {
    let mut a = [0usize; 2];
    assert_eq!(bitmap_parselist(b"3-2", &mut a, 128), Err(-22));
    assert_eq!(bitmap_parselist(b"128", &mut a, 128), Err(-34));
    assert_eq!(bitmap_parselist(b"0-", &mut a, 128), Err(-22));
    assert_eq!(bitmap_parselist(b"0:3/2", &mut a, 128), Err(-22));
    assert_eq!(bitmap_parselist(b"x", &mut a, 128), Err(-22));
    assert_eq!(bitmap_parselist(b"99999999999999999999", &mut a, 128), Err(-75));
    // Empty input zeroes the bitmap and succeeds.
    assert!(bitmap_parselist(b"", &mut a, 128).is_ok());
    assert!(bitmap_empty(&a, 128));
}
