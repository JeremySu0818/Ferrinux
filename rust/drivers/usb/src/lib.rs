//! USB core driver registry — the `usb_register_driver` leg
//! (drivers/usb/core/driver.c:1089, pinned v7.3.9) behind the
//! `module_usb_driver` / `module_usb_stor_driver` macros.
//!
//! Scope: registration state + the `usbcore: registered new
//! interface driver %s` print line. The probe/disconnect paths
//! are not exercised at boot (the fixture attaches no USB
//! devices — the Q35 host controller enumerates nothing), so
//! registration is the whole boot effect for usblp and
//! usb-storage.

#![no_std]

/// `-ENOMEM` (errno.h).
pub const ENOMEM: i32 = -12;
/// `-EINVAL` (errno.h).
pub const EINVAL: i32 = -22;
/// `-ENODEV` (errno.h).
pub const ENODEV: i32 = -19;

/// `usbcore_name` (drivers/usb/core/hcd.c): the print prefix.
pub const USBCORE_NAME: &str = "usbcore";

/// One `struct usb_driver` (include/linux/usb.h) — the boot-era
/// fields: name + id table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbDriver {
    pub name: &'static str,
}

/// The registered USB drivers (the usb_driver list).
#[derive(Clone, Debug)]
pub struct UsbDriverRegistry {
    pub drivers: [Option<UsbDriver>; 16],
    pub count: usize,
}

impl UsbDriverRegistry {
    pub const fn new() -> Self {
        UsbDriverRegistry {
            drivers: [None; 16],
            count: 0,
        }
    }

    /// `usb_register_driver` (drivers/usb/core/driver.c):
    /// register + the `usbcore: registered new interface driver
    /// %s` print line (returned for the payload to record).
    pub fn register(&mut self, driver: UsbDriver) -> Result<&'static str, i32> {
        if self.count >= self.drivers.len() {
            return Err(ENOMEM);
        }
        if self
            .drivers
            .iter()
            .any(|d| d.is_some_and(|x| x.name == driver.name))
        {
            return Err(EINVAL);
        }
        self.drivers[self.count] = Some(driver);
        self.count += 1;
        Ok(driver.name)
    }

    /// `usb_deregister` (drivers/usb/core/driver.c).
    pub fn deregister(&mut self, name: &str) -> Result<(), i32> {
        match self
            .drivers
            .iter_mut()
            .find(|d| d.is_some_and(|x| x.name == name))
        {
            Some(slot) => {
                *slot = None;
                self.count -= 1;
                Ok(())
            }
            None => Err(ENODEV),
        }
    }
}

impl Default for UsbDriverRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// `module_usb_driver(usblp_driver)` (usblp.c): the
/// `usb_register_driver` leg for the printer driver.
pub fn usblp_register(reg: &mut UsbDriverRegistry) -> Result<&'static str, i32> {
    reg.register(UsbDriver { name: "usblp" })
}

/// `module_usb_stor_driver(usb_storage_driver, ...)` (usb.c):
/// the `usb_stor_init` → `usb_register_driver` leg.
pub fn usb_storage_register(reg: &mut UsbDriverRegistry) -> Result<&'static str, i32> {
    reg.register(UsbDriver {
        name: "usb-storage",
    })
}
