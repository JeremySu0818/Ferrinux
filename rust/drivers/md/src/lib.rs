//! Device-mapper — the `dm_register_ioctl` registration leg
//! (drivers/md/dm-ioctl.c:2310-2325, called from `dm_init`
//! (dm.c:269), pinned v7.3.9).
//!
//! Scope: the boot-visible effect — `misc_register(&_dm_misc)`
//! (minor 253, "control") + the version print
//! (`DMINFO("%d.%d.%d%s initialised: %s", 4, 50, 0,
//! "-ioctl (2025-04-28)", "dm-devel@lists.linux.dev")`).
//! The ioctl dispatch itself is never exercised at boot.

#![no_std]

use block::{MiscDevice, MiscRegistry};

/// `DM_VERSION_MAJOR` (include/uapi/linux/dm-ioctl.h:293).
pub const DM_VERSION_MAJOR: u32 = 4;
/// `DM_VERSION_MINOR` (include/uapi/linux/dm-ioctl.h:294).
pub const DM_VERSION_MINOR: u32 = 50;
/// `DM_VERSION_PATCHLEVEL` (include/uapi/linux/dm-ioctl.h:295).
pub const DM_VERSION_PATCHLEVEL: u32 = 0;
/// `DM_VERSION_EXTRA` (include/uapi/linux/dm-ioctl.h:296).
pub const DM_VERSION_EXTRA: &str = "-ioctl (2025-04-28)";
/// `DM_DRIVER_EMAIL` (drivers/md/dm-ioctl.c:28).
pub const DM_DRIVER_EMAIL: &str = "dm-devel@lists.linux.dev";
/// `_dm_misc.minor` (drivers/md/dm-ioctl.c: _dm_misc struct).
pub const DM_MINOR: u32 = 253;
/// `_dm_misc.name` (drivers/md/dm-ioctl.c).
pub const DM_NAME: &str = "control";

/// `dm_register_ioctl` (dm-ioctl.c:2310-2325): register the
/// control misc device and render the version line. Returns
/// the print line on success (the payload records it).
pub fn dm_register_ioctl(misc: &mut MiscRegistry) -> Result<&'static str, i32> {
    misc.register(&MiscDevice::new(DM_MINOR, DM_NAME))?;
    Ok("device-mapper: ioctl: 4.50.0-ioctl (2025-04-28) initialised: dm-devel@lists.linux.dev")
}

/// `dm_interface_exit` (dm-ioctl.c:2327-2331).
pub fn dm_interface_exit(misc: &mut MiscRegistry) -> Result<(), i32> {
    misc.deregister(DM_MINOR)
}
