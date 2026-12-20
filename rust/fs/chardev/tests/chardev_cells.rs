use fs_chardev::*;

#[test]
fn dynamic_major_highest_first_then_extended() {
    let mut t = CharDevTable::new();
    let d1 = t.alloc_chrdev_region(0, 64, b"hidraw").unwrap();
    assert_eq!(dev_major(d1), 255);
    let d2 = t.alloc_chrdev_region(0, 64, b"other").unwrap();
    assert_eq!(dev_major(d2), 254);
    assert_eq!(t.unregister_chrdev_region(d1, 64), 0);
    let d3 = t.alloc_chrdev_region(0, 64, b"again").unwrap();
    assert_eq!(dev_major(d3), 255);
}

#[test]
fn cdev_add_overlap_rejected_and_del_frees() {
    let mut t = CharDevTable::new();
    let dev = t.alloc_chrdev_region(0, 64, b"hidraw").unwrap();
    let mut c = Cdev::uninitialized();
    cdev_init(&mut c, b"hidraw_ops");
    assert_eq!(t.cdev_add(&mut c, dev, 64), 0);
    let mut dup = Cdev::uninitialized();
    cdev_init(&mut dup, b"hidraw_ops");
    assert_eq!(t.cdev_add(&mut dup, dev, 64), EBUSY);
    assert_eq!(t.cdev_del(&c), 0);
    assert_eq!(t.cdev_add(&mut dup, dev, 64), 0);
    assert_eq!(t.cdev_add(&mut dup, 0, 1), EBUSY); // WHITEOUT_DEV guard
}

#[test]
fn mkdev_roundtrip() {
    let d = mkdev(254, 300);
    assert_eq!(dev_major(d), 254);
    assert_eq!(dev_minor(d), 300);
}
