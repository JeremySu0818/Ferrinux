//! HID registration — `hidraw_init` (drivers/hid/hidraw.c:671)
//! and `hid_init` (drivers/hid/usbhid/hid-core.c:1710, pinned
//! v7.3.9).
//!
//! `hidraw_init` is functional: `alloc_chrdev_region` (major
//! 255 on this fixture), `class_register(&hidraw_class)` into
//! the real DeviceModel/KobjectTable, `cdev_init` +
//! `cdev_add` for the 64-minor hidraw range, with the C
//! error-unwind paths (class_unregister /
//! unregister_chrdev_region). The print is emitted by the
//! payload only on success.
//!
//! `hid_init`'s `hid_quirks_init` (no `quirks=` param on the
//! golden cmdline → no entries → success) and the
//! `usb_register` leg (the F.25a USB driver registry, in the
//! payload) are real; the `usbhid: USB HID core driver`
//! print is gated on both succeeding there.

#![no_std]

use base::class::{class_register, class_unregister};
use base::model::{ClassType, DeviceModel};
use fs_chardev::{cdev_init, Cdev, CharDevTable, EINVAL};
use kobject::KobjectTable;

pub const HIDRAW_PRINT: &str = "raw HID events driver (C) Jiri Kosina";
pub const USBHID_DRIVER_DESC: &str = "USB HID core driver";
pub const USBHID_MODNAME: &str = "usbhid";
pub const HIDRAW_FIRST_MINOR: u32 = 0;
pub const HIDRAW_MAX_DEVICES: u32 = 64;

pub static HIDRAW_CLASS: ClassType = ClassType { name: b"hidraw" };

/// `hidraw_init` (hidraw.c:671-695). Returns 0 on success
/// (the payload then prints `HIDRAW_PRINT`); on failure the
/// C unwind runs and the negative error is returned.
pub fn hidraw_init(
    chrdevs: &mut CharDevTable,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
) -> i32 {
    let dev_id =
        match chrdevs.alloc_chrdev_region(HIDRAW_FIRST_MINOR, HIDRAW_MAX_DEVICES, b"hidraw") {
            Ok(d) => d,
            Err(e) => return e, // pr_warn("can't get major number")
        };
    if class_register(model, tab, &HIDRAW_CLASS) != 0 {
        chrdevs.unregister_chrdev_region(dev_id, HIDRAW_MAX_DEVICES);
        return -12; // -ENOMEM from class_register's kzalloc leg
    }
    let mut hidraw_cdev = Cdev::uninitialized();
    cdev_init(&mut hidraw_cdev, b"hidraw_ops");
    if chrdevs.cdev_add(&mut hidraw_cdev, dev_id, HIDRAW_MAX_DEVICES) != 0 {
        class_unregister(model, tab, &HIDRAW_CLASS);
        chrdevs.unregister_chrdev_region(dev_id, HIDRAW_MAX_DEVICES);
        return -16; // -EBUSY
    }
    0
}

/// `hid_quirks_init` (hid-quirks.c:1294) for the no-param
/// case: `quirks_param` entries are `vendor:product:quirks`
/// strings; with none present the loop body never runs and
/// the call succeeds. Malformed entries (bad hex) fail
/// with -EINVAL, as in the C `kstrtoul` legs.
pub fn hid_quirks_init(quirks_param: &[&[u8]], bus: u16, count: usize) -> i32 {
    let _ = bus; // id.bus is set but unused without entries
    for entry in quirks_param.iter().take(count) {
        let parts: [&[u8]; 3] = {
            let mut idx = [0usize; 2];
            let mut n = 0;
            for (i, &c) in entry.iter().enumerate() {
                if c == b':' && n < 2 {
                    idx[n] = i;
                    n += 1;
                }
            }
            if n != 2 {
                return EINVAL;
            }
            [
                &entry[..idx[0]],
                &entry[idx[0] + 1..idx[1]],
                &entry[idx[1] + 1..],
            ]
        };
        for part in [&parts[0], &parts[1]] {
            if part.is_empty() || !part.iter().all(|c| c.is_ascii_hexdigit()) {
                return EINVAL;
            }
        }
        if parts[2].is_empty() || !parts[2].iter().all(|c| c.is_ascii_hexdigit()) {
            return EINVAL;
        }
    }
    0
}
