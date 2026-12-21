//! `arch/x86/mm/init.c` + `init_64.c` subset (pinned
//! v7.3.9): `free_init_pages`, `free_kernel_image_pages`,
//! `mark_rodata_ro`, and the `dump_pagetables` W+X scan.
//!
//! `free_init_pages` (init.c:897): page-align the
//! boundaries, silent no-op when `begin >= end`, then
//! `free_reserved_area` (the payload frees via the F.4d
//! buddy OBJECT model and prints `Freeing %s memory:
//! %ldK` only when pages were actually freed).
//!
//! `mark_rodata_ro` (init_64.c:1359): protect
//! `PFN_ALIGN(_text)..PFN_ALIGN(__end_rodata)` read-only,
//! mark `text_end.._brk_end` (PMD-aligned) non-executable,
//! then free the text/rodata and rodata/data gaps. The
//! huge-page identity map is split into 4 KiB pages so
//! the protections land per page.
//!
//! `check_w_x` (dump_pagetables.c:463): walk the tables
//! and count leaf entries that are both writable and
//! executable.

#![no_std]

pub const PAGE_SHIFT: u32 = 12;
pub const PAGE_SIZE: u64 = 1 << PAGE_SHIFT;
pub const PMD_SHIFT: u32 = 21;
pub const PMD_SIZE: u64 = 1 << PMD_SHIFT;

pub const PTE_PRESENT: u64 = 1 << 0;
pub const PTE_RW: u64 = 1 << 1;
pub const PTE_USER: u64 = 1 << 2;
pub const PTE_PS: u64 = 1 << 7;
pub const PTE_NX: u64 = 1 << 63;

pub const fn pfn_align_up(x: u64) -> u64 {
    (x + PAGE_SIZE - 1) & !(PAGE_SIZE - 1)
}
pub const fn pfn_align_down(x: u64) -> u64 {
    x & !(PAGE_SIZE - 1)
}
pub const fn pmd_align_up(x: u64) -> u64 {
    (x + PMD_SIZE - 1) & !(PMD_SIZE - 1)
}

/// `free_init_pages` boundary geometry (init.c:902-910):
/// returns the aligned `(begin, end)` when a non-empty
/// range remains, else `None` (the silent leg).
pub const fn free_init_pages_range(begin: u64, end: u64) -> Option<(u64, u64)> {
    let begin_aligned = pfn_align_up(begin);
    let end_aligned = pfn_align_down(end);
    if begin_aligned >= end_aligned {
        return None;
    }
    Some((begin_aligned, end_aligned))
}

/// A 4 KiB page-table entry with the given flags.
pub const fn leaf_entry(phys: u64, flags: u64) -> u64 {
    // flags are flag bits only (callers pass no address
    // bits); do NOT mask with 0xfff — that would strip
    // PTE_NX (bit 63).
    (phys & !0xfff) | flags | PTE_PRESENT
}

/// Split a 2 MiB PD entry at `index` into a 4 KiB PD in
/// `new_pd`, using `flags_for(phys)` per page. Returns
/// `false` when the entry is not a huge page. The new PD
/// is installed as a non-leaf entry (PS cleared).
pub fn split_pd_entry(
    pd: &mut [u64; 512],
    index: usize,
    new_pd: &mut [u64; 512],
    new_pd_phys: u64,
    mut flags_for: impl FnMut(u64) -> u64,
) -> bool {
    let entry = pd[index];
    if entry & PTE_PS == 0 || entry & PTE_PRESENT == 0 {
        return false;
    }
    let base = entry & !((1u64 << PMD_SHIFT) - 1);
    for (i, slot) in new_pd.iter_mut().enumerate() {
        let phys = base + (i as u64) * PAGE_SIZE;
        *slot = leaf_entry(phys, flags_for(phys));
    }
    // Preserve only P/RW/US/NX from the huge entry:
    // the CPU sets Accessed/Dirty (bits 5,6) on huge
    // entries during the boot, and those bits are
    // reserved in a non-leaf entry (an RSVD fault on
    // the next walk).
    pd[index] = (new_pd_phys & !0xfff) | (entry & 0x7) | (entry & PTE_NX) | PTE_PRESENT;
    true
}

/// The extents `mark_rodata_ro` consumes (init_64.c:1361).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RodataExtents {
    pub text_start: u64,
    pub text_end: u64,
    pub rodata_start: u64,
    pub rodata_end: u64,
    pub data_start: u64,
    pub image_end: u64,
}

/// Result of `mark_rodata_ro`: the write-protect print
/// size (KiB, `(end - start) >> 10`) and the two gap
/// free extents (aligned page ranges, when non-empty).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkResult {
    pub protect_kb: u64,
    pub text_rodata_gap: Option<(u64, u64)>,
    pub rodata_data_gap: Option<(u64, u64)>,
}

// The pair of optional aligned gap extents is
// inherently a tuple of tuples.
#[allow(clippy::type_complexity)]
pub const fn rodata_gap_extents(e: &RodataExtents) -> (Option<(u64, u64)>, Option<(u64, u64)>) {
    // Raw extents: free_init_pages aligns begin up and
    // end down itself (init.c:902-910) — pre-aligning
    // would invent a freeable page out of alignment
    // slack.
    (
        free_init_pages_range(e.text_end, e.rodata_start),
        free_init_pages_range(e.rodata_end, e.data_start),
    )
}

/// Number of huge PD entries `mark_rodata_ro` splits
/// for `ext` (the caller supplies that many fresh PDs).
pub const fn split_count(ext: &RodataExtents) -> usize {
    let first = (pfn_align_up(ext.text_start) >> PMD_SHIFT) as usize;
    let last = ((pmd_align_up(ext.image_end) - 1) >> PMD_SHIFT) as usize;
    last - first + 1
}

/// `mark_rodata_ro` (init_64.c:1359): split every huge
/// PD entry overlapping `[PFN_ALIGN(text_start),
/// PMD_ALIGN(image_end))` and apply protections:
/// read-only on `[text_start, rodata_end)`, NX on
/// `[text_end, image_end)` (the `_brk_end` PMD leg),
/// except pages in `nx_exclude` (runtime working
/// pages — boot stack, page-table backing — that
/// upstream maps through separate non-NX mappings;
/// the payload's identity map conflates them with
/// .bss, and supervisor data accesses through an
/// NX 4 KiB leaf fault RSVD in this QEMU model).
/// `pds` supplies one fresh 4 KiB PD per split entry
/// (in PD-index order) and `pd_phys` their physical
/// addresses; returns the mark result.
pub fn mark_rodata_ro(
    pd: &mut [u64; 512],
    pds: &mut [[u64; 512]],
    pd_phys: &[u64],
    ext: &RodataExtents,
    nx_exclude: &[(u64, u64)],
) -> MarkResult {
    let protect_start = pfn_align_up(ext.text_start);
    let protect_end = pfn_align_up(ext.rodata_end);
    let nx_start = pfn_align_up(ext.text_end);
    let nx_end = pmd_align_up(ext.image_end);
    let first = (protect_start >> PMD_SHIFT) as usize;
    let last = ((nx_end - 1) >> PMD_SHIFT) as usize;
    for (next_pd, idx) in (first..=last).enumerate() {
        let new_pd = &mut pds[next_pd];
        split_pd_entry(pd, idx, new_pd, pd_phys[next_pd], |phys| {
            // Supervisor-only (no US): kernel pages
            // are not user-accessible.
            let mut flags = PTE_RW;
            if phys < protect_end {
                flags &= !PTE_RW; // read-only
            }
            if phys >= nx_start && !nx_exclude.iter().any(|&(lo, hi)| phys >= lo && phys < hi) {
                flags |= PTE_NX;
            }
            flags
        });
    }
    let (g1, g2) = rodata_gap_extents(ext);
    MarkResult {
        protect_kb: (protect_end - protect_start) >> 10,
        text_rodata_gap: g1,
        rodata_data_gap: g2,
    }
}

/// `check_w_x` (dump_pagetables.c:463): count leaf
/// entries (4 KiB in `pd_tables`, huge pages in `pd`)
/// that are writable AND executable (RW set, NX clear).
/// `pd_tables` is indexed by PD index.
pub fn check_w_x(pd: &[u64; 512], pd_tables: &[Option<&[u64; 512]>; 512]) -> u64 {
    let mut count = 0u64;
    for (i, &entry) in pd.iter().enumerate() {
        if entry & PTE_PRESENT == 0 {
            continue;
        }
        if entry & PTE_PS != 0 {
            if entry & PTE_RW != 0 && entry & PTE_NX == 0 {
                count += 1;
            }
        } else if let Some(Some(new_pd)) = pd_tables.get(i) {
            for &leaf in new_pd.iter() {
                if leaf & PTE_PRESENT != 0 && leaf & PTE_RW != 0 && leaf & PTE_NX == 0 {
                    count += 1;
                }
            }
        }
    }
    count
}
