use drivers_hid::*;

#[test]
fn hidraw_init_prints_and_registers() {
    let mut st = HidrawState::new();
    assert_eq!(
        hidraw_init(&mut st),
        "raw HID events driver (C) Jiri Kosina"
    );
    assert!(st.class_registered && st.cdev_added);
}

#[test]
fn usbhid_print() {
    assert_eq!(usbhid_init_print(), "USB HID core driver");
    assert_eq!(USBHID_MODNAME, "usbhid");
}
