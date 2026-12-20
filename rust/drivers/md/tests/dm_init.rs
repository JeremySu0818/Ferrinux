use block::*;
use drivers_md::*;

#[test]
fn dm_register_ioctl_prints_version() {
    let mut misc = MiscRegistry::new();
    let line = dm_register_ioctl(&mut misc).unwrap();
    assert_eq!(
        line,
        "device-mapper: ioctl: 4.50.0-ioctl (2025-04-28) initialised: dm-devel@lists.linux.dev"
    );
    assert_eq!(misc.find(DM_MINOR).unwrap().name, "control");
    // Duplicate registration is -EBUSY.
    assert_eq!(dm_register_ioctl(&mut misc), Err(EBUSY));
    assert_eq!(dm_interface_exit(&mut misc), Ok(()));
    assert_eq!(misc.find(DM_MINOR), None);
}

#[test]
fn dm_version_constants() {
    assert_eq!(DM_VERSION_MAJOR, 4);
    assert_eq!(DM_VERSION_MINOR, 50);
    assert_eq!(DM_VERSION_PATCHLEVEL, 0);
    assert_eq!(DM_VERSION_EXTRA, "-ioctl (2025-04-28)");
    assert_eq!(DM_DRIVER_EMAIL, "dm-devel@lists.linux.dev");
}
