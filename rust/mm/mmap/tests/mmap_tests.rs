//! `do_mmap` / `get_unmapped_area` / `mmap_region`
//! host cells (mm/mmap.c).

use mmap::*;

#[test]
fn do_mmap_validation() {
    let mut mm = MmStruct::default();
    // len 0: -EINVAL.
    assert_eq!(
        do_mmap(
            &mut mm,
            0,
            0,
            0,
            PROT_READ,
            MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Err(-22)
    );
    // pgoff overflow: -EOVERFLOW.
    assert_eq!(
        do_mmap(
            &mut mm,
            0,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_PRIVATE | MAP_ANONYMOUS,
            u64::MAX,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Err(-75)
    );
    // PAGE_ALIGN overflow: -ENOMEM.
    assert_eq!(
        do_mmap(
            &mut mm,
            0,
            0,
            u64::MAX,
            PROT_READ,
            MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Err(-12)
    );
    // First anonymous mapping is top-aligned:
    // its end is mmap_base.
    let start = do_mmap(
        &mut mm,
        0,
        0,
        0x3000,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(start + 0x3000, mm.mmap_base);
    assert_eq!(mm.map_count, 1);
    let v = mm.find_vma(start).unwrap();
    assert_eq!(v.vm_end - v.vm_start, 0x3000);
    assert_ne!(v.vm_flags & (VM_READ | VM_WRITE), 0);
    // MAP_PRIVATE: no VM_SHARED / VM_MAYSHARE.
    assert_eq!(v.vm_flags & (VM_SHARED | VM_MAYSHARE), 0);
    assert_ne!(v.vm_flags & VM_MAY_ACCESS, 0);
    // READ_IMPLIES_EXEC adds VM_EXEC.
    let start2 = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        true,
    )
    .unwrap();
    assert_ne!(mm.find_vma(start2).unwrap().vm_flags & VM_EXEC, 0);
    // map_count over the limit: -ENOMEM.
    let mut mm = MmStruct {
        map_count: 5,
        ..Default::default()
    };
    assert_eq!(
        do_mmap(
            &mut mm,
            0,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            4,
            false
        ),
        Err(-12)
    );
}

#[test]
fn first_fit_and_fixed() {
    let mut mm = MmStruct::default();
    // Two mappings, top-down: the second lands
    // immediately below the first.
    let a = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    let b = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(b + PAGE_SIZE, a);
    // MAP_FIXED at an explicit address.
    let fixed = 0x4000_0000u64;
    let f = do_mmap(
        &mut mm,
        0,
        fixed,
        PAGE_SIZE,
        PROT_READ,
        MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(f, fixed);
    // MAP_FIXED over an existing VMA unmaps it first.
    assert_eq!(
        do_mmap(
            &mut mm,
            0,
            a,
            PAGE_SIZE,
            PROT_READ | PROT_WRITE,
            MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Ok(a)
    );
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_WRITE, VM_WRITE);
    // MAP_FIXED_NOREPLACE over an occupied range: -EEXIST.
    assert_eq!(
        do_mmap(
            &mut mm,
            0,
            a,
            PAGE_SIZE,
            PROT_READ,
            MAP_FIXED_NOREPLACE | MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Err(-17)
    );
    // MAP_FIXED_NOREPLACE into a free range succeeds.
    let free = 0x4001_0000u64;
    assert_eq!(
        do_mmap(
            &mut mm,
            0,
            free,
            PAGE_SIZE,
            PROT_READ,
            MAP_FIXED_NOREPLACE | MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Ok(free)
    );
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
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // Unaligned start: -EINVAL.
    assert_eq!(do_munmap(&mut mm, a + 1, PAGE_SIZE), Err(-22));
    // Range past the VMA: the middle page is removed
    // by splitting into two remainders.
    assert_eq!(do_munmap(&mut mm, a + PAGE_SIZE, PAGE_SIZE), Ok(()));
    assert_eq!(mm.map_count, 2);
    assert_eq!(mm.find_vma(a).unwrap().vm_end, a + PAGE_SIZE);
    assert_eq!(
        mm.find_vma(a + PAGE_SIZE).unwrap().vm_start,
        a + 2 * PAGE_SIZE
    );
    // Removing a whole VMA.
    assert_eq!(do_munmap(&mut mm, a, PAGE_SIZE), Ok(()));
    assert_eq!(mm.map_count, 1);
    // Trimming the tail of the last VMA.
    assert_eq!(do_munmap(&mut mm, a + 3 * PAGE_SIZE, PAGE_SIZE), Ok(()));
    assert_eq!(
        mm.find_vma(a + 2 * PAGE_SIZE).unwrap().vm_end,
        a + 3 * PAGE_SIZE
    );
    // A range over empty space: success, no change.
    assert_eq!(do_munmap(&mut mm, 0x5000_0000, PAGE_SIZE), Ok(()));
    // Zero length: -EINVAL.
    assert_eq!(do_munmap(&mut mm, a, 0), Err(-22));
    // pgoff advances with the right remainder.
    let mut mm = MmStruct::default();
    let s = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0x10,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(do_munmap(&mut mm, s, PAGE_SIZE), Ok(()));
    assert_eq!(mm.find_vma(s + PAGE_SIZE).unwrap().vm_pgoff, 0x11);
}

#[test]
fn do_mprotect_split_and_may() {
    let mut mm = MmStruct::default();
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // Unaligned start: -EINVAL. Both grow bits: -EINVAL.
    assert_eq!(
        do_mprotect(&mut mm, a + 1, PAGE_SIZE, PROT_READ, false),
        Err(-22)
    );
    assert_eq!(
        do_mprotect(&mut mm, a, PAGE_SIZE, PROT_GROWSDOWN | PROT_GROWSUP, false),
        Err(-22)
    );
    // Invalid prot bit: -EINVAL.
    assert_eq!(do_mprotect(&mut mm, a, PAGE_SIZE, 0x40, false), Err(-22));
    // Zero length: success.
    assert_eq!(do_mprotect(&mut mm, a, 0, PROT_READ, false), Ok(()));
    // No VMA covering the start: -ENOMEM.
    assert_eq!(
        do_mprotect(&mut mm, 0x5000_0000, PAGE_SIZE, PROT_READ, false),
        Err(-12)
    );
    // Middle page becomes read-only: the VMA splits in two.
    assert_eq!(
        do_mprotect(&mut mm, a + PAGE_SIZE, PAGE_SIZE, PROT_READ, false),
        Ok(())
    );
    assert_eq!(mm.map_count, 3);
    assert_eq!(
        mm.find_vma(a + PAGE_SIZE).unwrap().vm_flags & VM_ACCESS_FLAGS,
        VM_READ
    );
    assert_eq!(
        mm.find_vma(a).unwrap().vm_flags & VM_ACCESS_FLAGS,
        VM_READ | VM_WRITE
    );
    // Whole-range change.
    assert_eq!(do_mprotect(&mut mm, a, 0x4000, PROT_EXEC, false), Ok(()));
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_ACCESS_FLAGS, VM_EXEC);
    // MAY* gate: a noexec file mapping has no
    // VM_MAYEXEC, so mprotect to PROT_EXEC is
    // -EACCES.
    let nx = FileMap {
        f_mode: FMODE_READ,
        can_mmap: true,
        noexec: true,
        ..Default::default()
    };
    let n = do_mmap_file(
        &mut mm,
        7,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
        &nx,
    )
    .unwrap();
    assert_eq!(
        do_mprotect(&mut mm, n, PAGE_SIZE, PROT_EXEC, false),
        Err(-13)
    );
    assert_eq!(do_mprotect(&mut mm, n, PAGE_SIZE, PROT_READ, false), Ok(()));
}

#[test]
fn do_mremap_param_gates() {
    let mut mm = MmStruct::default();
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // Unknown flag bit: -EINVAL.
    assert_eq!(
        do_mremap(&mut mm, a, PAGE_SIZE, PAGE_SIZE, 0x8, 0),
        Err(-22)
    );
    // Unaligned addr: -EINVAL.
    assert_eq!(
        do_mremap(&mut mm, a + 1, PAGE_SIZE, PAGE_SIZE, 0, 0),
        Err(-22)
    );
    // Zero new_len: -EINVAL.
    assert_eq!(do_mremap(&mut mm, a, PAGE_SIZE, 0, 0, 0), Err(-22));
    // MREMAP_FIXED without MAYMOVE: -EINVAL.
    assert_eq!(
        do_mremap(&mut mm, a, PAGE_SIZE, PAGE_SIZE, MREMAP_FIXED, 0x5000_0000),
        Err(-22)
    );
    // DONTUNMAP with a resize: -EINVAL.
    assert_eq!(
        do_mremap(
            &mut mm,
            a,
            PAGE_SIZE,
            2 * PAGE_SIZE,
            MREMAP_MAYMOVE | MREMAP_DONTUNMAP,
            0x5000_0000
        ),
        Err(-22)
    );
    // No VMA at addr: -EINVAL.
    assert_eq!(
        do_mremap(&mut mm, 0x6000_0000, PAGE_SIZE, PAGE_SIZE, 0, 0),
        Err(-22)
    );
    // old_len past the VMA end: -EINVAL.
    assert_eq!(do_mremap(&mut mm, a, 0x5000, PAGE_SIZE, 0, 0), Err(-22));
}

#[test]
fn do_mremap_shrink_and_grow_in_place() {
    let mut mm = MmStruct::default();
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // Shrink: only the first page remains.
    assert_eq!(do_mremap(&mut mm, a, 0x4000, PAGE_SIZE, 0, 0), Ok(a));
    assert_eq!(mm.find_vma(a).unwrap().vm_end, a + PAGE_SIZE);
    assert_eq!(mm.map_count, 1);
    // Grow back in place: room is free.
    assert_eq!(do_mremap(&mut mm, a, PAGE_SIZE, 0x3000, 0, 0), Ok(a));
    assert_eq!(mm.find_vma(a).unwrap().vm_end, a + 0x3000);
    assert_eq!(mm.map_count, 1);
    // Same length: no-op.
    assert_eq!(do_mremap(&mut mm, a, 0x3000, 0x3000, 0, 0), Ok(a));
    assert_eq!(mm.map_count, 1);
}

#[test]
fn do_mremap_move_fixed_and_maymove() {
    let mut mm = MmStruct::default();
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0x20,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // FIXED move to an explicit address: source unmapped.
    assert_eq!(
        do_mremap(
            &mut mm,
            a,
            0x4000,
            0x4000,
            MREMAP_MAYMOVE | MREMAP_FIXED,
            0x5000_0000
        ),
        Ok(0x5000_0000)
    );
    assert_eq!(mm.map_count, 1);
    assert_eq!(mm.find_vma(0x5000_0000).unwrap().vm_pgoff, 0x20);
    assert_eq!(mm.find_vma(a), None);
    // DONTUNMAP move: both copies remain.
    assert_eq!(
        do_mremap(
            &mut mm,
            0x5000_0000,
            0x4000,
            0x4000,
            MREMAP_MAYMOVE | MREMAP_FIXED | MREMAP_DONTUNMAP,
            0x6000_0000
        ),
        Ok(0x6000_0000)
    );
    assert_eq!(mm.map_count, 2);
    // FIXED onto an occupied range: -EINVAL.
    assert_eq!(
        do_mremap(
            &mut mm,
            0x6000_0000,
            0x4000,
            0x4000,
            MREMAP_MAYMOVE | MREMAP_FIXED,
            0x5000_0000
        ),
        Err(-22)
    );
    // Top-down pair: the second lands below.
    let b = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    let c = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(b, c + PAGE_SIZE);
    // A fixed VMA directly above `b` blocks its grow.
    let _ = do_mmap(
        &mut mm,
        0,
        b + PAGE_SIZE,
        PAGE_SIZE,
        PROT_READ,
        MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // Without MAYMOVE, a grow blocked above is -ENOMEM.
    assert_eq!(
        do_mremap(&mut mm, b, PAGE_SIZE, 2 * PAGE_SIZE, 0, 0),
        Err(-12)
    );
    // MAYMOVE without a hint grows by moving elsewhere.
    let moved = do_mremap(&mut mm, b, PAGE_SIZE, 2 * PAGE_SIZE, MREMAP_MAYMOVE, 0).unwrap();
    assert_ne!(moved, b);
    assert_eq!(mm.find_vma(moved).unwrap().vm_end, moved + 2 * PAGE_SIZE);
    assert_eq!(mm.find_vma_intersection(b, b + PAGE_SIZE), None);
    // `c` itself is untouched.
    assert_eq!(mm.find_vma(c).unwrap().vm_end, c + PAGE_SIZE);
}

#[test]
fn do_madvise_flag_behaviors() {
    let mut mm = MmStruct::default();
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_SEQUENTIAL), Ok(()));
    assert_ne!(mm.find_vma(a).unwrap().vm_flags & VM_SEQ_READ, 0);
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_RANDOM), Ok(()));
    let f = mm.find_vma(a).unwrap().vm_flags;
    assert_ne!(f & VM_RAND_READ, 0);
    assert_eq!(f & VM_SEQ_READ, 0);
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_NORMAL), Ok(()));
    assert_eq!(
        mm.find_vma(a).unwrap().vm_flags & (VM_SEQ_READ | VM_RAND_READ),
        0
    );
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_DONTFORK), Ok(()));
    assert_ne!(mm.find_vma(a).unwrap().vm_flags & VM_DONTCOPY, 0);
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_DOFORK), Ok(()));
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_DONTCOPY, 0);
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_DONTDUMP), Ok(()));
    assert_ne!(mm.find_vma(a).unwrap().vm_flags & VM_DONTDUMP, 0);
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_DODUMP), Ok(()));
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_DONTDUMP, 0);
    // WIPEONFORK on anonymous private memory.
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_WIPEONFORK), Ok(()));
    assert_ne!(mm.find_vma(a).unwrap().vm_flags & VM_WIPEONFORK, 0);
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_KEEPONFORK), Ok(()));
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_WIPEONFORK, 0);
}

#[test]
fn do_madvise_gates_and_remove() {
    let mut mm = MmStruct::default();
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // Invalid behavior (THP/KSM are unset).
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, 14), Err(-22));
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, 999), Err(-22));
    // Unaligned start; zero length is success.
    assert_eq!(do_madvise(&mut mm, a + 1, PAGE_SIZE, MADV_NORMAL), Err(-22));
    assert_eq!(do_madvise(&mut mm, a, 0, MADV_NORMAL), Ok(()));
    // No VMA in range: -ENOMEM.
    assert_eq!(
        do_madvise(&mut mm, 0x5000_0000, PAGE_SIZE, MADV_NORMAL),
        Err(-12)
    );
    // Page-level behaviors: coverage only, flags unchanged.
    let before = mm.find_vma(a).unwrap().vm_flags;
    assert_eq!(do_madvise(&mut mm, a, PAGE_SIZE, MADV_DONTNEED), Ok(()));
    assert_eq!(mm.find_vma(a).unwrap().vm_flags, before);
    // Trailing gap past `b`: behavior applies, then -ENOMEM.
    let b = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(do_madvise(&mut mm, a, 0x6000, MADV_DONTFORK), Err(-12));
    assert_ne!(mm.find_vma(a).unwrap().vm_flags & VM_DONTCOPY, 0);
    // Top-down: the second mapping sits below `a`.
    assert_eq!(mm.find_vma(b).unwrap().vm_start + PAGE_SIZE, a);
    // MADV_REMOVE unmaps the range.
    assert_eq!(
        do_madvise(&mut mm, a + PAGE_SIZE, PAGE_SIZE, MADV_REMOVE),
        Ok(())
    );
    assert_eq!(
        mm.find_vma_intersection(a + PAGE_SIZE, a + 2 * PAGE_SIZE),
        None
    );
    assert_eq!(mm.find_vma(a).unwrap().vm_end, a + PAGE_SIZE);
}

#[test]
fn do_mmap_file_legs() {
    let rw = FileMap {
        f_mode: FMODE_READ | FMODE_WRITE,
        can_mmap: true,
        ..Default::default()
    };
    let mut mm = MmStruct::default();
    // Shared file mapping: VM_SHARED, pgoff preserved.
    let s = do_mmap_file(
        &mut mm,
        7,
        0,
        2 * PAGE_SIZE,
        PROT_READ,
        MAP_SHARED,
        0x10,
        DEFAULT_MAX_MAP_COUNT,
        false,
        &rw,
    )
    .unwrap();
    let v = mm.find_vma(s).unwrap();
    assert_ne!(v.vm_flags & (VM_SHARED | VM_MAYSHARE), 0);
    assert_eq!(v.vm_pgoff, 0x10);
    assert_eq!(v.vm_file, 7);
    // Private file mapping: no VM_SHARED.
    let p = do_mmap_file(
        &mut mm,
        7,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
        &rw,
    )
    .unwrap();
    assert_eq!(mm.find_vma(p).unwrap().vm_flags & VM_SHARED, 0);
    // Shared without FMODE_WRITE: MAYWRITE and SHARED cleared.
    let ro = FileMap {
        f_mode: FMODE_READ,
        can_mmap: true,
        ..Default::default()
    };
    let r = do_mmap_file(
        &mut mm,
        7,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_SHARED,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
        &ro,
    )
    .unwrap();
    let f = mm.find_vma(r).unwrap().vm_flags;
    assert_eq!(f & (VM_SHARED | VM_MAYWRITE), 0);
    // Private without FMODE_READ: -EACCES.
    let wo = FileMap {
        f_mode: FMODE_WRITE,
        can_mmap: true,
        ..Default::default()
    };
    assert_eq!(
        do_mmap_file(
            &mut mm,
            7,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_PRIVATE,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false,
            &wo
        ),
        Err(-13)
    );
    // noexec with PROT_EXEC: -EPERM; without exec, MAYEXEC cleared.
    let nx = FileMap {
        f_mode: FMODE_READ,
        can_mmap: true,
        noexec: true,
        ..Default::default()
    };
    assert_eq!(
        do_mmap_file(
            &mut mm,
            7,
            0,
            PAGE_SIZE,
            PROT_READ | PROT_EXEC,
            MAP_PRIVATE,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false,
            &nx
        ),
        Err(-1)
    );
    let n = do_mmap_file(
        &mut mm,
        7,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
        &nx,
    )
    .unwrap();
    assert_eq!(mm.find_vma(n).unwrap().vm_flags & VM_MAYEXEC, 0);
    // can_mmap false: -ENODEV. Swapfile shared: -ETXTBSY.
    let nm = FileMap {
        f_mode: FMODE_READ,
        can_mmap: false,
        ..Default::default()
    };
    assert_eq!(
        do_mmap_file(
            &mut mm,
            7,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_PRIVATE,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false,
            &nm
        ),
        Err(-19)
    );
    let sw = FileMap {
        f_mode: FMODE_READ | FMODE_WRITE,
        can_mmap: true,
        is_swapfile: true,
        ..Default::default()
    };
    assert_eq!(
        do_mmap_file(
            &mut mm,
            7,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_SHARED,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false,
            &sw
        ),
        Err(-26)
    );
    // Append + write shared: -EACCES. Seals failure propagates.
    let ap = FileMap {
        f_mode: FMODE_READ | FMODE_WRITE,
        can_mmap: true,
        is_append: true,
        ..Default::default()
    };
    assert_eq!(
        do_mmap_file(
            &mut mm,
            7,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_SHARED,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false,
            &ap
        ),
        Err(-13)
    );
    let sealed = FileMap {
        f_mode: FMODE_READ,
        can_mmap: true,
        seals_err: -13,
        ..Default::default()
    };
    assert_eq!(
        do_mmap_file(
            &mut mm,
            7,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_PRIVATE,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false,
            &sealed
        ),
        Err(-13)
    );
    // Anonymous MAP_SHARED ignores pgoff.
    let a = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_SHARED,
        0x99,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(mm.find_vma(a).unwrap().vm_pgoff, 0);
}

#[test]
fn do_brk_grow_extend_shrink() {
    let mut mm = MmStruct {
        start_brk: 0x1000_0000,
        brk: 0x1000_0000,
        ..Default::default()
    };
    // First growth creates the heap VMA.
    assert_eq!(
        do_brk(&mut mm, 0x1000_2000, DEFAULT_MAX_MAP_COUNT),
        0x1000_2000
    );
    let v = mm.find_vma(0x1000_0000).unwrap();
    assert_eq!(v.vm_end, 0x1000_2000);
    assert_ne!(v.vm_flags & (VM_READ | VM_WRITE), 0);
    assert_eq!(mm.map_count, 1);
    // Further growth extends in place.
    assert_eq!(
        do_brk(&mut mm, 0x1000_4000, DEFAULT_MAX_MAP_COUNT),
        0x1000_4000
    );
    assert_eq!(mm.map_count, 1);
    assert_eq!(mm.find_vma(0x1000_0000).unwrap().vm_end, 0x1000_4000);
    // Shrink unmaps the tail.
    assert_eq!(
        do_brk(&mut mm, 0x1000_1000, DEFAULT_MAX_MAP_COUNT),
        0x1000_1000
    );
    assert_eq!(mm.find_vma(0x1000_0000).unwrap().vm_end, 0x1000_1000);
    assert_eq!(mm.brk, 0x1000_1000);
    // Shrink below the heap start: no VMA covers it, unchanged.
    assert_eq!(
        do_brk(&mut mm, 0x0fff_0000, DEFAULT_MAX_MAP_COUNT),
        0x1000_1000
    );
    // Guard gap: a VMA within STACK_GUARD_GAP blocks growth.
    let mut mm2 = MmStruct {
        start_brk: 0x1000_0000,
        brk: 0x1000_0000,
        ..Default::default()
    };
    let _ = do_mmap(
        &mut mm2,
        0,
        0x1001_0000,
        PAGE_SIZE,
        PROT_READ,
        MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(
        do_brk(&mut mm2, 0x1000_2000, DEFAULT_MAX_MAP_COUNT),
        0x1000_0000
    );
    assert_eq!(mm2.brk, 0x1000_0000);
}

#[test]
fn do_mlock_unlock_accounting() {
    let mut mm = MmStruct::default();
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // Lock the middle page: splits into three.
    assert_eq!(
        do_mlock(&mut mm, a + PAGE_SIZE, PAGE_SIZE, true, 64, false, true),
        Ok(())
    );
    assert_eq!(mm.map_count, 3);
    assert_eq!(mm.locked_vm, 1);
    assert_ne!(mm.find_vma(a + PAGE_SIZE).unwrap().vm_flags & VM_LOCKED, 0);
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_LOCKED, 0);
    // Re-locking the same page: no double count.
    assert_eq!(
        do_mlock(&mut mm, a + PAGE_SIZE, PAGE_SIZE, true, 64, false, true),
        Ok(())
    );
    assert_eq!(mm.locked_vm, 1);
    // Unlocking it releases the accounting.
    assert_eq!(
        do_munlock(&mut mm, a + PAGE_SIZE, PAGE_SIZE, 64, false, true),
        Ok(())
    );
    assert_eq!(mm.locked_vm, 0);
    assert_eq!(mm.find_vma(a + PAGE_SIZE).unwrap().vm_flags & VM_LOCKED, 0);
    // Unaligned start rounds down, len rounds up.
    assert_eq!(
        do_mlock(&mut mm, a + PAGE_SIZE + 1, 1, true, 64, false, true),
        Ok(())
    );
    assert_eq!(mm.locked_vm, 1);
    // Re-locking the whole range over a tight
    // limit discounts the already-locked page.
    assert_eq!(do_mlock(&mut mm, a, 0x4000, true, 4, false, true), Ok(()));
    assert_eq!(mm.locked_vm, 4);
    // Fresh mm: 4 pages over a 2-page limit fails.
    let mut mm2 = MmStruct::default();
    let b = do_mmap(
        &mut mm2,
        0,
        0,
        0x4000,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(
        do_mlock(&mut mm2, b, 0x4000, true, 2, false, true),
        Err(-12)
    );
    // CAP_IPC_LOCK bypasses the limit.
    assert_eq!(do_mlock(&mut mm2, b, 0x4000, true, 2, true, true), Ok(()));
    assert_eq!(mm2.locked_vm, 4);
    // can_do_mlock false: -EPERM.
    assert_eq!(
        do_mlock(&mut mm2, b, PAGE_SIZE, true, 64, false, false),
        Err(-1)
    );
}

#[test]
fn mmap_region_merges_adjacent() {
    let mut mm = MmStruct::default();
    // Two adjacent anonymous mappings with the
    // same flags and contiguous pgoff merge.
    let a = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        1,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    let b = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(b + PAGE_SIZE, a);
    assert_eq!(mm.map_count, 1);
    let merged = mm.find_vma(b).unwrap();
    assert_eq!(merged.vm_start, b);
    assert_eq!(merged.vm_end, a + PAGE_SIZE);
    // A gap in pgoff prevents merging.
    let mut mm2 = MmStruct::default();
    let x = do_mmap(
        &mut mm2,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    let y = do_mmap(
        &mut mm2,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        5,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(y + PAGE_SIZE, x);
    assert_eq!(mm2.map_count, 2);
    // Different prot prevents merging.
    let mut mm3 = MmStruct::default();
    let u = do_mmap(
        &mut mm3,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    let w = do_mmap(
        &mut mm3,
        0,
        0,
        PAGE_SIZE,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        1,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(w + PAGE_SIZE, u);
    assert_eq!(mm3.map_count, 2);
    // Filling a gap between two mergeable VMAs
    // merges both sides into one.
    let mut mm4 = MmStruct::default();
    let p = do_mmap(
        &mut mm4,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    let q = do_mmap(
        &mut mm4,
        0,
        p + 2 * PAGE_SIZE,
        PAGE_SIZE,
        PROT_READ,
        MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
        2,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(q, p + 2 * PAGE_SIZE);
    assert_eq!(mm4.map_count, 2);
    // Hint the gap between them (top-down would
    // otherwise take the space above `q`).
    let mid = do_mmap(
        &mut mm4,
        0,
        p + PAGE_SIZE,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        1,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(mid, p + PAGE_SIZE);
    assert_eq!(mm4.map_count, 1);
    assert_eq!(mm4.find_vma(p).unwrap().vm_end, p + 3 * PAGE_SIZE);
}

#[test]
fn flag_changes_remerge_adjacent_vmas() {
    // mprotect: split the middle page, then
    // restore its prot: back to one VMA.
    let mut mm = MmStruct::default();
    let a = do_mmap(
        &mut mm,
        0,
        0,
        0x4000,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(
        do_mprotect(&mut mm, a + PAGE_SIZE, PAGE_SIZE, PROT_READ, false),
        Ok(())
    );
    assert_eq!(mm.map_count, 3);
    assert_eq!(
        do_mprotect(
            &mut mm,
            a + PAGE_SIZE,
            PAGE_SIZE,
            PROT_READ | PROT_WRITE,
            false
        ),
        Ok(())
    );
    assert_eq!(mm.map_count, 1);
    assert_eq!(mm.find_vma(a).unwrap().vm_end, a + 0x4000);
    // mlock: lock the middle page, then the
    // whole range: one locked VMA.
    assert_eq!(
        do_mlock(&mut mm, a + PAGE_SIZE, PAGE_SIZE, true, 64, false, true),
        Ok(())
    );
    assert_eq!(mm.map_count, 3);
    assert_eq!(do_mlock(&mut mm, a, 0x4000, true, 64, false, true), Ok(()));
    assert_eq!(mm.map_count, 1);
    assert_eq!(mm.locked_vm, 4);
    // madvise: SEQ on every split piece merges.
    let mut mm2 = MmStruct::default();
    let b = do_mmap(
        &mut mm2,
        0,
        0,
        0x4000,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(
        do_mprotect(
            &mut mm2,
            b + PAGE_SIZE,
            PAGE_SIZE,
            PROT_READ | PROT_WRITE,
            false
        ),
        Ok(())
    );
    assert_eq!(mm2.map_count, 3);
    assert_eq!(do_madvise(&mut mm2, b, 0x4000, MADV_SEQUENTIAL), Ok(()));
    // The middle piece keeps its distinct prot,
    // so only the outer pieces are still split.
    assert_eq!(mm2.map_count, 3);
    assert_eq!(
        do_mprotect(&mut mm2, b + PAGE_SIZE, PAGE_SIZE, PROT_READ, false),
        Ok(())
    );
    assert_eq!(mm2.map_count, 1);
}

#[test]
fn remap_file_pages_emulation() {
    let rw = FileMap {
        f_mode: FMODE_READ | FMODE_WRITE,
        can_mmap: true,
        ..Default::default()
    };
    let mut mm = MmStruct::default();
    let a = do_mmap_file(
        &mut mm,
        7,
        0,
        0x4000,
        PROT_READ | PROT_WRITE,
        MAP_SHARED,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
        &rw,
    )
    .unwrap();
    // Re-map the first two pages at pgoff 0x40.
    assert_eq!(
        remap_file_pages(&mut mm, a, 0x2000, 0, 0x40, 0, DEFAULT_MAX_MAP_COUNT),
        Ok(())
    );
    assert_eq!(mm.find_vma(a).unwrap().vm_pgoff, 0x40);
    assert_eq!(mm.find_vma(a).unwrap().vm_flags & VM_SHARED, VM_SHARED);
    assert_eq!(mm.find_vma(a + 0x2000).unwrap().vm_pgoff, 2);
    // Non-zero prot: -EINVAL.
    assert_eq!(
        remap_file_pages(
            &mut mm,
            a,
            PAGE_SIZE,
            PROT_READ,
            0,
            0,
            DEFAULT_MAX_MAP_COUNT
        ),
        Err(-22)
    );
    // Private VMA: -EINVAL.
    let p = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(
        remap_file_pages(&mut mm, p, PAGE_SIZE, 0, 0, 0, DEFAULT_MAX_MAP_COUNT),
        Err(-22)
    );
    // Anonymous shared VMA: -EINVAL.
    let s = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_SHARED,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(
        remap_file_pages(&mut mm, s, PAGE_SIZE, 0, 0, 0, DEFAULT_MAX_MAP_COUNT),
        Err(-22)
    );
    // Zero size: -EINVAL.
    assert_eq!(
        remap_file_pages(&mut mm, a, 0, 0, 0, 0, DEFAULT_MAX_MAP_COUNT),
        Err(-22)
    );
}

#[test]
fn map_32bit_bottom_up() {
    let mut mm = MmStruct::default();
    // MAP_32BIT lands in the 32-bit window,
    // bottom-up from 0x40000000.
    let a = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_32BIT | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(a, MAP_32BIT_BEGIN);
    let b = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_32BIT | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(b, a + PAGE_SIZE);
    // A regular mapping is top-down from mmap_base.
    let c = do_mmap(
        &mut mm,
        0,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(c + PAGE_SIZE, mm.mmap_base);
    // A mapping that would exceed the window fails.
    let mut mm2 = MmStruct {
        ..Default::default()
    };
    // Occupy the whole window start with a fixed mapping.
    let _ = do_mmap(
        &mut mm2,
        0,
        MAP_32BIT_BEGIN,
        0x4000_0000,
        PROT_READ,
        MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(
        do_mmap(
            &mut mm2,
            0,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_32BIT | MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Err(-12)
    );
}

#[test]
fn map_above4g_low_limit() {
    let mut mm = MmStruct::default();
    // A low hint must not pull a MAP_ABOVE4G
    // mapping below 4 GiB.
    let a = do_mmap(
        &mut mm,
        0,
        0x1000,
        PAGE_SIZE,
        PROT_READ,
        MAP_ABOVE4G | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert!(a >= SZ_4G);
    // A hint already above 4 GiB is honored.
    let b = do_mmap(
        &mut mm,
        0,
        0x0020_0000_0000,
        PAGE_SIZE,
        PROT_READ,
        MAP_ABOVE4G | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(b, 0x0020_0000_0000);
}

#[test]
fn hint_failure_falls_back_to_topdown() {
    let mut mm = MmStruct::default();
    // Occupy the low hint region completely.
    let _ = do_mmap(
        &mut mm,
        0,
        0x1000,
        0x1000,
        PROT_READ,
        MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    // A hint inside the occupied page falls
    // back to the top-down gap.
    let a = do_mmap(
        &mut mm,
        0,
        0x1000,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(a + PAGE_SIZE, mm.mmap_base);
    // A hint past task_size also falls back.
    let task_size = mm.task_size;
    let mmap_base = mm.mmap_base;
    let b = do_mmap(
        &mut mm,
        0,
        task_size,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(b + PAGE_SIZE, mmap_base - PAGE_SIZE);
}

#[test]
fn vm_mmap_offset_gates() {
    let mut mm = MmStruct::default();
    // Byte offset form: pgoff = offset >> PAGE_SHIFT.
    let a = vm_mmap(
        &mut mm,
        None,
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_PRIVATE | MAP_ANONYMOUS,
        0x20_000,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(mm.find_vma(a).unwrap().vm_pgoff, 0x20);
    // Unaligned offset: -EINVAL.
    assert_eq!(
        vm_mmap(
            &mut mm,
            None,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_PRIVATE | MAP_ANONYMOUS,
            0x1001,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Err(-22)
    );
    // Offset + PAGE_ALIGN(len) overflow: -EINVAL.
    assert_eq!(
        vm_mmap(
            &mut mm,
            None,
            0,
            PAGE_SIZE,
            PROT_READ,
            MAP_PRIVATE | MAP_ANONYMOUS,
            u64::MAX - 0xfff,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Err(-22)
    );
    // File form runs the file legs.
    let rw = FileMap {
        f_mode: FMODE_READ | FMODE_WRITE,
        can_mmap: true,
        ..Default::default()
    };
    let f = vm_mmap(
        &mut mm,
        Some((7, &rw)),
        0,
        PAGE_SIZE,
        PROT_READ,
        MAP_SHARED,
        0,
        DEFAULT_MAX_MAP_COUNT,
        false,
    )
    .unwrap();
    assert_eq!(mm.find_vma(f).unwrap().vm_file, 7);
}

#[test]
fn vma_table_exhaustion_is_enomem() {
    // The model's 64-entry VMA array (upstream
    // uses a dynamic Maple Tree; this is a
    // recorded model bound, not behavior).
    let mut mm = MmStruct::default();
    for i in 0..MAX_VMAS {
        let addr = 0x1000_0000u64 + (i as u64) * 2 * PAGE_SIZE;
        assert!(do_mmap(
            &mut mm,
            0,
            addr,
            PAGE_SIZE,
            PROT_READ,
            MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false
        )
        .is_ok());
    }
    assert_eq!(mm.map_count, MAX_VMAS);
    let overflow = 0x1000_0000u64 + (MAX_VMAS as u64) * 2 * PAGE_SIZE;
    assert_eq!(
        do_mmap(
            &mut mm,
            0,
            overflow,
            PAGE_SIZE,
            PROT_READ,
            MAP_FIXED | MAP_PRIVATE | MAP_ANONYMOUS,
            0,
            DEFAULT_MAX_MAP_COUNT,
            false
        ),
        Err(-12)
    );
}

#[test]
fn flag_translation() {
    let flags = vm_flags_from(
        PROT_READ | PROT_EXEC,
        MAP_SHARED | MAP_NORESERVE | MAP_HUGETLB,
    );
    assert_ne!(flags & VM_READ, 0);
    assert_ne!(flags & VM_EXEC, 0);
    assert_eq!(flags & VM_WRITE, 0);
    assert_ne!(flags & VM_SHARED, 0);
    assert_ne!(flags & VM_MAYSHARE, 0);
    assert_ne!(flags & VM_NORESERVE, 0);
    assert_ne!(flags & VM_HUGETLB, 0);
    assert_eq!(vm_flags_from(PROT_READ, MAP_PRIVATE) & VM_NORESERVE, 0);
    assert_ne!(flags & VM_MAY_ACCESS, 0);
}
