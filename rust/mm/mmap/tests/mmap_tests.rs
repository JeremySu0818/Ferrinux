//! `do_mmap` / `get_unmapped_area` / `mmap_region`
//! host cells (mm/mmap.c).

use mmap::*;

#[test]
fn do_mmap_validation() {
    let mut mm = MmStruct::default();
    // len 0: -EINVAL.
    assert_eq!(do_mmap(&mut mm, 0, 0, 0, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false), Err(-22));
    // pgoff overflow: -EOVERFLOW.
    assert_eq!(do_mmap(&mut mm, 0, 0, PAGE_SIZE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, u64::MAX, DEFAULT_MAX_MAP_COUNT, false), Err(-75));
    // PAGE_ALIGN overflow: -ENOMEM.
    assert_eq!(do_mmap(&mut mm, 0, 0, u64::MAX, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false), Err(-12));
    // First anonymous mapping lands at mmap_base.
    let start = do_mmap(&mut mm, 0, 0, 0x3000, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false).unwrap();
    assert_eq!(start, mm.mmap_base);
    assert_eq!(mm.map_count, 1);
    let v = mm.find_vma(start).unwrap();
    assert_eq!(v.vm_end - v.vm_start, 0x3000);
    assert_ne!(v.vm_flags & (VM_READ | VM_WRITE), 0);
    // MAP_PRIVATE: no VM_SHARED / VM_MAYSHARE.
    assert_eq!(v.vm_flags & (VM_SHARED | VM_MAYSHARE), 0);
    assert_ne!(v.vm_flags & VM_MAY_ACCESS, 0);
    // READ_IMPLIES_EXEC adds VM_EXEC.
    let start2 = do_mmap(&mut mm, 0, 0, PAGE_SIZE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, true).unwrap();
    assert_ne!(mm.find_vma(start2).unwrap().vm_flags & VM_EXEC, 0);
    // map_count over the limit: -ENOMEM.
    let mut mm = MmStruct {
        map_count: 5,
        ..Default::default()
    };
    assert_eq!(do_mmap(&mut mm, 0, 0, PAGE_SIZE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, 0, 4, false), Err(-12));
}

#[test]
fn first_fit_and_fixed() {
    let mut mm = MmStruct::default();
    // Two mappings: the second takes the next gap.
    let a = do_mmap(&mut mm, 0, 0, PAGE_SIZE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false).unwrap();
    let b = do_mmap(&mut mm, 0, 0, PAGE_SIZE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false).unwrap();
    assert_eq!(b, a + PAGE_SIZE);
    // MAP_FIXED at an explicit address.
    let fixed = 0x4000_0000u64;
    let f = do_mmap(&mut mm, 0, fixed, PAGE_SIZE, PROT_READ, MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false).unwrap();
    assert_eq!(f, fixed);
    // MAP_FIXED overlapping an existing VMA: -ENOMEM.
    assert_eq!(do_mmap(&mut mm, 0, a, PAGE_SIZE, PROT_READ, MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false), Err(-12));
    // A hint inside a gap is honored.
    let g = get_unmapped_area(&mm, fixed + PAGE_SIZE, PAGE_SIZE).unwrap();
    assert_eq!(g, fixed + PAGE_SIZE);
    // A hint below an existing VMA with room: the gap
    // before it is used.
    assert_eq!(get_unmapped_area(&mm, 0x1000, PAGE_SIZE), Some(0x1000));
}

#[test]
fn do_munmap_split_trim_remove() {
    let mut mm = MmStruct::default();
    let a = do_mmap(&mut mm, 0, 0, 0x4000, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false).unwrap();
    // Unaligned start: -EINVAL.
    assert_eq!(do_munmap(&mut mm, a + 1, PAGE_SIZE), Err(-22));
    // Range past the VMA: the middle page is removed
    // by splitting into two remainders.
    assert_eq!(do_munmap(&mut mm, a + PAGE_SIZE, PAGE_SIZE), Ok(()));
    assert_eq!(mm.map_count, 2);
    assert_eq!(mm.find_vma(a).unwrap().vm_end, a + PAGE_SIZE);
    assert_eq!(mm.find_vma(a + PAGE_SIZE).unwrap().vm_start, a + 2 * PAGE_SIZE);
    // Removing a whole VMA.
    assert_eq!(do_munmap(&mut mm, a, PAGE_SIZE), Ok(()));
    assert_eq!(mm.map_count, 1);
    // Trimming the tail of the last VMA.
    assert_eq!(do_munmap(&mut mm, a + 3 * PAGE_SIZE, PAGE_SIZE), Ok(()));
    assert_eq!(mm.find_vma(a + 2 * PAGE_SIZE).unwrap().vm_end, a + 3 * PAGE_SIZE);
    // A range over empty space: success, no change.
    assert_eq!(do_munmap(&mut mm, 0x5000_0000, PAGE_SIZE), Ok(()));
    // Zero length: -EINVAL.
    assert_eq!(do_munmap(&mut mm, a, 0), Err(-22));
    // pgoff advances with the right remainder.
    let mut mm = MmStruct::default();
    let s = do_mmap(&mut mm, 0, 0, 0x4000, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, 0x10, DEFAULT_MAX_MAP_COUNT, false).unwrap();
    assert_eq!(do_munmap(&mut mm, s, PAGE_SIZE), Ok(()));
    assert_eq!(mm.find_vma(s + PAGE_SIZE).unwrap().vm_pgoff, 0x11);
}

#[test]
fn do_mprotect_split_and_may() {
    let mut mm = MmStruct::default();
    let a = do_mmap(&mut mm, 0, 0, 0x4000, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, 0, DEFAULT_MAX_MAP_COUNT, false).unwrap();
    // Unaligned start: -EINVAL. Both grow bits: -EINVAL.
    assert_eq!(do_mprotect(&mut mm, a + 1, PAGE_SIZE, PROT_READ, false), Err(-22));
    assert_eq!(do_mprotect(&mut mm, a, PAGE_SIZE, PROT_GROWSDOWN | PROT_GROWSUP, false), Err(-22));
    // Invalid prot bit: -EINVAL.
    assert_eq!(do_mprotect(&mut mm, a, PAGE_SIZE, 0x40, false), Err(-22));
    // Zero length: success.
    assert_eq!(do_mprotect(&mut mm, a, 0, PROT_READ, false), Ok(()));
    // No VMA covering the start: -ENOMEM.
    assert_eq!(do_mprotect(&mut mm, 0x5000_0000, PAGE_SIZE, PROT_READ, false), Err(-12));
    // Middle page becomes read-only: the VMA splits in two.
    assert_eq!(do_mprotect(&mut mm, a + PAGE_SIZE, PAGE_SIZE, PROT_READ, false), Ok(()));
    assert_eq!(mm.map_count, 3);
    assert_eq!(mm.find_vma(a + PAGE_SIZE).unwrap().vm_flags & VM_ACCESS_FLAGS, VM_READ);
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_ACCESS_FLAGS, VM_READ | VM_WRITE);
    // Whole-range change.
    assert_eq!(do_mprotect(&mut mm, a, 0x4000, PROT_EXEC, false), Ok(()));
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_ACCESS_FLAGS, VM_EXEC);
}

#[test]
fn flag_translation() {
    let flags = vm_flags_from(PROT_READ | PROT_EXEC, MAP_SHARED | MAP_NORESERVE | MAP_HUGETLB);
    assert_ne!(flags & VM_READ, 0);
    assert_ne!(flags & VM_EXEC, 0);
    assert_eq!(flags & VM_WRITE, 0);
    assert_ne!(flags & (VM_SHARED | VM_MAYSHARE | VM_NORESERVE | VM_HUGETLB), 0);
    assert_ne!(flags & VM_MAY_ACCESS, 0);
}
