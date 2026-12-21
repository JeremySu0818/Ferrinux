use arch_x86_mm::*;

fn huge_pd() -> [u64; 512] {
    let mut pd = [0u64; 512];
    for (i, slot) in pd.iter_mut().enumerate() {
        *slot = ((i as u64) << PMD_SHIFT) | PTE_PRESENT | PTE_RW | PTE_USER | PTE_PS;
    }
    pd
}

#[test]
fn free_init_pages_range_aligns_and_empties() {
    assert_eq!(
        free_init_pages_range(0x1000, 0x2000),
        Some((0x1000, 0x2000))
    );
    assert_eq!(free_init_pages_range(0x1001, 0x2000), None);
    assert_eq!(free_init_pages_range(0x1000, 0x1000), None);
    assert_eq!(free_init_pages_range(0x1001, 0x1fff), None);
}

#[test]
fn split_converts_huge_to_4k() {
    let mut pd = huge_pd();
    let mut new_pd = [0u64; 512];
    let ok = split_pd_entry(&mut pd, 8, &mut new_pd, 0x1234000, |phys| {
        let mut f = PTE_RW | PTE_USER;
        if phys >= 0x1001000 {
            f |= PTE_NX;
        }
        f
    });
    assert!(ok);
    assert_eq!(pd[8], 0x1234000 | 0x7);
    assert_eq!(new_pd[0], 0x1000000 | 0x7); // RW|US, no NX
    assert_eq!(new_pd[1], 0x1001000 | 0x7 | PTE_NX);
    assert_eq!(new_pd[511], 0x11ff000 | 0x7 | PTE_NX);
    // Non-huge entry is rejected.
    let mut new_pd2 = [0u64; 512];
    assert!(!split_pd_entry(&mut pd, 8, &mut new_pd2, 0x999000, |_| 0x7));
}

#[test]
fn split_drops_accessed_dirty_bits() {
    // Boot-time huge entries accumulate A/D (bits
    // 5,6): 0x1e3. The installed non-leaf entry must
    // carry only P|RW|US (+NX if set).
    let mut pd = huge_pd();
    pd[8] |= 0x60;
    let mut new_pd = [0u64; 512];
    assert!(split_pd_entry(&mut pd, 8, &mut new_pd, 0x1234000, |_| 0x7));
    assert_eq!(pd[8], 0x1234000 | 0x7);
}

#[test]
fn mark_rodata_ro_protects_and_counts() {
    let mut pd = huge_pd();
    let mut pds = [[0u64; 512]; 2];
    let ext = RodataExtents {
        text_start: 0x1000000,
        text_end: 0x10f4f50,
        rodata_start: 0x10f50b0,
        rodata_end: 0x110f690,
        data_start: 0x110f690,
        image_end: 0x13e0980,
    };
    let r = mark_rodata_ro(&mut pd, &mut pds, &[0x12ee000, 0x1251000], &ext, &[]);
    assert_eq!(r.protect_kb, (0x1110000 - 0x1000000) >> 10);
    assert_eq!(r.text_rodata_gap, None);
    assert_eq!(r.rodata_data_gap, None);
    // Text page: RO (no RW), no NX. Data page: RW + NX.
    assert_eq!(pds[0][0] & PTE_RW, 0);
    assert_eq!(pds[0][0] & PTE_NX, 0);
    assert_eq!(pds[0][256] & PTE_RW, 0); // 0x1100000 rodata: RO
    assert_eq!(pds[0][256] & PTE_NX, PTE_NX);
    assert_eq!(pds[1][0] & PTE_RW, PTE_RW); // 0x1200000 data: RW+NX
    assert_eq!(pds[1][0] & PTE_NX, PTE_NX);
}

#[test]
fn split_count_covers_image_pmds() {
    let ext = RodataExtents {
        text_start: 0x1000000,
        text_end: 0x10f4f50,
        rodata_start: 0x10f50b0,
        rodata_end: 0x110f690,
        data_start: 0x110f690,
        image_end: 0x13e0980,
    };
    // PD[8] (0x1000000..0x1200000) and PD[9].
    assert_eq!(split_count(&ext), 2);
    // The contiguous image has no freeable gaps.
    assert_eq!(rodata_gap_extents(&ext), (None, None));
}

#[test]
fn mark_rodata_ro_excludes_working_pages_from_nx() {
    let mut pd = huge_pd();
    let mut pds = [[0u64; 512]; 1];
    let ext = RodataExtents {
        text_start: 0x1000000,
        text_end: 0x10f5000,
        rodata_start: 0x10f5000,
        rodata_end: 0x110f690,
        data_start: 0x110f690,
        image_end: 0x11fffff,
    };
    // Exclude the last 16 pages of PD[8] (a stack
    // region): they must stay executable-flag-clear
    // (NX absent) while neighbours get NX.
    let _ = mark_rodata_ro(
        &mut pd,
        &mut pds,
        &[0x12ee000],
        &ext,
        &[(0x11fe000, 0x1200000)],
    );
    assert_eq!(pds[0][511] & PTE_NX, 0);
    assert_eq!(pds[0][510] & PTE_NX, 0);
    assert_eq!(pds[0][400] & PTE_NX, PTE_NX);
}

#[test]
fn check_w_x_counts_only_rw_without_nx() {
    let mut pd = huge_pd();
    assert_eq!(check_w_x(&pd, &[None; 512]), 512);
    let ext = RodataExtents {
        text_start: 0x1000000,
        text_end: 0x10f5000,
        rodata_start: 0x10f5000,
        rodata_end: 0x110f690,
        data_start: 0x110f690,
        image_end: 0x11fffff,
    };
    let mut pd_arr = [[0u64; 512]; 1];
    let _ = mark_rodata_ro(&mut pd, &mut pd_arr, &[0x12ee000], &ext, &[]);
    let mut tables: [Option<&[u64; 512]>; 512] = [None; 512];
    tables[8] = Some(&pd_arr[0]);
    // PD[8] split: text pages RO (no W+X), rodata/data NX.
    assert_eq!(check_w_x(&pd, &tables), 511);
}
