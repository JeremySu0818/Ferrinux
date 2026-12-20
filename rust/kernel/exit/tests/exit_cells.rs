use kernel_exit::*;

#[test]
fn only_strictly_lower_free_reports() {
    let mut t = StackUsageTracker::new();
    // THREAD_SIZE and above: no report (initial low-water).
    assert_eq!(t.check_stack_usage(b"kworker/u16:1", 89, 16384), None);
    assert_eq!(t.check_stack_usage(b"kworker/u16:1", 89, 20000), None);
    // First lower free reports and sets the mark.
    let r = t.check_stack_usage(b"kworker/u16:1", 89, 15128).unwrap();
    assert_eq!(r.free_bytes, 15128);
    assert_eq!(r.pid, 89);
    // Equal or higher: silent.
    assert_eq!(t.check_stack_usage(b"other", 90, 15128), None);
    assert_eq!(t.check_stack_usage(b"other", 90, 16000), None);
    // Lower again: new report.
    assert!(t.check_stack_usage(b"other", 90, 14000).is_some());
    assert_eq!(t.reports, 2);
    assert_eq!(t.lowest_to_date, 14000);
}

#[test]
fn probe_finds_high_water() {
    // Deepest use is word 5 (sparse pattern words above it
    // must not matter): free = offset of the first
    // non-pattern word from the bottom.
    let mut stack = [STACK_PATTERN; 8];
    stack[5] = 0x1111_2222_3333_4444;
    stack[7] = 0x9999_aaaa_bbbb_cccc;
    let base = stack.as_ptr() as *const u8;
    let top = unsafe { base.add(64) };
    assert_eq!(unsafe { probe_stack_not_used(base, top) }, 5 * 8);
    // Only the first word used: free = 0.
    let mut stack2 = [STACK_PATTERN; 4];
    stack2[0] = 0xdead;
    let base2 = stack2.as_ptr() as *const u8;
    let top2 = unsafe { base2.add(32) };
    assert_eq!(unsafe { probe_stack_not_used(base2, top2) }, 0);
}

#[test]
fn probe_untouched_stack_reports_full_span() {
    let stack = [STACK_PATTERN; 4];
    let base = stack.as_ptr() as *const u8;
    let top = unsafe { base.add(32) };
    assert_eq!(unsafe { probe_stack_not_used(base, top) }, 32);
}
