// SPDX-License-Identifier: GPL-2.0-only
//! Upstream-pinned semantics cells for the generic bitops mirror.
//!
//! Every cell names the frozen upstream behaviour it pins (file:line in
//! the pinned reference tree). These complement — never replace — the
//! whole-subsystem differential (`tools/oracle/irq-matrix`), which
//! compares the CONSUMERS of these helpers against the compiled C.
//!
//! Upstream buffer contract observed by all `nbits`-taking ops (and by
//! the searches): every bitmap argument covers `BITS_TO_LONGS(nbits)`
//! words; the ops then read/write only those words, masking (or not)
//! the bits INSIDE the final word exactly as the frozen code does.

use bitmap::{
    bitmap_andnot, bitmap_find_next_zero_area, bitmap_or, bitmap_set, bits_to_longs, clear_bit,
    find_first_bit, find_next_bit, find_next_zero_bit, set_bit, test_and_clear_bit,
    test_and_set_bit, test_bit, Cpumask, BITS_PER_LONG,
};

#[test]
fn bits_to_longs_matches_bitops_h() {
    // include/linux/bitops.h:11 — (nr + BITS_PER_LONG - 1) / BITS_PER_LONG
    assert_eq!(bits_to_longs(0), 0);
    assert_eq!(bits_to_longs(1), 1);
    assert_eq!(bits_to_longs(BITS_PER_LONG), 1);
    assert_eq!(bits_to_longs(BITS_PER_LONG + 1), 2);
    assert_eq!(bits_to_longs(235), 4); // the x86 matrix's BITS_TO_LONGS(0xeb)
    assert_eq!(bits_to_longs(256), 4);
}

#[test]
fn single_bit_ops_match_generic_non_atomic() {
    // include/asm-generic/bitops/generic-non-atomic.h — word/bit split
    // at BITS_PER_LONG, no nbits bound; test_and_* return the PREVIOUS
    // value.
    let mut m = [0usize; 2];
    set_bit(64, &mut m);
    assert_eq!(m[1], 1);
    assert!(test_bit(64, &m));
    assert!(!test_bit(0, &m));
    assert!(test_and_set_bit(64, &mut m), "already set -> previous true");
    assert!(test_and_clear_bit(64, &mut m), "previous true");
    assert!(!test_bit(64, &m));
    assert!(
        !test_and_set_bit(0, &mut m),
        "unset -> previous false, then set"
    );
    clear_bit(0, &mut m);
    assert_eq!(m, [0, 0]);
}

#[test]
fn bitmap_or_is_whole_words_unmasked() {
    // lib/bitmap.c:246 — `for (k = 0; k < BITS_TO_LONGS(bits); k++)
    // dst[k] = src1[k] | src2[k];`: the tail word is NOT masked, so
    // bits above nbits INSIDE the covered words carry the OR (the
    // oracle shim mirrors this exactly; matrix_alloc_area relies on
    // it). Words beyond BITS_TO_LONGS(nbits) are untouched.
    let mut dst = [0usize; 2];
    bitmap_or(&mut dst, &[0x1], &[usize::MAX], 1);
    assert_eq!(dst[0], usize::MAX, "bits far above nbits survive the OR");
    assert_eq!(dst[1], 0, "word 1 is beyond BITS_TO_LONGS(1) — untouched");
}

#[test]
fn bitmap_andnot_masks_only_the_partial_last_word() {
    // lib/bitmap.c:268 — whole words for k < nbits / BITS_PER_LONG,
    // then `if (nbits % BITS_PER_LONG) dst[k] = src1[k] & ~src2[k] &
    // BITMAP_LAST_WORD_MASK(nbits)`; include/linux/bitmap.h:51 fixes
    // the direction as dst = src1 & ~src2.
    let mut dst = [usize::MAX; 3];
    let nonempty = bitmap_andnot(&mut dst, &[usize::MAX; 3], &[0x0F, 0, 0x0F], 130);
    assert!(nonempty, "non-empty result reported");
    assert_eq!(dst[0], usize::MAX & !0x0F);
    assert_eq!(dst[1], usize::MAX, "full word: unmasked");
    // nbits = 130 -> word 2 keeps only the low 2 bits (BITMAP_LAST_WORD_MASK).
    assert_eq!(dst[2], !0x0F & 0x3);

    let mut dst = [usize::MAX; 3];
    let empty = bitmap_andnot(
        &mut dst,
        &[0x0F, 0, 1 << 12],
        &[usize::MAX, usize::MAX, 0],
        130,
    );
    assert!(!empty, "empty result reported");
    assert_eq!(
        dst[2], 0,
        "bit 140 (word 2 bit 12) is above nbits — tail masked"
    );
    assert_eq!(dst, [0, 0, 0]);
}

#[test]
fn bitmap_set_sets_exactly_the_range() {
    // lib/bitmap.c:373 — [start, start+len) with no effect outside.
    let mut m = [0xF000_0000_0000_0000usize, 0];
    bitmap_set(&mut m, 60, 8); // spans the word boundary: 60..=67
    assert_eq!(m[0], 0xF000_0000_0000_0000, "bits 60-63 were already set");
    assert_eq!(m[1], 0xF, "bits 64-67 set in word 1");
    bitmap_set(&mut m, 0, 0); // len 0 is a no-op
    assert_eq!(m, [0xF000_0000_0000_0000, 0xF]);
    bitmap_set(&mut m, 8, 3);
    assert_eq!(m[0], 0xF000_0000_0000_0700);
}

#[test]
fn find_next_bit_never_double_counts_the_word_offset() {
    // include/linux/find.h:58 — lowest set bit >= offset, bounded by
    // size. Regression cell for the offset computation: the candidate
    // must be WORD_BASE + position-in-word, not offset + position.
    let mut m = [0usize; 4]; // BITS_TO_LONGS(256)
    set_bit(40, &mut m);
    assert_eq!(find_next_bit(&m, 256, 0), 40);
    assert_eq!(find_next_bit(&m, 256, 32), 40, "mid-word offset");
    assert_eq!(find_next_bit(&m, 256, 40), 40, "offset on the bit");
    assert_eq!(find_next_bit(&m, 256, 41), 256, "none above");
    assert_eq!(find_next_bit(&m, 41, 32), 40);
    assert_eq!(find_next_bit(&m, 35, 32), 35, "bit 40 lies above nbits=35");
    assert_eq!(find_next_bit(&[0usize; 4], 256, 40), 256, "empty map");
    set_bit(140, &mut m);
    assert_eq!(find_next_bit(&m, 256, 100), 140, "cross-word search");
}

#[test]
fn find_next_bit_bound_excludes_tail_garbage() {
    // Upstream bounds by `size`: bits ABOVE nbits inside the last word
    // are never returned (scratch tail garbage must not leak out as an
    // index — the trap the oracle shim documents).
    let m = [0x8usize]; // only bit 3 set
    assert_eq!(find_first_bit(&m, 3), 3, "nbits bound reached");
    assert_eq!(find_first_bit(&m, 4), 3);
    assert_eq!(find_next_bit(&m, 3, 0), 3);
    let m = [1usize]; // a set bit far below nbits is returned normally
    assert_eq!(find_next_bit(&m, 3, 0), 0);
    assert_eq!(find_first_bit(&[0usize; 2], 64), 64, "empty map");
}

#[test]
fn find_next_zero_bit_treats_bits_above_nbits_as_set() {
    // include/linux/find.h:177 — upstream fills the tail with ones, so
    // a zero above nbits is never returned.
    let m = [usize::MAX, usize::MAX];
    assert_eq!(find_next_zero_bit(&m, 128, 0), 128);
    assert_eq!(
        find_next_zero_bit(&m, 127, 0),
        127,
        "nbits=127: no zero below the bound"
    );
    let m = [usize::MAX, 0];
    assert_eq!(find_next_zero_bit(&m, 128, 0), 64, "spans into word 1");
    assert_eq!(find_next_zero_bit(&m, 64, 0), 64, "all ones within nbits");
    let m = [0b1000usize]; // zeros at 0..2; bit 3 set but above nbits=3
    assert_eq!(find_next_zero_bit(&m, 3, 0), 0);
    let m = [0b0111usize];
    assert_eq!(
        find_next_zero_bit(&m, 3, 0),
        3,
        "only zero candidate is bit 3 == nbits"
    );
    assert_eq!(find_next_zero_bit(&m, 4, 0), 3);
}

#[test]
fn bitmap_find_next_zero_area_matches_bitmap_c_431() {
    // lib/bitmap.c:431 (align_offset 0 form): lowest index >= start
    // whose [index, index+nr) window is entirely clear, index+nr <=
    // size, else >= size.
    let mut m = [0usize; 2];
    set_bit(2, &mut m);
    // first zero is 0; window [0,4) contains the set bit 2 -> conflict
    // jump to 3; window [3,7) clear -> 3 (upstream's find_last_bit jump
    // lands equivalently: last set bit of [0,4) is 2, +1 = 3).
    assert_eq!(bitmap_find_next_zero_area(&m, 64, 0, 4, 0), 3);
    assert_eq!(bitmap_find_next_zero_area(&m, 64, 3, 1, 0), 3);
    // no room before size
    assert!(bitmap_find_next_zero_area(&m, 6, 0, 4, 0) >= 6);
    // aligned form: zeros at 3 and 4, align_mask=1 (even start) -> the
    // first zero 3 is rounded up to 4 (align_offset is 0 upstream here).
    let m = [!((1usize << 3) | (1 << 4))];
    assert_eq!(bitmap_find_next_zero_area(&m, 64, 0, 1, 1), 4);
    // the same map unaligned takes 3
    assert_eq!(bitmap_find_next_zero_area(&m, 64, 0, 1, 0), 3);
    // all clear
    assert_eq!(bitmap_find_next_zero_area(&[0usize; 2], 128, 32, 3, 0), 32);
}

#[test]
fn cpumask_iteration_is_bounded_by_ncpus() {
    // include/linux/cpumask.h:380 — for_each_cpu = for_each_set_bit
    // bounded by nr_cpumask_bits; cpumask_empty (cpumask.h:847) likewise.
    let mut m = Cpumask::<2>::new(); // NR_CPUS 128 here; cpu 70 needs word 1
    m.set_cpu(0, true);
    m.set_cpu(2, true);
    m.set_cpu(70, true);
    assert_eq!(m.for_each_cpu(4).collect::<Vec<_>>(), vec![0, 2]);
    assert_eq!(m.for_each_cpu(128).collect::<Vec<_>>(), vec![0, 2, 70]);
    assert!(!m.is_empty(4));
    assert!(Cpumask::<2>::new().is_empty(4));

    let mut m = Cpumask::<2>::new();
    m.set_cpu(3, true);
    assert_eq!(m.next_cpu(0, 4), Some(3));
    assert_eq!(m.next_cpu(2, 4), Some(3));
    assert_eq!(m.next_cpu(3, 4), None, "strictly above prev");
    assert_eq!(m.next_cpu(3, 3), None, "prev at the bound");
    assert!(!m.test_cpu(2));
    assert!(m.test_cpu(3));
    m.set_cpu(3, false);
    assert!(m.is_empty(4));
}

#[test]
fn bitmap_last_word_mask_semantics_are_pinned_through_andnot() {
    // include/linux/bitmap.h:237 — BITMAP_LAST_WORD_MASK(nbits) for the
    // residues 1 and 63 (partial words), reached through the only
    // exported user (bitmap_andnot).
    let mut dst = [usize::MAX; 2];
    bitmap_andnot(&mut dst, &[usize::MAX; 2], &[0; 2], 65);
    assert_eq!(dst[1], 1, "residue 1 -> only bit 64 survives");
    let mut dst = [usize::MAX; 2];
    bitmap_andnot(&mut dst, &[usize::MAX; 2], &[0; 2], 127);
    assert_eq!(dst[1], usize::MAX >> 1, "residue 63 -> low 63 bits survive");
}
