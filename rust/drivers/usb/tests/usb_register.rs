use drivers_usb::*;

#[test]
fn usblp_and_usb_storage_register() {
    let mut reg = UsbDriverRegistry::new();
    assert_eq!(usblp_register(&mut reg), Ok("usblp"));
    assert_eq!(usb_storage_register(&mut reg), Ok("usb-storage"));
    assert_eq!(reg.count, 2);
    // Duplicate registration is -EINVAL.
    assert_eq!(usblp_register(&mut reg), Err(EINVAL));
    assert_eq!(reg.deregister("usblp"), Ok(()));
    assert_eq!(reg.deregister("usblp"), Err(ENODEV));
    assert_eq!(reg.count, 1);
}

#[test]
fn registry_name_prefix() {
    assert_eq!(USBCORE_NAME, "usbcore");
}
