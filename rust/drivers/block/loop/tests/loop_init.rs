use block::*;
use drivers_block_loop::*;

#[test]
fn loop_init_default_creates_eight_devices() {
    let mut st = LoopState::new();
    let mut blk = BlockState::new();
    assert_eq!(loop_init(&mut st, &mut blk), Ok(()));
    assert_eq!(st.part_shift, 0);
    assert_eq!(st.max_part, 0);
    // misc_register(&loop_misc): minor 237 "loop-control".
    assert_eq!(blk.misc.find(LOOP_CTRL_MINOR).unwrap().name, "loop-control");
    // __register_blkdev(LOOP_MAJOR, "loop").
    assert_eq!(blk.blkdevs.find(LOOP_MAJOR).unwrap().name, "loop");
    // Pre-created devices: loop0..loop7, major 7, first_minor i,
    // minors 1 (part_shift 0), suppress_part_scan set.
    assert_eq!(blk.disks.count(), 8);
    for i in 0..8u32 {
        let d = blk.disks.find(LOOP_MAJOR, i).unwrap();
        assert_eq!(d.name_str(), format!("loop{i}").as_bytes());
        assert_eq!(d.minors, 1);
        assert!(d.suppress_part_scan);
        assert_eq!(d.max_hw_sectors, 2560);
        assert_eq!(d.nr_hw_queues, 1);
    }
    assert!(st.devices[..8].iter().all(Option::is_some));
    assert!(st.devices[8..].iter().all(Option::is_none));
}

#[test]
fn loop_init_duplicate_registration_fails() {
    let mut st = LoopState::new();
    let mut blk = BlockState::new();
    assert_eq!(loop_init(&mut st, &mut blk), Ok(()));
    // Second init: misc minor already taken -> -EBUSY, no state
    // change beyond the first registration.
    assert_eq!(loop_init(&mut st, &mut blk), Err(EBUSY));
    assert_eq!(blk.disks.count(), 8);
}

#[test]
fn loop_init_max_part_stride() {
    let mut st = LoopState::new();
    st.max_part = 4; // fls(4) = 3 -> max_part becomes 7, minors stride 8.
    st.max_loop = 2;
    let mut blk = BlockState::new();
    assert_eq!(loop_init(&mut st, &mut blk), Ok(()));
    assert_eq!(st.part_shift, 3);
    assert_eq!(st.max_part, 7);
    assert_eq!(blk.disks.find(LOOP_MAJOR, 0).unwrap().minors, 8);
    assert_eq!(blk.disks.find(LOOP_MAJOR, 8).unwrap().name_str(), b"loop1");
    assert!(!blk.disks.find(LOOP_MAJOR, 0).unwrap().suppress_part_scan);
}

#[test]
fn loop_init_part_shift_overflow_is_einval() {
    let mut st = LoopState::new();
    st.max_part = 1 << 8; // fls = 9 -> 1 << 9 = 512 > DISK_MAX_PARTS 256.
    let mut blk = BlockState::new();
    assert_eq!(loop_init(&mut st, &mut blk), Err(EINVAL));
    assert_eq!(blk.misc.count(), 0);
    assert_eq!(blk.blkdevs.count(), 0);
}

#[test]
fn loop_init_max_loop_overflow_is_einval() {
    let mut st = LoopState::new();
    st.max_loop = (1 << 20) + 1; // > 1 << (MINORBITS - 0).
    let mut blk = BlockState::new();
    assert_eq!(loop_init(&mut st, &mut blk), Err(EINVAL));
    assert_eq!(blk.misc.count(), 0);
}

#[test]
fn loop_exit_unwinds_everything() {
    let mut st = LoopState::new();
    let mut blk = BlockState::new();
    assert_eq!(loop_init(&mut st, &mut blk), Ok(()));
    loop_exit(&mut st, &mut blk);
    assert_eq!(blk.misc.count(), 0);
    assert_eq!(blk.blkdevs.count(), 0);
    assert_eq!(blk.disks.count(), 0);
    assert!(st.devices.iter().all(Option::is_none));
}
