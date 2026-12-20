use block::*;

fn loop_disk(i: u32, part_shift: u32) -> Gendisk {
    let tag = TagSet::new(1, 128, BLK_MQ_F_STACKING | BLK_MQ_F_NO_SCHED_BY_DEFAULT);
    let lim = QueueLimits::new(2560);
    let mut d = Gendisk::alloc_disk(&tag, &lim);
    d.major = 7;
    d.first_minor = i << part_shift;
    d.minors = 1 << part_shift;
    d.set_name(format!("loop{i}").as_bytes());
    d
}

#[test]
fn misc_register_deregister_roundtrip() {
    let mut s = BlockState::new();
    assert_eq!(
        s.misc.register(&MiscDevice::new(237, "loop-control")),
        Ok(())
    );
    // Duplicate minor is -EBUSY (misc.c).
    assert_eq!(s.misc.register(&MiscDevice::new(237, "other")), Err(EBUSY));
    assert_eq!(s.misc.find(237).unwrap().name, "loop-control");
    assert_eq!(s.misc.count(), 1);
    assert_eq!(s.misc.deregister(237), Ok(()));
    assert_eq!(s.misc.find(237), None);
    assert_eq!(s.misc.deregister(237), Err(ENODEV));
}

#[test]
fn blkdev_register_unregister_roundtrip() {
    let mut s = BlockState::new();
    assert_eq!(s.blkdevs.register(7, "loop"), Ok(()));
    assert_eq!(s.blkdevs.register(7, "loop-again"), Err(EBUSY));
    assert_eq!(s.blkdevs.register(0x100, "too-big"), Err(EINVAL));
    assert_eq!(s.blkdevs.find(7).unwrap().name, "loop");
    assert_eq!(s.blkdevs.unregister(7), Ok(()));
    assert_eq!(s.blkdevs.unregister(7), Err(ENODEV));
}

#[test]
fn disk_add_find_del_and_uniqueness() {
    let mut s = BlockState::new();
    for i in 0..8 {
        assert_eq!(s.disks.add_disk(&loop_disk(i, 0)), Ok(()));
    }
    assert_eq!(s.disks.count(), 8);
    // Same (major, first_minor) again -> -EBUSY (add_disk).
    assert_eq!(s.disks.add_disk(&loop_disk(3, 0)), Err(EBUSY));
    let d3 = s.disks.find(7, 3).unwrap();
    assert_eq!(d3.name_str(), b"loop3");
    assert_eq!(d3.max_hw_sectors, 2560);
    assert_eq!(d3.nr_hw_queues, 1);
    assert_eq!(s.disks.del_disk(7, 3), Ok(()));
    assert_eq!(s.disks.find(7, 3), None);
    assert_eq!(s.disks.count(), 7);
}

#[test]
fn part_shift_stride() {
    // max_part > 0 => part_shift = fls(max_part); minors stride.
    let mut s = BlockState::new();
    for i in 0..4 {
        assert_eq!(s.disks.add_disk(&loop_disk(i, 2)), Ok(()));
    }
    assert_eq!(s.disks.find(7, 8).unwrap().minors, 4);
    assert_eq!(s.disks.find(7, 12).unwrap().name_str(), b"loop3");
}
