// SPDX-License-Identifier: GPL-2.0-only
//! Ferrinux in-tree Rust bitmap + cpumask bitops.
//!
//! Counterpart of the generic bitops layer the kernel code consumes:
//! `include/linux/bitmap.h` / `lib/bitmap.c` (the word-at-a-time
//! bitmap ops), `include/linux/find.h` / `lib/find_bit.c` (the search
//! ops) and the `include/linux/cpumask.h` iteration built on top of
//! them. Only the operations the in-tree Rust ports actually call are
//! implemented here (AGENTS.md: no placeholder API); the inventory
//! below records exactly which upstream entry points each item
//! mirrors, including the exact tail-word behaviour, because the
//! differential oracles depend on it.
//!
//! # Word type and indexing
//!
//! Upstream bitmaps are `unsigned long []` (`BITS_PER_LONG` bits per
//! word). The Rust mirror uses `usize` words, which is `unsigned long`
//! on every supported architecture (ILP64 everywhere the kernel
//! runs). Bit indices are `usize` (upstream mixes `unsigned int` and
//! `unsigned long` indices; the values are always below `matrix_bits`
//! / `nr_cpumask_bits`, so the widening is value-preserving).
//!
//! # The `nbits` parameter
//!
//! Every upstream op takes the logical bit count and derives
//! `BITS_TO_LONGS(nbits)` words (include/linux/bitops.h:11). This
//! mirror keeps the same parameter and the same word count, and — like
//! upstream — never masks bits above `nbits` except where the upstream
//! code itself masks (`__bitmap_andnot`'s partial last word,
//! include/linux/bitmap.h:237 `BITMAP_LAST_WORD_MASK`, and the bounded
//! searches). Garbage above `nbits` is therefore reproduced exactly as
//! upstream produces it, not cleaned up.
//!
//! # cpumask
//!
//! [`Cpumask`] mirrors `struct cpumask` (a `BITS_TO_LONGS(NR_CPUS)`
//! word array). Upstream bounds its iteration by the global
//! `nr_cpumask_bits` (`small_cpumask_bits`, which is `nr_cpumask_bits`
//! when `CONFIG_CPUMASK_OFFSTACK` is off — include/linux/cpumask.h:380
//! `for_each_cpu` = `for_each_set_bit(.., small_cpumask_bits)`); this
//! mirror threads that bound explicitly as the `ncpus` argument
//! (recorded representation deviation: no globals; the payload passes
//! the real `nr_cpu_ids`/`nr_cpumask_bits`, which are equal on this
//! baseline — arch/x86 setup pins `nr_cpumask_bits = nr_cpu_ids`).
#![no_std]
#![forbid(unsafe_code)]

/// `BITS_PER_LONG` (include/asm-generic/bitsperlong.h).
pub const BITS_PER_LONG: usize = usize::BITS as usize;

/// `BITS_TO_LONGS(nr)` (include/linux/bitops.h:11).
#[inline(always)]
pub const fn bits_to_longs(nr: usize) -> usize {
    usize::div_ceil(nr, BITS_PER_LONG)
}

/// `BITMAP_LAST_WORD_MASK(nbits)` (include/linux/bitmap.h:237) — the
/// mask of the valid bits in the partial last word: `~0UL >>
/// (-(nbits) & (BITS_PER_LONG - 1))`, i.e. the low `nbits %
/// BITS_PER_LONG` bits (the upstream `-` is the ARITHMETIC negation —
/// two's complement, NOT the bitwise `!`, which is off by one: `!x ==
/// -x - 1`; only meaningful for a partial word, which every caller
/// guards with `nbits % BITS_PER_LONG`).
#[inline(always)]
const fn bitmap_last_word_mask(nbits: usize) -> usize {
    let shift = 0usize.wrapping_sub(nbits) & (BITS_PER_LONG - 1);
    usize::MAX >> shift
}

/// `test_bit()` (include/asm-generic/bitops/generic-non-atomic.h) —
/// read a bit. Upstream does not bound-check against `nbits` and
/// neither does this mirror; the caller's word slice is the bound.
#[inline(always)]
pub fn test_bit(bit: usize, addr: &[usize]) -> bool {
    (addr[bit / BITS_PER_LONG] >> (bit % BITS_PER_LONG)) & 1 != 0
}

/// `__set_bit()`/`set_bit()` (same header) — set a bit.
#[inline(always)]
pub fn set_bit(bit: usize, addr: &mut [usize]) {
    addr[bit / BITS_PER_LONG] |= 1usize << (bit % BITS_PER_LONG);
}

/// `__clear_bit()`/`clear_bit()` — clear a bit.
#[inline(always)]
pub fn clear_bit(bit: usize, addr: &mut [usize]) {
    addr[bit / BITS_PER_LONG] &= !(1usize << (bit % BITS_PER_LONG));
}

/// `test_and_set_bit()` (include/asm-generic/bitops/non-atomic.h, the
/// non-instrumented semantics the bitmap allocators use) — returns the
/// PREVIOUS value of the bit.
#[inline(always)]
pub fn test_and_set_bit(bit: usize, addr: &mut [usize]) -> bool {
    let w = &mut addr[bit / BITS_PER_LONG];
    let m = 1usize << (bit % BITS_PER_LONG);
    let old = *w & m;
    *w |= m;
    old != 0
}

/// `test_and_clear_bit()` — returns the PREVIOUS value of the bit.
#[inline(always)]
pub fn test_and_clear_bit(bit: usize, addr: &mut [usize]) -> bool {
    let w = &mut addr[bit / BITS_PER_LONG];
    let m = 1usize << (bit % BITS_PER_LONG);
    let old = *w & m;
    *w &= !m;
    old != 0
}

/// `__bitmap_or()` (lib/bitmap.c:246) — `dst = src1 | src2` over
/// exactly `BITS_TO_LONGS(nbits)` WHOLE words (upstream does not mask
/// the tail word here; bits above `nbits` carry the OR result).
pub fn bitmap_or(dst: &mut [usize], src1: &[usize], src2: &[usize], nbits: usize) {
    for k in 0..bits_to_longs(nbits) {
        dst[k] = src1[k] | src2[k];
    }
}

/// `__bitmap_andnot()` (lib/bitmap.c:268) — `dst = src1 & ~src2`
/// (include/linux/bitmap.h:51). Whole words unmasked; the PARTIAL last
/// word masked with `BITMAP_LAST_WORD_MASK(nbits)` — verbatim upstream,
/// including the return value (`true` when the result is non-empty,
/// which upstream's callers may use).
pub fn bitmap_andnot(dst: &mut [usize], src1: &[usize], src2: &[usize], nbits: usize) -> bool {
    let lim = nbits / BITS_PER_LONG;
    let mut result = 0usize;
    for k in 0..lim {
        result |= {
            dst[k] = src1[k] & !src2[k];
            dst[k]
        };
    }
    if !nbits.is_multiple_of(BITS_PER_LONG) {
        result |= {
            dst[lim] = src1[lim] & !src2[lim] & bitmap_last_word_mask(nbits);
            dst[lim]
        };
    }
    result != 0
}

/// `__bitmap_and()` (lib/bitmap.c:230) — `dst = src1 & src2`, the
/// partial last word masked; returns `true` when the result is
/// non-empty.
pub fn bitmap_and(dst: &mut [usize], src1: &[usize], src2: &[usize], nbits: usize) -> bool {
    let lim = nbits / BITS_PER_LONG;
    let mut result = 0usize;
    for k in 0..lim {
        result |= {
            dst[k] = src1[k] & src2[k];
            dst[k]
        };
    }
    if !nbits.is_multiple_of(BITS_PER_LONG) {
        result |= {
            dst[lim] = src1[lim] & src2[lim] & bitmap_last_word_mask(nbits);
            dst[lim]
        };
    }
    result != 0
}

/// `__bitmap_xor()` (lib/bitmap.c:257) — `dst = src1 ^ src2` over
/// exactly `BITS_TO_LONGS(nbits)` whole words, unmasked.
pub fn bitmap_xor(dst: &mut [usize], src1: &[usize], src2: &[usize], nbits: usize) {
    for k in 0..bits_to_longs(nbits) {
        dst[k] = src1[k] ^ src2[k];
    }
}

/// `bitmap_zero()` (include/linux/bitmap.h) — clear all
/// `BITS_TO_LONGS(nbits)` words.
pub fn bitmap_zero(addr: &mut [usize], nbits: usize) {
    for w in addr.iter_mut().take(bits_to_longs(nbits)) {
        *w = 0;
    }
}

/// `bitmap_fill()` (include/linux/bitmap.h) — set every bit
/// below `nbits`, masking the partial last word.
pub fn bitmap_fill(addr: &mut [usize], nbits: usize) {
    let nr = bits_to_longs(nbits);
    for w in addr.iter_mut().take(nr) {
        *w = usize::MAX;
    }
    if !nbits.is_multiple_of(BITS_PER_LONG) {
        addr[nr - 1] = bitmap_last_word_mask(nbits);
    }
}

/// `__bitmap_clear()` (lib/bitmap.c:394) — clear the range
/// `[start, start + len)`.
pub fn bitmap_clear(addr: &mut [usize], start: usize, len: usize) {
    for bit in start..start + len {
        clear_bit(bit, addr);
    }
}

/// `bitmap_weight()` (include/linux/bitmap.h) — popcount of
/// the bits below `nbits` (partial last word masked).
pub fn bitmap_weight(addr: &[usize], nbits: usize) -> usize {
    let nr = bits_to_longs(nbits);
    let mut w: usize = addr[..nr.saturating_sub(1)]
        .iter()
        .map(|word| word.count_ones() as usize)
        .sum();
    if nr > 0 {
        let last = if nbits.is_multiple_of(BITS_PER_LONG) {
            addr[nr - 1]
        } else {
            addr[nr - 1] & bitmap_last_word_mask(nbits)
        };
        w += last.count_ones() as usize;
    }
    w
}

/// `bitmap_empty()` (include/linux/bitmap.h) — no bit below
/// `nbits` set.
pub fn bitmap_empty(addr: &[usize], nbits: usize) -> bool {
    bitmap_weight(addr, nbits) == 0
}

/// `bitmap_full()` (include/linux/bitmap.h) — every bit below
/// `nbits` set.
pub fn bitmap_full(addr: &[usize], nbits: usize) -> bool {
    bitmap_weight(addr, nbits) == nbits
}

/// `bitmap_from_arr32()` (lib/bitmap.c:811, `BITS_PER_LONG ==
/// 64`): unpack a `u32` array into the bitmap, clearing tail
/// bits beyond `nbits` in the last word.
pub fn bitmap_from_arr32(addr: &mut [usize], buf: &[u32], nbits: usize) {
    let halfwords = nbits.div_ceil(32);
    let mut i = 0usize;
    while i < halfwords {
        addr[i / 2] = buf[i] as usize;
        i += 1;
        if i < halfwords {
            addr[i / 2] |= (buf[i] as usize) << 32;
            i += 1;
        }
    }
    if !nbits.is_multiple_of(BITS_PER_LONG) {
        addr[(halfwords - 1) / 2] &= bitmap_last_word_mask(nbits);
    }
}

/// `bitmap_to_arr32()` (lib/bitmap.c:837, `BITS_PER_LONG ==
/// 64`): pack the bitmap into a `u32` array, clearing tail
/// bits beyond `nbits` in the last element.
pub fn bitmap_to_arr32(buf: &mut [u32], addr: &[usize], nbits: usize) {
    let halfwords = nbits.div_ceil(32);
    let mut i = 0usize;
    while i < halfwords {
        buf[i] = (addr[i / 2] & u32::MAX as usize) as u32;
        i += 1;
        if i < halfwords {
            buf[i] = (addr[i / 2] >> 32) as u32;
            i += 1;
        }
    }
    if !nbits.is_multiple_of(BITS_PER_LONG) {
        // `UINT_MAX >> ((-nbits) & 31)`: the low
        // `nbits % 32` bits of the last element.
        buf[halfwords - 1] &= u32::MAX >> (32 - (nbits & 31));
    }
}

/// `bitmap_set()` (`include/asm-generic/bitops/non-atomic.h` dispatching
/// to `__bitmap_set()`, lib/bitmap.c:373) — set the range
/// `[start, start + len)`. Upstream's word-splitting fast paths are a
/// pure optimisation of this bit-exact range set.
pub fn bitmap_set(addr: &mut [usize], start: usize, len: usize) {
    for bit in start..start + len {
        set_bit(bit, addr);
    }
}

/// `find_next_bit()` (include/linux/find.h:58) — the lowest bit `>=
/// offset` that is set and `< nbits`, or `nbits` when there is none.
/// Bits ABOVE `nbits` in the last word are never returned (upstream's
/// `size` bound; scratch tail-garbage must not leak out as an index).
pub fn find_next_bit(addr: &[usize], nbits: usize, offset: usize) -> usize {
    let mut bit = offset;
    while bit < nbits {
        let w = addr[bit / BITS_PER_LONG];
        let idx = bit % BITS_PER_LONG;
        // Skip the rest of this word at once when it holds no candidate
        // bit at or above `idx` (upstream does the same word-wise).
        let mask = usize::MAX << idx;
        if w & mask != 0 {
            // `trailing_zeros` of the masked word is the ABSOLUTE in-word
            // position of the candidate (>= idx), so the candidate is
            // `word_base + pos`, not `bit + pos` (which would add the
            // entry offset `idx` a second time).
            let cand = (bit - idx) + (w & mask).trailing_zeros() as usize;
            return if cand < nbits { cand } else { nbits };
        }
        bit += BITS_PER_LONG - idx;
    }
    nbits
}

/// `find_first_bit()` (`#define find_first_bit(addr, size)
/// find_next_bit((addr), (size), 0)` — include/linux/find.h) — the
/// lowest set bit below `nbits`, or `nbits`.
#[inline(always)]
pub fn find_first_bit(addr: &[usize], nbits: usize) -> usize {
    find_next_bit(addr, nbits, 0)
}

/// `find_next_zero_bit()` (include/linux/find.h:177) — the lowest bit
/// `>= offset` that is clear and `< nbits`, or `nbits`. Upstream treats
/// the bits above `nbits` in the last word as if they were set, so they
/// are never returned; this mirror bounds the candidate the same way.
pub fn find_next_zero_bit(addr: &[usize], nbits: usize, offset: usize) -> usize {
    let mut bit = offset;
    while bit < nbits {
        let w = addr[bit / BITS_PER_LONG];
        let idx = bit % BITS_PER_LONG;
        let mask = usize::MAX << idx;
        if !w & mask != 0 {
            // Absolute in-word position, as in [`find_next_bit`].
            let cand = (bit - idx) + (!w & mask).trailing_zeros() as usize;
            return if cand < nbits { cand } else { nbits };
        }
        bit += BITS_PER_LONG - idx;
    }
    nbits
}

/// `bitmap_find_next_zero_area()` (include/linux/bitmap.h:217 →
/// `bitmap_find_next_zero_area_off()`, lib/bitmap.c:431, with
/// `align_offset = 0`) — the lowest `index >= start` such that
/// `index + nr <= size` and `[index, index + nr)` is entirely clear,
/// aligned so that `(index + align_offset) % (align_mask + 1) == 0`;
/// returns a value `>= size` when there is no such area.
///
/// Upstream scans with `for_each_clear_bit_from()` and, on a conflict,
/// jumps to the LAST set bit of the candidate window
/// (`find_last_bit`). This mirror jumps to the FIRST conflicting bit,
/// which yields the same minimum: any window start `s` with
/// `candidate < s <= conflict` still contains the conflicting bit (as
/// `conflict - s <= nr - 1`), so those starts cannot be the answer.
/// The equivalence is pinned by the irq_matrix differential oracle
/// (tools/oracle/irq-matrix) over the whole-window exhaustion case.
pub fn bitmap_find_next_zero_area(
    map: &[usize],
    size: usize,
    start: usize,
    nr: usize,
    align_mask: usize,
) -> usize {
    let mut pos = start;
    loop {
        // for_each_clear_bit_from(pos, map, size)
        pos = find_next_zero_bit(map, size, pos);
        if pos >= size {
            return size;
        }
        // __ALIGN_MASK(pos + align_offset, align_mask) - align_offset
        // (align_offset is 0 for this entry point)
        let cand = if align_mask == 0 {
            pos
        } else {
            (pos + align_mask) & !align_mask
        };
        if cand + nr > size {
            return size;
        }
        let conflict = find_next_bit(map, cand + nr, cand);
        if conflict >= cand + nr {
            return cand;
        }
        pos = conflict;
    }
}

/// `struct cpumask` (include/linux/cpumask.h) — a
/// `BITS_TO_LONGS(NR_CPUS)` word array. The payload's `NR_CPUS` comes
/// from Kconfig (64 on this x86_64 baseline); the type parameter keeps
/// the array inline and the bound explicit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cpumask<const WORDS: usize> {
    /// `bits[]` — upstream stores `unsigned long bits[BITS_TO_LONGS(NR_CPUS)]`.
    pub bits: [usize; WORDS],
}

impl<const WORDS: usize> Default for Cpumask<WORDS> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const WORDS: usize> Cpumask<WORDS> {
    /// `cpumask_clear()` — the all-zero mask.
    pub const fn new() -> Self {
        Cpumask {
            bits: [0usize; WORDS],
        }
    }

    /// `cpumask_set_cpu()` / `cpumask_clear_cpu()`.
    pub fn set_cpu(&mut self, cpu: usize, on: bool) {
        let w = &mut self.bits[cpu / BITS_PER_LONG];
        let m = 1usize << (cpu % BITS_PER_LONG);
        if on {
            *w |= m;
        } else {
            *w &= !m;
        }
    }

    /// `cpumask_test_cpu()`.
    pub fn test_cpu(&self, cpu: usize) -> bool {
        (self.bits[cpu / BITS_PER_LONG] >> (cpu % BITS_PER_LONG)) & 1 != 0
    }

    /// `cpumask_empty()` (include/linux/cpumask.h:847) — empty over the
    /// `ncpus` bound (bits above `nr_cpumask_bits` are ignored, exactly
    /// as upstream's `for_each_cpu`/`cpumask_weight` bound by
    /// `small_cpumask_bits`).
    pub fn is_empty(&self, ncpus: usize) -> bool {
        find_first_bit(&self.bits, ncpus) >= ncpus
    }

    /// `cpumask_next(prev, mask)` (include/linux/cpumask.h) — the next
    /// set cpu STRICTLY ABOVE `prev`, bounded by `ncpus`. `Option`
    /// instead of upstream's "`>= nr_cpu_ids` means done" sentinel
    /// (recorded representation deviation: no unsigned sentinel to
    /// mis-handle). Upstream seeds its iteration with `prev = -1`; this
    /// mirror's [`Self::for_each_cpu`] does that with an internal
    /// candidate cursor.
    pub fn next_cpu(&self, prev: usize, ncpus: usize) -> Option<usize> {
        if prev + 1 >= ncpus {
            return None;
        }
        let n = find_next_bit(&self.bits, ncpus, prev + 1);
        if n >= ncpus {
            None
        } else {
            Some(n)
        }
    }

    /// `for_each_cpu(cpu, mask)` (include/linux/cpumask.h:380) — the
    /// ascending cpu ids of this mask, bounded by `ncpus`. Upstream's
    /// `break`/`continue` in the loop body map onto `Iterator` control
    /// flow one-to-one.
    pub fn for_each_cpu(&self, ncpus: usize) -> ForEachCpu<'_, WORDS> {
        ForEachCpu {
            mask: self,
            ncpus,
            cursor: 0,
        }
    }
}

/// The `for_each_cpu(cpu, mask)` iteration (include/linux/cpumask.h:380).
pub struct ForEachCpu<'a, const WORDS: usize> {
    mask: &'a Cpumask<WORDS>,
    ncpus: usize,
    cursor: usize,
}

impl<const WORDS: usize> Iterator for ForEachCpu<'_, WORDS> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        if self.cursor >= self.ncpus {
            return None;
        }
        let n = find_next_bit(&self.mask.bits, self.ncpus, self.cursor);
        if n >= self.ncpus {
            self.cursor = usize::MAX;
            return None;
        }
        self.cursor = n + 1;
        Some(n)
    }
}

/// `bitmap_parselist()` (lib/bitmap-str.c:351): comma-
/// separated decimal ranges (`start` or `start-end`),
/// optionally `range:off/group` (set `off` bits of each
/// `group`), `all`, and `N` for `nbits - 1`. The bitmap
/// is zeroed first. Errors: `-22` (-EINVAL) for bad
/// format, `-34` (-ERANGE) for a bit at or beyond
/// `nbits`, `-75` (-EOVERFLOW) for a number too large
/// for `usize`.
pub fn bitmap_parselist(buf: &[u8], dst: &mut [usize], nbits: usize) -> Result<(), i32> {
    bitmap_zero(dst, nbits);
    let mut pos = 0usize;
    let end_of_region = |c: u8| c.is_ascii_whitespace() || c == b',' || c == 0 || c == b'\n';
    let getnum = |pos: &mut usize, lastbit: usize| -> Result<usize, i32> {
        if buf.get(*pos) == Some(&b'N') {
            *pos += 1;
            return Ok(lastbit);
        }
        let start = *pos;
        let mut n: u64 = 0;
        while let Some(&c) = buf.get(*pos) {
            if !c.is_ascii_digit() {
                break;
            }
            n = n
                .checked_mul(10)
                .and_then(|v| v.checked_add((c - b'0') as u64))
                .ok_or(-75)?;
            *pos += 1;
        }
        if *pos == start {
            return Err(-22);
        }
        Ok(n as usize)
    };
    while pos < buf.len() {
        // Skip separators between regions.
        while pos < buf.len() && end_of_region(buf[pos]) {
            pos += 1;
        }
        if pos >= buf.len() {
            break;
        }
        let lastbit = nbits.saturating_sub(1);
        let (start, mut end, off, group_len);
        if buf[pos..].starts_with(b"all") {
            start = 0;
            end = lastbit;
            pos += 3;
        } else {
            start = getnum(&mut pos, lastbit)?;
            end = start;
            if buf.get(pos) == Some(&b'-') {
                pos += 1;
                end = getnum(&mut pos, lastbit)?;
            }
        }
        if buf.get(pos) == Some(&b':') {
            pos += 1;
            off = getnum(&mut pos, lastbit)?;
            if buf.get(pos) != Some(&b'/') {
                return Err(-22);
            }
            pos += 1;
            group_len = getnum(&mut pos, lastbit)?;
        } else {
            off = end + 1;
            group_len = end + 1;
        }
        if pos < buf.len() && !end_of_region(buf[pos]) {
            return Err(-22);
        }
        if start > end || group_len == 0 || off > group_len {
            return Err(-22);
        }
        if end >= nbits {
            return Err(-34);
        }
        let mut s = start;
        loop {
            let take = (end - s + 1).min(off);
            bitmap_set(dst, s, take);
            match s.checked_add(group_len) {
                Some(next) if next <= end => s = next,
                _ => break,
            }
        }
    }
    Ok(())
}
