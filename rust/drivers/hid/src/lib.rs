//! HID registration legs — `hidraw_init` (drivers/hid/hidraw.c:691)
//! and `hid_init` (drivers/hid/usbhid/hid-core.c:1710, pinned
//! v7.3.9).
//!
//! Scope: the boot-visible registration surface. `hidraw_init`
//! registers the hidraw class + cdev and prints `raw HID events
//! driver (C) Jiri Kosina`. `hid_init` (the usbhid module_init)
//! registers the usbhid driver (the `usbcore:` print comes from
//! `usb_register_driver` — the F.25a USB registry) and prints
//! `usbhid: USB HID core driver`. No HID devices attach on the
//! fixture — registration is the whole boot effect.

#![no_std]

/// The hidraw version print (hidraw.c:691).
pub const HIDRAW_PRINT: &str = "raw HID events driver (C) Jiri Kosina";
/// `DRIVER_DESC` (usbhid/hid-core.c:45).
pub const USBHID_DRIVER_DESC: &str = "USB HID core driver";
/// `KBUILD_MODNAME` for the usbhid module (hid-core.c:1722).
pub const USBHID_MODNAME: &str = "usbhid";

/// The hidraw class registration state (class_register +
/// cdev_add in hidraw.c:680-690).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HidrawState {
    pub class_registered: bool,
    pub cdev_added: bool,
}

impl HidrawState {
    pub const fn new() -> Self {
        HidrawState {
            class_registered: false,
            cdev_added: false,
        }
    }
}

impl Default for HidrawState {
    fn default() -> Self {
        Self::new()
    }
}

/// `hidraw_init` (hidraw.c:680-695): register the hidraw class
/// and cdev, then print. Returns the print line (the payload
/// records it).
pub fn hidraw_init(state: &mut HidrawState) -> &'static str {
    state.class_registered = true;
    state.cdev_added = true;
    HIDRAW_PRINT
}

/// `hid_init` (usbhid/hid-core.c:1710-1725): the usbhid
/// registration print line (`KBUILD_MODNAME ": " DRIVER_DESC`).
/// The caller registers the driver in the USB registry first
/// (the `usbcore:` print comes from that leg).
pub fn usbhid_init_print() -> &'static str {
    USBHID_DRIVER_DESC
}
