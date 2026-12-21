// SPDX-License-Identifier: GPL-2.0-only
use mmap::*;

const BASE: u64 = 0x100000;
const P: u64 = PAGE_SIZE;

fn region(flags: u64) -> MmStruct {
    let mut mm = MmStruct::default();
    mmap_region(&mut mm, BASE, BASE + 3 * P, flags, 7, 1).unwrap();
    mm
}

#[test]
fn split_at_capacity_keeps_the_original_mapping() {
    let mut mm = region(VM_READ | VM_MAY_ACCESS);
    for i in 1..MAX_VMAS {
        let start = BASE + i as u64 * 4 * P;
        mmap_region(&mut mm, start, start + P, VM_READ, 0, 2).unwrap();
    }
    let before = mm.vmas;
    assert_eq!(do_munmap(&mut mm, BASE + P, P), Err(-12));
    assert_eq!(mm.vmas, before);
    assert_eq!(
        do_mprotect(&mut mm, BASE + P, P, PROT_WRITE, false),
        Err(-12)
    );
    assert_eq!(mm.vmas, before);
    do_mprotect(&mut mm, BASE + P, P, PROT_READ, false).unwrap();
    do_munmap(&mut mm, BASE, P).unwrap();
    assert_eq!(mm.map_count, MAX_VMAS);
    assert_eq!(mm.vmas[0].unwrap().vm_pgoff, 8);
}

#[test]
fn partial_unmap_releases_only_removed_locked_pages() {
    let mut mm = region(VM_READ | VM_LOCKED);
    assert_eq!(mm.locked_vm, 3);
    do_munmap(&mut mm, BASE + P, P).unwrap();
    assert_eq!(mm.locked_vm, 2);
    assert_eq!(mm.vmas[1].unwrap().vm_pgoff, 9);
    do_munmap(&mut mm, BASE, 3 * P).unwrap();
    assert_eq!((mm.locked_vm, mm.map_count), (0, 0));
}

#[test]
fn denied_protection_does_not_split() {
    let mut mm = region(VM_READ | VM_MAYREAD);
    assert_eq!(
        do_mprotect(&mut mm, BASE + P, P, PROT_EXEC, false),
        Err(-13)
    );
    assert_eq!(mm.map_count, 1);
    do_mprotect(&mut mm, BASE, P, PROT_READ, true).unwrap();
    assert_eq!(mm.vmas[0].unwrap().vm_flags & VM_EXEC, 0);
}

#[test]
fn protection_stops_at_first_hole_after_changing_prefix() {
    let mut mm = region(VM_READ | VM_MAY_ACCESS);
    do_munmap(&mut mm, BASE + P, P).unwrap();
    assert_eq!(
        do_mprotect(&mut mm, BASE, 3 * P, PROT_WRITE, false),
        Err(-12)
    );
    assert_ne!(mm.vmas[0].unwrap().vm_flags & VM_WRITE, 0);
    assert_eq!(mm.vmas[1].unwrap().vm_flags & VM_WRITE, 0);
    assert_eq!(
        do_mprotect(&mut mm, BASE + 2 * P, 2 * P, PROT_WRITE, false),
        Err(-12)
    );
}

#[test]
fn remap_preserves_locked_suffix_and_counts_growth() {
    let mut mm = region(VM_READ | VM_LOCKED);
    do_mremap(&mut mm, BASE, 2 * P, P, 0, 0).unwrap();
    assert_eq!(mm.locked_vm, 2);
    assert_eq!(mm.vmas[1].unwrap().vm_start, BASE + 2 * P);
    do_mremap(&mut mm, BASE + 2 * P, P, 2 * P, 0, 0).unwrap();
    assert_eq!(mm.locked_vm, 3);
}

#[test]
fn growth_requests_require_a_compatible_mapping() {
    let mut mm = region(VM_READ | VM_MAY_ACCESS);
    for direction in [PROT_GROWSDOWN, PROT_GROWSUP] {
        assert_eq!(
            do_mprotect(&mut mm, BASE + P, P, PROT_WRITE | direction, false),
            Err(-22)
        );
    }
    let mut stack = region(VM_READ | VM_MAY_ACCESS | VM_GROWSDOWN);
    do_mprotect(&mut stack, BASE + P, P, PROT_WRITE | PROT_GROWSDOWN, false).unwrap();
    assert_ne!(stack.vmas[0].unwrap().vm_flags & VM_WRITE, 0);
    assert_eq!(stack.vmas[0].unwrap().vm_end, BASE + 2 * P);
}
